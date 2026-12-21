"""LRCLIB lyrics lookup, local per-song storage, and live display rendering."""

import asyncio
import json
import os
import random
import re
import threading
import time
import unicodedata
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from datetime import datetime, timezone
from functools import lru_cache

from .config import env_float, env_int, env_str
from .paths import LYRICS_DIR as _LYRICS_DIR_PATH

LYRICS_DIR = str(_LYRICS_DIR_PATH)
LYRICS_LINES = env_int("LYRICS_LINES", 5, 1, 9)
if LYRICS_LINES % 2 == 0:
    LYRICS_LINES -= 1
LYRICS_UPDATE_INTERVAL = env_float("LYRICS_UPDATE_INTERVAL", 1.0, 0.5)
LYRICS_TIMEOUT = env_int("LYRICS_TIMEOUT", 10, 1)
LYRICS_REQUEST_INTERVAL = env_float("LYRICS_REQUEST_INTERVAL", 0.75, 0.25)
LYRICS_OFFSET = env_float("LYRICS_OFFSET", 1.0)
LYRICS_TRANSLATION_TARGET = env_str("LYRICS_TRANSLATION_TARGET", "en")
LYRICS_REQUEST_RETRIES = 3

LRCLIB_BASE = "https://lrclib.net/api"
GOOGLE_TRANSLATE_URL = "https://translate.googleapis.com/translate_a/single"
USER_AGENT = (
    "YouTubeMusicDiscordBot/1.0 "
    "(https://github.com/Mooshy-Swags/YoutubeMusicDiscordBot)"
)
FIELD_LIMIT = 1024

LOADING_TEXT = "Loading lyrics…"
INSTRUMENTAL_TEXT = "Instrumental"
UNAVAILABLE_TEXT = "No synced lyrics available."
ERROR_TEXT = "Couldn't fetch lyrics."


@dataclass(frozen=True)
class LyricsLine:
    time: float
    text: str


@dataclass
class LyricsResult:
    status: str  # "ready", "instrumental" or "unavailable"
    lines: list = field(default_factory=list)
    synced_lyrics: str = ""
    plain_lyrics: str = ""
    instrumental: bool = False
    record_id: object = None
    track_name: str = ""
    artist_name: str = ""
    album_name: str = ""
    duration: float = 0.0
    error: bool = False
    translations: list = field(default_factory=list)
    translation_target: str = ""
    provided_translations: list = field(default_factory=list, repr=False, compare=False)


def unavailable_result(error=False):
    return LyricsResult(status="unavailable", error=error)


@dataclass
class LyricsQuery:
    track: str = ""
    artist: str = ""
    album: str = ""
    duration: float = 0.0


def _to_float(value):
    try:
        return float(value)
    except (TypeError, ValueError):
        return 0.0


# ---------------------------------------------------------------------------
# LRC parsing and display rendering
# ---------------------------------------------------------------------------

_TIMESTAMP_RE = re.compile(r"\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]")
_OFFSET_RE = re.compile(r"\[offset:\s*([+-]?\d+)\s*\]", re.IGNORECASE)
_ENHANCED_RE = re.compile(r"<\d{1,3}:\d{1,2}(?:[.:]\d{1,3})?>")


def parse_lrc(text):
    """Parse an LRC document into a sorted list of timed lyric lines."""
    if not isinstance(text, str) or not text.strip():
        return []
    offset_seconds = 0.0
    offset_match = _OFFSET_RE.search(text)
    if offset_match:
        try:
            offset_seconds = int(offset_match.group(1)) / 1000.0
        except ValueError:
            offset_seconds = 0.0

    entries = []
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        stamps = []
        pos = 0
        while True:
            match = _TIMESTAMP_RE.match(line, pos)
            if match is None:
                break
            minutes = int(match.group(1))
            seconds = int(match.group(2))
            fraction_text = match.group(3) or ""
            fraction = (
                int(fraction_text) / (10 ** len(fraction_text))
                if fraction_text else 0.0
            )
            stamps.append(minutes * 60 + seconds + fraction)
            pos = match.end()
        if not stamps:
            # Metadata tags such as [ti:...], [ar:...] or [offset:...].
            continue
        content = line[pos:].strip()
        content = _ENHANCED_RE.sub("", content).strip()
        if not content:
            continue
        if not any(ch.isalnum() for ch in content):
            continue
        for stamp in stamps:
            entries.append(LyricsLine(max(0.0, stamp + offset_seconds), content))

    entries.sort(key=lambda item: item.time)
    deduped = []
    for item in entries:
        if (deduped and deduped[-1].time == item.time
                and deduped[-1].text == item.text):
            continue
        deduped.append(item)
    return deduped


_MD_ESCAPE_RE = re.compile(r"([\\*_`~|>\[\]])")


def _escape_markdown(text):
    return _MD_ESCAPE_RE.sub(r"\\\1", text)


_KANA_RE = re.compile(r"[\u3040-\u309F\u30A0-\u30FF\u31F0-\u31FF\uFF66-\uFF9D]")
_KATAKANA_RE = re.compile(r"[\u30A0-\u30FF\u31F0-\u31FF\uFF66-\uFF9D]")
_HANGUL_RE = re.compile(r"[\u1100-\u11FF\u3130-\u318F\uAC00-\uD7A3\uA960-\uA97F\uD7B0-\uD7FF]")
_HAN_RE = re.compile(r"[\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF]")
_OPEN_QUOTE = "\uE000"
_CLOSE_QUOTE = "\uE001"
_ROMANJI_PUNCT = {
    "、": ",", "。": ".", "，": ",", "．": ".", "！": "!", "？": "?",
    "：": ":", "；": ";", "「": _OPEN_QUOTE, "」": _CLOSE_QUOTE,
    "『": _OPEN_QUOTE, "』": _CLOSE_QUOTE, "（": "(", "）": ")",
    "【": "[", "】": "]", "〜": "~", "～": "~", "…": "...", "・": " ",
    "－": "-", "—": "-", "–": "-", "―": "-",
}
_COMPOUND_PARTICLES = {
    "でも", "では", "には", "へは", "とも", "からは", "までは", "よりは",
    "のに", "ので", "けれど", "けど",
}
_kakasi_converter = None
_kakasi_unavailable = False
_sudachi_tokenizer = None
_sudachi_split_mode = None
_sudachi_unavailable = False
_sudachi_lock = threading.Lock()
_pinyin_module = None
_pinyin_unavailable = False
_korean_romanizer_cls = None
_korean_unavailable = False


def _get_kakasi():
    global _kakasi_converter, _kakasi_unavailable
    if _kakasi_converter is not None or _kakasi_unavailable:
        return _kakasi_converter
    try:
        import pykakasi
        _kakasi_converter = pykakasi.kakasi()
    except Exception as exc:
        _kakasi_unavailable = True
        print(f"[lyrics] pykakasi unavailable; Japanese romaji disabled: {exc!r}")
    return _kakasi_converter


def _get_sudachi():
    global _sudachi_tokenizer, _sudachi_split_mode, _sudachi_unavailable
    if _sudachi_tokenizer is not None or _sudachi_unavailable:
        return _sudachi_tokenizer
    with _sudachi_lock:
        if _sudachi_tokenizer is not None or _sudachi_unavailable:
            return _sudachi_tokenizer
        try:
            from sudachipy import dictionary, tokenizer
            _sudachi_tokenizer = dictionary.Dictionary().tokenizer()
            _sudachi_split_mode = tokenizer.Tokenizer.SplitMode.C
        except Exception as exc:
            _sudachi_unavailable = True
            print(
                "[lyrics] SudachiPy unavailable; Japanese romaji will fall "
                f"back to pykakasi: {exc!r}"
            )
    return _sudachi_tokenizer


def _get_pinyin():
    global _pinyin_module, _pinyin_unavailable
    if _pinyin_module is not None or _pinyin_unavailable:
        return _pinyin_module
    try:
        from pypinyin import Style, lazy_pinyin
        _pinyin_module = (Style, lazy_pinyin)
    except Exception as exc:
        _pinyin_unavailable = True
        print(f"[lyrics] pypinyin unavailable; Chinese pinyin disabled: {exc!r}")
    return _pinyin_module


def _get_korean_romanizer():
    global _korean_romanizer_cls, _korean_unavailable
    if _korean_romanizer_cls is not None or _korean_unavailable:
        return _korean_romanizer_cls
    try:
        from korean_romanizer.romanizer import Romanizer
        _korean_romanizer_cls = Romanizer
    except Exception as exc:
        _korean_unavailable = True
        print(f"[lyrics] korean-romanizer unavailable; Korean readings disabled: {exc!r}")
    return _korean_romanizer_cls


def has_kana(text):
    return bool(isinstance(text, str) and _KANA_RE.search(text))


def has_hangul(text):
    return bool(isinstance(text, str) and _HANGUL_RE.search(text))


def has_han(text):
    return bool(isinstance(text, str) and _HAN_RE.search(text))


def has_japanese(text):
    """True when text contains Japanese kana (hiragana/katakana)."""
    return has_kana(text)


def detect_text_language(text):
    """Classify a lyric text as 'japanese', 'korean', 'chinese' or None.

    Kana presence distinguishes Japanese from Chinese; Hangul identifies
    Korean; remaining Han ideographs are treated as Chinese.
    """
    if not isinstance(text, str) or not text:
        return None
    if _KANA_RE.search(text):
        return "japanese"
    if _HANGUL_RE.search(text):
        return "korean"
    if _HAN_RE.search(text):
        return "chinese"
    return None


def detect_lyrics_language(lines):
    """Detect the script for a whole lyric set (lyrics win over per-line)."""
    texts = []
    for line in lines or []:
        text = getattr(line, "text", line)
        if isinstance(text, str):
            texts.append(text)
    return detect_text_language("\n".join(texts))


def _normalize_reading(result):
    result = unicodedata.normalize("NFKC", result)
    result = re.sub(rf"{_OPEN_QUOTE}\s*", '"', result)
    result = re.sub(rf"\s*{_CLOSE_QUOTE}", '"', result)
    result = re.sub(r"\s+", " ", result).strip()
    result = re.sub(r"\s+([,.!?:;~)\]}])", r"\1", result)
    result = re.sub(r"([(\[{])\s+", r"\1", result)
    return result


def _kakasi_hepburn(text, converter):
    try:
        items = converter.convert(text)
    except Exception:
        return ""
    pieces = []
    for item in items:
        value = (item.get("hepburn") or item.get("romaji")
                 or item.get("kunrei") or item.get("orig") or "")
        value = str(value).strip()
        if value:
            pieces.append(value)
    return " ".join(pieces)


@lru_cache(maxsize=1024)
def _japanese_romaji(text):
    if not isinstance(text, str) or not text.strip():
        return ""
    if not (has_kana(text) or has_han(text)):
        return ""
    converter = _get_kakasi()
    if converter is None:
        return ""
    sudachi = _get_sudachi()
    if sudachi is not None and _sudachi_split_mode is not None:
        result = _japanese_romaji_sudachi(
            text, sudachi, _sudachi_split_mode, converter
        )
        if result:
            return result
    return _normalize_reading(_kakasi_hepburn(text, converter))


def _japanese_romaji_sudachi(text, tokenizer_obj, split_mode, converter):
    try:
        with _sudachi_lock:
            matches = list(tokenizer_obj.tokenize(text, split_mode))
    except Exception:
        return ""
    items = []
    for match in matches:
        surface = match.surface()
        if not surface:
            continue
        try:
            reading = match.reading_form() or surface
        except Exception:
            reading = surface
        try:
            pos = match.part_of_speech()[0]
        except Exception:
            pos = ""
        if pos == "助詞" and surface in ("は", "へ", "を"):
            reading = {"は": "ワ", "へ": "エ", "を": "オ"}[surface]
        if not (has_kana(surface) or has_han(surface)):
            # Keep Latin text, numbers, punctuation and symbols as written.
            reading = surface
        items.append([surface, reading, pos])

    # Merge tokens that belong together before converting kana to romaji.
    merged = []
    for surface, reading, pos in items:
        # Some lyric sources OCR the katakana long-vowel mark ー as 一.
        if (surface == "一" and reading == "イチ" and merged
                and _KATAKANA_RE.search(merged[-1][0])):
            merged[-1][0] += surface
            merged[-1][1] += "ー"
            continue
        if reading == "ー" and merged and _KANA_RE.search(merged[-1][1]):
            merged[-1][0] += surface
            merged[-1][1] += "ー"
            continue
        merged.append([surface, reading, pos])

    tokens = []
    for surface, reading, pos in merged:
        if tokens:
            prev_surface, prev_reading, prev_pos = tokens[-1]
            attach = False
            if (prev_reading.endswith("ッ")
                    and (has_kana(reading) or has_han(reading))
                    and surface.strip()):
                attach = True
            elif pos == "助動詞" and prev_pos == "動詞":
                attach = True
            elif pos == "助詞" and surface in ("て", "で") and prev_pos == "動詞":
                attach = True
            elif (pos == "助詞" and prev_pos == "助詞"
                    and (prev_surface + surface) in _COMPOUND_PARTICLES):
                attach = True
            if attach:
                tokens[-1][0] = prev_surface + surface
                tokens[-1][1] = prev_reading + reading
                continue
        tokens.append([surface, reading, pos])

    pieces = []
    for surface, reading, _ in tokens:
        if surface in _ROMANJI_PUNCT:
            piece = _ROMANJI_PUNCT[surface]
        elif not surface.strip():
            piece = ""
        elif not (has_kana(surface) or has_han(surface)):
            piece = surface
        else:
            piece = _kakasi_hepburn(reading, converter)
        piece = str(piece).strip()
        if piece:
            pieces.append(piece)
    if not pieces:
        return ""
    return _normalize_reading(" ".join(pieces))


@lru_cache(maxsize=1024)
def _chinese_pinyin(text):
    if not isinstance(text, str) or not has_han(text):
        return ""
    module = _get_pinyin()
    if module is None:
        return ""
    Style, lazy_pinyin = module
    try:
        parts = [
            str(part).strip()
            for part in lazy_pinyin(text, style=Style.TONE)
            if str(part).strip()
        ]
    except Exception:
        return ""
    return _normalize_reading(" ".join(parts))


@lru_cache(maxsize=1024)
def _korean_romanization(text):
    if not isinstance(text, str) or not has_hangul(text):
        return ""
    cls = _get_korean_romanizer()
    if cls is None:
        return ""
    try:
        result = cls(text).romanize()
    except Exception:
        return ""
    return _normalize_reading(str(result))


@lru_cache(maxsize=2048)
def to_reading(text, language=None):
    """Return a romanized reading for Japanese, Chinese or Korean text.

    ``language`` is the song-level language from ``detect_lyrics_language``;
    it disambiguates kanji-only Japanese lines from Chinese. Per-line script
    markers (Hangul/kana) still take precedence for mixed-language lyrics.
    """
    if not isinstance(text, str) or not text.strip():
        return ""
    if has_hangul(text):
        return _korean_romanization(text)
    if language == "japanese" or has_kana(text):
        if has_kana(text) or has_han(text):
            return _japanese_romaji(text)
    if language == "chinese" or has_han(text):
        if has_han(text):
            return _chinese_pinyin(text)
    return ""


def to_romaji(text, language=None):
    """Japanese romaji compatibility helper; use to_reading for all scripts."""
    if language in (None, "japanese"):
        return _japanese_romaji(text)
    return to_reading(text, language)


_LANGUAGE_CODES = {"japanese": "ja", "chinese": "zh-CN", "korean": "ko"}
_translation_locks = {}


def _translation_target():
    return (LYRICS_TRANSLATION_TARGET or "en").strip() or "en"


def _google_translate_request(text, source, target):
    """Call the Google Translate endpoint, returning (translation, detected)."""
    global _next_request_at
    if not isinstance(text, str) or not text.strip():
        return "", ""
    params = urllib.parse.urlencode({
        "client": "gtx",
        "sl": source,
        "tl": target,
        "dt": "t",
        "q": text,
    })
    request = urllib.request.Request(
        f"{GOOGLE_TRANSLATE_URL}?{params}",
        headers={"User-Agent": USER_AGENT, "Accept": "application/json"},
    )
    with _request_lock:
        wait = _next_request_at - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        try:
            with urllib.request.urlopen(request, timeout=LYRICS_TIMEOUT) as response:
                raw = response.read()
            data = json.loads(raw.decode("utf-8", "replace"))
            _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
        except Exception as exc:
            _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
            print(f"[lyrics] translation request failed: {exc!r}")
            return None
    try:
        if not isinstance(data, list) or not data or not isinstance(data[0], list):
            return None
        translated = "".join(
            str(segment[0])
            for segment in data[0]
            if isinstance(segment, list) and segment and isinstance(segment[0], str)
        )
        detected = ""
        if len(data) > 2 and isinstance(data[2], str):
            detected = data[2]
        return translated, detected
    except Exception:
        return None


def _google_translate_text(text, source, target):
    result = _google_translate_request(text, source, target)
    if result is None:
        return None
    translated, _detected = result
    return translated


def _translate_lines(texts, source, target):
    results = [""] * len(texts)
    pending = [
        (index, text)
        for index, text in enumerate(texts)
        if isinstance(text, str) and text.strip()
    ]
    if not pending:
        return results
    chunks = []
    current = []
    current_len = 0
    for index, text in pending:
        if current and current_len + len(text) + 1 > 4000:
            chunks.append(current)
            current = []
            current_len = 0
        current.append((index, text))
        current_len += len(text) + 1
    if current:
        chunks.append(current)
    for chunk in chunks:
        joined = "\n".join(text for _, text in chunk)
        translated = _google_translate_text(joined, source, target)
        parts = translated.split("\n") if isinstance(translated, str) else []
        if len(parts) == len(chunk):
            for (index, _), part in zip(chunk, parts):
                results[index] = part.strip()
        else:
            for index, text in chunk:
                single = _google_translate_text(text, source, target)
                if isinstance(single, str):
                    results[index] = single.strip()
    return results


def _translate_lines_auto(texts, target):
    """Translate lines with automatic source-language detection.

    Returns ``(translations, detected_language_code)``. Google's detected
    language is used so songs already in the target language don't produce
    duplicate "translations" of themselves.
    """
    results = [""] * len(texts)
    pending = [
        (index, text)
        for index, text in enumerate(texts)
        if isinstance(text, str) and text.strip()
    ]
    if not pending:
        return results, ""
    chunks = []
    current = []
    current_len = 0
    for index, text in pending:
        if current and current_len + len(text) + 1 > 4000:
            chunks.append(current)
            current = []
            current_len = 0
        current.append((index, text))
        current_len += len(text) + 1
    if current:
        chunks.append(current)
    detected_language = ""
    for chunk in chunks:
        joined = "\n".join(text for _, text in chunk)
        response = _google_translate_request(joined, "auto", target)
        if response is not None:
            translated, detected = response
            if detected and not detected_language:
                detected_language = detected
            parts = translated.split("\n") if isinstance(translated, str) else []
            if len(parts) == len(chunk):
                for (index, _), part in zip(chunk, parts):
                    results[index] = part.strip()
                continue
        for index, text in chunk:
            single = _google_translate_request(text, "auto", target)
            if single is not None:
                translated, detected = single
                if detected and not detected_language:
                    detected_language = detected
                if isinstance(translated, str):
                    results[index] = translated.strip()
    return results, detected_language


def _align_provided_translations(lines, tlyric_text):
    if not isinstance(tlyric_text, str) or not tlyric_text.strip():
        return []
    translated_lines = parse_lrc(tlyric_text)
    if not translated_lines:
        return []
    aligned = []
    used = set()
    for line in lines:
        best_index = None
        best_delta = None
        for index, translated in enumerate(translated_lines):
            if index in used:
                continue
            delta = abs(translated.time - line.time)
            if delta <= 0.35 and (best_delta is None or delta < best_delta):
                best_index = index
                best_delta = delta
        if best_index is None:
            aligned.append("")
        else:
            used.add(best_index)
            aligned.append(translated_lines[best_index].text)
    if not any(aligned) and len(translated_lines) == len(lines):
        return [translated.text for translated in translated_lines]
    return aligned


def needs_translation(result, song=None):
    if result is None or result.status != "ready" or not result.lines:
        return False
    return getattr(result, "translation_target", "") != _translation_target()


def ensure_translations(result, song=None):
    """Populate result.translations for the configured target language.

    Japanese, Chinese and Korean keep the existing explicit-language pipeline;
    other languages use Google Translate's automatic language detection so
    translations work for every language. Prefers a translation supplied by
    the lyrics source (NetEase tlyric) when translating to Chinese, otherwise
    uses the online translator and falls back to the supplied translation if
    the translator is unavailable.
    """
    if result is None or result.status != "ready" or not result.lines:
        return False
    target = _translation_target()
    if getattr(result, "translation_target", "") == target:
        return False
    lock_key = song.get("song_id") if isinstance(song, dict) else id(result)
    lock = _translation_locks.setdefault(lock_key, threading.Lock())
    with lock:
        if getattr(result, "translation_target", "") == target:
            return False
        language = detect_lyrics_language(result.lines)
        if language is None and isinstance(song, dict):
            metadata = " ".join(
                str(song.get(key) or "")
                for key in ("song_name", "song_artist", "song_album", "song_track")
            )
            language = detect_text_language(metadata)
        source = _LANGUAGE_CODES.get(language or "")
        if source and source.split("-")[0].lower() == target.split("-")[0].lower():
            result.translations = []
            result.translation_target = target
            return False
        provided = [
            str(text or "")
            for text in (getattr(result, "provided_translations", []) or [])
        ]
        if len(provided) != len(result.lines):
            provided = []
        texts = [line.text for line in result.lines]
        if source:
            # Keep the existing CJK pipeline (and its bundled readings).
            if target.lower().startswith("zh") and any(provided):
                translations = provided
            else:
                translations = _translate_lines(texts, source, target)
                if not any(translations) and any(provided):
                    translations = provided
        else:
            # Other languages: detect the source language (Google auto) and
            # translate the lyrics to the configured target language.
            translations, detected = _translate_lines_auto(texts, target)
            if detected and detected.split("-")[0].lower() == target.split("-")[0].lower():
                translations = []
            elif not any(translations) and any(provided):
                translations = provided
        result.translations = [str(text or "").strip() for text in translations]
        result.translation_target = target
        return any(result.translations)


def _clip_field(text, limit=FIELD_LIMIT):
    """Clip rendered lyrics to Discord's field limit without breaking bold."""
    if len(text) <= limit:
        return text
    cut = text[:limit]
    if cut.count("**") % 2 == 1:
        cut = cut[:max(0, limit - 4)]
        if cut.endswith("*"):
            cut = cut[:-1]
        cut += "**…"
    else:
        if cut.endswith("*"):
            cut = cut[:-1]
        cut = cut[:max(0, limit - 1)] + "…"
    return cut[:limit]


def current_line_index(lines, elapsed):
    """Index of the last line whose timestamp is at or before elapsed."""
    index = -1
    for i, line in enumerate(lines):
        if line.time <= elapsed + 1e-6:
            index = i
        else:
            break
    return index


def _render_line(text, active):
    escaped = _escape_markdown(text)
    return f"**{escaped}**" if active else escaped


def render_window(lines, elapsed, song_duration=None, window_lines=None,
                  show_translation=False, translations=None):
    """Render the line window around elapsed, bolding the active line."""
    if not lines:
        return ""
    size = window_lines or LYRICS_LINES
    if size < 1:
        size = 1
    if size % 2 == 0:
        size -= 1
    if size < 1:
        size = 1

    index = current_line_index(lines, elapsed)
    if index < 0:
        start = 0
        end = min(len(lines), size)
    else:
        radius = size // 2
        start = index - radius
        start = max(0, min(start, max(0, len(lines) - size)))
        end = min(len(lines), start + size)

    language = detect_lyrics_language(lines)
    groups = []
    for j in range(start, end):
        line = lines[j]
        active = j == index
        secondary = None
        if show_translation and translations and j < len(translations):
            secondary = translations[j]
        if not secondary:
            secondary = to_reading(line.text, language)
        group = []
        if secondary:
            group.append(_render_line(secondary, active))
        group.append(_render_line(line.text, active))
        groups.append(group)
    rendered = []
    for group_index, group in enumerate(groups):
        if group_index > 0:
            rendered.append("")
        rendered.extend(group)
    return _clip_field("\n".join(rendered))


def render_field(result, elapsed, duration=None, show_translation=False):
    """Return the value for the Lyrics field based on the current state."""
    if result is None:
        return LOADING_TEXT
    if result.error:
        return ERROR_TEXT
    if result.status == "instrumental":
        return INSTRUMENTAL_TEXT
    if result.status == "ready" and result.lines:
        return (render_window(
            result.lines,
            elapsed + LYRICS_OFFSET,
            duration,
            show_translation=show_translation,
            translations=getattr(result, "translations", None),
        ) or UNAVAILABLE_TEXT)
    return UNAVAILABLE_TEXT


# ---------------------------------------------------------------------------
# Local per-song storage
# ---------------------------------------------------------------------------

_SAFE_ID_RE = re.compile(r"[^A-Za-z0-9_.-]")


def _lyrics_path(song_id):
    if song_id is None:
        return None
    safe = _SAFE_ID_RE.sub("_", str(song_id)).strip(".")
    if not safe:
        return None
    return os.path.join(LYRICS_DIR, f"{safe}.json")


def save_lyrics(song_id, result):
    path = _lyrics_path(song_id)
    if path is None or result is None:
        return False
    if result.status not in ("ready", "instrumental"):
        return False
    data = {
        "song_id": str(song_id),
        "track_name": result.track_name,
        "artist_name": result.artist_name,
        "album_name": result.album_name,
        "duration": result.duration,
        "instrumental": bool(result.instrumental),
        "synced_lyrics": result.synced_lyrics,
        "plain_lyrics": result.plain_lyrics,
        "translations": list(getattr(result, "translations", []) or []),
        "translation_target": str(getattr(result, "translation_target", "") or ""),
        "fetched_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
    }
    tmp = path + ".tmp"
    try:
        os.makedirs(LYRICS_DIR, exist_ok=True)
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=2)
        os.replace(tmp, path)
        return True
    except Exception as exc:
        print(f"[lyrics] could not save {song_id}: {exc!r}")
        try:
            os.remove(tmp)
        except OSError:
            pass
        return False


def load_lyrics(song_id):
    path = _lyrics_path(song_id)
    if path is None or not os.path.exists(path):
        return None
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except Exception:
        return None
    if not isinstance(data, dict):
        return None
    synced = data.get("synced_lyrics")
    if not isinstance(synced, str):
        synced = ""
    plain = data.get("plain_lyrics")
    if not isinstance(plain, str):
        plain = ""
    instrumental = bool(data.get("instrumental"))
    lines = parse_lrc(synced) if synced.strip() else []
    if instrumental:
        status = "instrumental"
    elif lines:
        status = "ready"
    else:
        return None
    raw_translations = data.get("translations")
    translations = []
    if isinstance(raw_translations, list):
        translations = [
            text if isinstance(text, str) else ""
            for text in raw_translations
        ]
    if len(translations) < len(lines):
        translations.extend([""] * (len(lines) - len(translations)))
    elif len(translations) > len(lines):
        translations = translations[:len(lines)]
    return LyricsResult(
        status=status,
        lines=lines,
        synced_lyrics=synced,
        plain_lyrics=plain,
        instrumental=instrumental,
        record_id=data.get("id"),
        track_name=str(data.get("track_name") or ""),
        artist_name=str(data.get("artist_name") or ""),
        album_name=str(data.get("album_name") or ""),
        duration=_to_float(data.get("duration")),
        translations=translations,
        translation_target=str(data.get("translation_target") or ""),
    )


def has_local_lyrics(song_id):
    path = _lyrics_path(song_id)
    return path is not None and os.path.exists(path)


def delete_lyrics(song_id):
    path = _lyrics_path(song_id)
    if path is None:
        return
    try:
        os.remove(path)
    except OSError:
        pass


def _cached_result_matches_song(result, song):
    """True when a cached lyric result matches the song's title/artist."""
    if result is None or not isinstance(song, dict):
        return False
    queries = extract_query_variants(song)
    if not queries:
        return True
    result_track = _normalize_match_text(getattr(result, "track_name", ""))
    result_artist = _normalize_match_text(getattr(result, "artist_name", ""))
    result_duration = _to_float(getattr(result, "duration", 0))
    for query in queries:
        query_track = _normalize_match_text(query.track)
        if not query_track or not result_track:
            continue
        if not (
            query_track == result_track
            or query_track in result_track
            or result_track in query_track
        ):
            continue
        if (query.duration > 0 and result_duration > 0
                and abs(query.duration - result_duration) <= 60):
            return True
        query_artist = _normalize_match_text(query.artist)
        if query_artist and result_artist and (
            query_artist == result_artist
            or query_artist in result_artist
            or result_artist in query_artist
        ):
            return True
        if query.duration <= 0 and result_duration <= 0:
            return True
    return False


def load_lyrics_for_song(song):
    """Load cached lyrics only if they match the song metadata."""
    song_id = song.get("song_id") if isinstance(song, dict) else None
    cached = load_lyrics(song_id)
    if cached is None:
        return None
    if not _cached_result_matches_song(cached, song):
        print(f"[lyrics] cached lyrics mismatch for {song_id}; refetching")
        delete_lyrics(song_id)
        return None
    return cached


def has_valid_local_lyrics(song):
    return load_lyrics_for_song(song) is not None


# ---------------------------------------------------------------------------
# LRCLIB lookup
# ---------------------------------------------------------------------------

_BRACKET_RE = re.compile(
    r"\s*[\(\[\{【「『〈《〔]\s*([^\)\]\}】」』〉》〕]*)\s*[\)\]\}】」』〉》〕]\s*"
)
_TRACK_NOISE = (
    "official", "video", "audio", "lyric", "lyrics", "mv", "m/v",
    "music video", "music clip", "visualizer", "visualiser", "hd", "4k", "8k",
    "remaster", "remastered", "color coded", "color-coded", "eng sub",
    "full version", "short version",
    "公式", "オフィシャル", "ミュージックビデオ", "ミュージック・ビデオ",
    "ミュージッククリップ", "リリックビデオ", "リリック・ビデオ", "リリック",
    "歌詞付き", "歌詞あり", "歌詞", "動画", "高画質", "高音質", "フルバージョン",
    "ショートバージョン", "フルサイズ", "公式ビデオ",
)
_TRAILING_NOISE_RE = re.compile(
    r"\s*(?:[-–—|:／/]\s*)?(?:"
    r"official\s+(?:music\s+)?(?:video|audio|lyric\s+video|music\s+clip|visuali[sz]er)|"
    r"lyric\s+video|music\s+video|music\s+clip|visualizer|visualiser|mv|m/v|"
    r"公式\s*(?:mv|music\s*video|ミュージックビデオ|ミュージック・ビデオ|"
    r"ミュージッククリップ|動画|オーディオ|音源|ビデオ)?|"
    r"オフィシャル\s*(?:mv|music\s*video|ミュージックビデオ|"
    r"ミュージック・ビデオ|動画|ビデオ)?|"
    r"ミュージックビデオ|ミュージック・ビデオ|ミュージッククリップ|"
    r"リリックビデオ|リリック・ビデオ|公式ビデオ|"
    r"歌詞付き|歌詞あり|歌詞|full\s*(?:ver\.?|version)|"
    r"short\s*(?:ver\.?|version)|フルバージョン|ショートバージョン|フルサイズ"
    r")\s*$",
    re.IGNORECASE,
)
_QUOTED_RE = re.compile(r"[「『]([^」』]+)[」』]")
_TITLE_SEPARATOR_RE = re.compile(r"\s+[-–—/]\s+|\s*[|｜]\s*")
_LEADING_BRACKET_RE = re.compile(
    r"^[\(\[\{【]\s*([^\)\]\}】]+)\s*[\)\]\}】]\s*(.+)$"
)
_FEAT_BRACKET_RE = re.compile(
    r"\s*[\(\[\{【][^\)\]\}】]*(?:\bfeat\.|\bfeat\b|\bft\.|\bft\b|\bfeaturing\b)"
    r"[^\)\]\}】]*[\)\]\}】]\s*",
    re.IGNORECASE,
)
_TRAILING_FEAT_RE = re.compile(
    r"\s*(?:[-–—|:]\s*)?(?:\bfeat\.|\bfeat\b|\bft\.|\bft\b|\bfeaturing\b)\s*.+$",
    re.IGNORECASE,
)


def _strip_feat_credit(text):
    value = unicodedata.normalize("NFKC", str(text or "")).strip()
    if not value:
        return ""
    previous = None
    while value != previous:
        previous = value
        value = _FEAT_BRACKET_RE.sub(" ", value)
        value = _TRAILING_FEAT_RE.sub("", value)
        value = value.strip(" -–—|:／/")
    return re.sub(r"\s+", " ", value).strip()


def _is_track_noise(body):
    lowered = body.casefold()
    return any(word in lowered for word in _TRACK_NOISE)


def clean_track_name(title):
    value = unicodedata.normalize("NFKC", str(title or "")).strip()
    if not value:
        return ""
    previous = None
    while value != previous:
        previous = value
        value = _BRACKET_RE.sub(
            lambda m: "" if _is_track_noise(m.group(1)) else m.group(0), value
        )
        value = _TRAILING_NOISE_RE.sub("", value)
        value = value.strip(" -–—|:／/")
    return re.sub(r"\s+", " ", value).strip()


def clean_artist_name(artist):
    if isinstance(artist, (list, tuple)):
        artist = ", ".join(str(item) for item in artist if item)
    value = unicodedata.normalize("NFKC", str(artist or "")).strip()
    if not value:
        return ""
    original = value
    value = re.sub(r"\s*-\s*Topic\s*$", "", value, flags=re.IGNORECASE)
    value = re.sub(
        r"\s*Official\s+(?:Artist\s+)?(?:YouTube\s+)?Channel\s*$",
        "", value, flags=re.IGNORECASE,
    )
    value = re.sub(
        r"\s*公式\s*(?:YouTube\s*)?チャンネル\s*$",
        "", value, flags=re.IGNORECASE,
    )
    value = re.sub(
        r"\s*オフィシャル\s*(?:YouTube\s*)?チャンネル\s*$",
        "", value, flags=re.IGNORECASE,
    )
    value = re.sub(r"\s*公式\s*$", "", value)
    value = re.sub(r"\s*チャンネル\s*$", "", value)
    value = re.sub(r"\s*VEVO\s*$", "", value, flags=re.IGNORECASE)
    value = re.sub(r"\s+", " ", value).strip()
    return value or original


def _strip_artist_prefix(track, artist):
    """Turn 'Artist - Song' into 'Song' when the title repeats the artist."""
    if not track or not artist:
        return track
    if track.casefold().startswith(artist.casefold()):
        rest = track[len(artist):]
        match = re.match(r"\s*[-–—|:／/]\s*(.+)", rest)
        if match:
            stripped = match.group(1).strip()
            if stripped:
                return stripped
    return track


def _extract_quoted_title(track):
    matches = list(_QUOTED_RE.finditer(str(track or "").strip()))
    if not matches:
        return ""
    inner = matches[-1].group(1).strip()
    return inner


def _leading_bracket_parts(track):
    value = unicodedata.normalize("NFKC", str(track or "")).strip()
    match = _LEADING_BRACKET_RE.match(value)
    if not match:
        return None
    bracket = match.group(1).strip()
    rest = match.group(2).strip()
    if not bracket or not rest or _is_track_noise(bracket):
        return None
    return bracket, rest


def _add_unique(values, value):
    value = re.sub(r"\s+", " ", str(value or "")).strip()
    if not value:
        return False
    if any(existing.casefold() == value.casefold() for existing in values):
        return False
    values.append(value)
    return True


_TITLE_ARTIST_NOISE = (
    "アニメ", "オープニング", "エンディング", "主題歌", "挿入歌",
    "ノンクレジット", "映像", "キャラクター",
)


def _artist_from_title(title):
    value = unicodedata.normalize("NFKC", str(title or "")).strip()
    if not value:
        return ""
    leading = _leading_bracket_parts(value)
    if leading is not None:
        bracket, _rest = leading
        if len(bracket) <= 50:
            return clean_artist_name(bracket)
    matches = list(_QUOTED_RE.finditer(value))
    if not matches:
        return ""
    prefix = value[:matches[-1].start()].strip()
    if not prefix:
        return ""
    parts = re.split(r"\s*[|｜/／]\s*", prefix)
    candidate = parts[-1].strip(" -–—:：")
    if not candidate or len(candidate) > 50:
        return ""
    lowered = candidate.casefold()
    if any(word in lowered for word in _TITLE_ARTIST_NOISE):
        return ""
    return clean_artist_name(candidate)


def _artist_variants(song):
    variants = []
    meta_artist = clean_artist_name(song.get("song_artist_meta"))
    if meta_artist:
        _add_unique(variants, meta_artist)
    title_artist = _artist_from_title(clean_track_name(song.get("song_name")))
    if title_artist:
        _add_unique(variants, title_artist)
    channel_artist = clean_artist_name(song.get("song_artist"))
    if channel_artist:
        _add_unique(variants, channel_artist)
    base = list(variants)
    for artist in base:
        parts = re.split(
            r"\s*(?:/|／|,|、|&|×|\bfeat\.?\b|\bft\.?\b)\s*",
            artist,
            flags=re.IGNORECASE,
        )
        for part in parts:
            part = clean_artist_name(part)
            if part and part.casefold() != artist.casefold():
                _add_unique(variants, part)
    return variants


def _track_variants(song, artists):
    variants = []

    def add_track(value):
        value = re.sub(r"\s+", " ", str(value or "")).strip()
        if not value:
            return
        without_feat = _strip_feat_credit(value)
        if without_feat and without_feat.casefold() != value.casefold():
            _add_unique(variants, without_feat)
        _add_unique(variants, value)

    if song.get("song_track"):
        add_track(clean_track_name(song.get("song_track")))
    title = clean_track_name(song.get("song_name"))
    if title:
        for artist in artists:
            without_artist = _strip_artist_prefix(title, artist)
            if without_artist != title:
                add_track(without_artist)
        quoted = _extract_quoted_title(title)
        if quoted:
            add_track(quoted)
        leading = _leading_bracket_parts(title)
        if leading is not None:
            bracket, rest = leading
            if any(
                bracket.casefold() in artist.casefold()
                or artist.casefold() in bracket.casefold()
                for artist in artists
            ):
                add_track(rest)
        separators = list(_TITLE_SEPARATOR_RE.finditer(title))
        fallback_parts = []
        if separators:
            last = separators[-1]
            prefix = title[:last.start()].strip()
            suffix = title[last.end():].strip()
            norm_artists = {_normalize_match_text(artist) for artist in artists}
            suffix_is_artist = _normalize_match_text(suffix) in norm_artists
            prefix_is_artist = _normalize_match_text(prefix) in norm_artists
            if suffix_is_artist:
                if prefix:
                    add_track(prefix)
            elif prefix_is_artist:
                if suffix:
                    add_track(suffix)
            else:
                fallback_parts = [suffix, prefix]
        add_track(title)
        for part in fallback_parts:
            add_track(part)
    return variants


def extract_query_variants(song):
    if not isinstance(song, dict):
        return []
    album = unicodedata.normalize(
        "NFKC", str(song.get("song_album") or "")
    ).strip()
    duration = _to_float(song.get("song_duration"))
    artists = _artist_variants(song)
    tracks = _track_variants(song, artists)
    if not tracks:
        return []
    queries = []
    seen = set()

    def add(track, artist):
        key = (track.casefold(), artist.casefold())
        if key in seen:
            return
        seen.add(key)
        queries.append(LyricsQuery(
            track=track, artist=artist, album=album, duration=duration
        ))

    for track in tracks:
        if artists:
            for artist in artists:
                add(track, artist)
        else:
            add(track, "")
    return queries


def extract_query_metadata(song):
    variants = extract_query_variants(song)
    return variants[0] if variants else LyricsQuery()


class LyricsRequestError(Exception):
    """Raised when LRCLIB cannot be reached after retries."""


_request_lock = threading.Lock()
_next_request_at = 0.0


def _retry_wait(attempt, retry_after=None):
    wait = None
    if retry_after is not None:
        try:
            wait = float(str(retry_after).strip())
        except (TypeError, ValueError):
            wait = None
    if wait is None:
        wait = min(2.0 * (attempt + 1), 10.0)
    wait = max(0.5, min(wait, 60.0))
    return wait * (1.0 + random.uniform(0.0, 0.25))


def _request_json(url, timeout=None):
    global _next_request_at
    timeout = LYRICS_TIMEOUT if timeout is None else timeout
    request = urllib.request.Request(
        url,
        headers={"User-Agent": USER_AGENT, "Accept": "application/json"},
    )
    last_error = None
    for attempt in range(LYRICS_REQUEST_RETRIES):
        with _request_lock:
            wait = _next_request_at - time.monotonic()
            if wait > 0:
                time.sleep(wait)
            try:
                with urllib.request.urlopen(request, timeout=timeout) as response:
                    raw = response.read()
                data = json.loads(raw.decode("utf-8", "replace"))
                _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
                return data
            except urllib.error.HTTPError as exc:
                code = exc.code
                _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
                if code == 404:
                    return None
                if code in (429, 500, 502, 503, 504):
                    headers = getattr(exc, "headers", None)
                    retry_after = (
                        headers.get("Retry-After") if headers is not None else None
                    )
                    delay = _retry_wait(attempt, retry_after)
                    last_error = f"HTTP {code}"
                    if attempt + 1 < LYRICS_REQUEST_RETRIES:
                        print(f"[lyrics] LRCLIB HTTP {code}; retrying in {delay:.1f}s")
                        _next_request_at = time.monotonic() + delay
                        continue
                    print(f"[lyrics] LRCLIB HTTP {code} after retries for {url}")
                    break
                print(f"[lyrics] LRCLIB HTTP {code} for {url}")
                return None
            except Exception as exc:
                last_error = repr(exc)
                _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
                delay = _retry_wait(attempt)
                if attempt + 1 < LYRICS_REQUEST_RETRIES:
                    print(f"[lyrics] LRCLIB request failed ({exc!r}); retrying in {delay:.1f}s")
                    _next_request_at = time.monotonic() + delay
                    continue
                print(f"[lyrics] LRCLIB request failed after retries: {exc!r}")
                break
    raise LyricsRequestError(last_error or "Lyrics request failed")


def _build_url(path, params):
    return f"{LRCLIB_BASE}{path}?{urllib.parse.urlencode(params)}"


def _fold_kana(char):
    code = ord(char)
    if 0x30A1 <= code <= 0x30F6:
        return chr(code - 0x60)
    return char


def _normalize_match_text(value):
    normalized = unicodedata.normalize("NFKC", str(value or "")).casefold()
    parts = []
    pending_space = False
    for char in normalized:
        if char.isalnum():
            if pending_space and parts:
                parts.append(" ")
            parts.append(_fold_kana(char))
            pending_space = False
        else:
            pending_space = True
    return "".join(parts).strip()


def _record_to_result(record):
    if not isinstance(record, dict):
        return None
    synced = record.get("syncedLyrics")
    if not isinstance(synced, str):
        synced = ""
    plain = record.get("plainLyrics")
    if not isinstance(plain, str):
        plain = ""
    instrumental = bool(record.get("instrumental"))
    lines = parse_lrc(synced) if synced.strip() else []
    if instrumental:
        status = "instrumental"
    elif lines:
        status = "ready"
    else:
        status = "unavailable"
    return LyricsResult(
        status=status,
        lines=lines,
        synced_lyrics=synced,
        plain_lyrics=plain,
        instrumental=instrumental,
        record_id=record.get("id"),
        track_name=str(record.get("trackName") or ""),
        artist_name=str(record.get("artistName") or ""),
        album_name=str(record.get("albumName") or ""),
        duration=_to_float(record.get("duration")),
    )


def _candidate_score(record, query):
    if not isinstance(record, dict):
        return None
    synced = record.get("syncedLyrics")
    has_synced = isinstance(synced, str) and bool(synced.strip())
    if not has_synced and not record.get("instrumental"):
        return None
    text_score = 0.0
    record_track = _normalize_match_text(record.get("trackName"))
    query_track = _normalize_match_text(query.track)
    if query_track and record_track:
        if record_track == query_track:
            text_score += 12
        elif query_track in record_track or record_track in query_track:
            text_score += 6
    record_artist = _normalize_match_text(record.get("artistName"))
    query_artist = _normalize_match_text(query.artist)
    if query_artist and record_artist:
        if record_artist == query_artist:
            text_score += 8
        elif query_artist in record_artist or record_artist in query_artist:
            text_score += 4
    if text_score <= 0:
        return None
    score = text_score * 10
    record_duration = _to_float(record.get("duration"))
    if query.duration > 0 and record_duration > 0:
        delta = abs(record_duration - query.duration)
        if delta > 90 and text_score < 12:
            return None
        score -= min(delta, 60)
    if has_synced:
        score += 2
    else:
        score -= 1
    return score


def _pick_candidate(candidates, query):
    best = None
    best_score = None
    for record in candidates:
        score = _candidate_score(record, query)
        if score is None:
            continue
        if best_score is None or score > best_score:
            best = record
            best_score = score
    return best


def _pick_for_queries(candidates, queries):
    best = None
    best_score = None
    for record in candidates:
        score = None
        for query in queries:
            value = _candidate_score(record, query)
            if value is not None and (score is None or value > score):
                score = value
        if score is not None and (best_score is None or score > best_score):
            best = record
            best_score = score
    return best


def _is_strong_match(record, query):
    if not isinstance(record, dict):
        return False
    synced = record.get("syncedLyrics")
    if not (isinstance(synced, str) and synced.strip()) \
            and not record.get("instrumental"):
        return False
    record_track = _normalize_match_text(record.get("trackName"))
    query_track = _normalize_match_text(query.track)
    if not record_track or not query_track or record_track != query_track:
        return False
    record_artist = _normalize_match_text(record.get("artistName"))
    query_artist = _normalize_match_text(query.artist)
    if query_artist and record_artist:
        if not (record_artist == query_artist
                or query_artist in record_artist
                or record_artist in query_artist):
            return False
    record_duration = _to_float(record.get("duration"))
    if query.duration > 0 and record_duration > 0:
        if abs(record_duration - query.duration) > 45:
            return False
    return True


def _lookup_record_sync(song):
    queries = extract_query_variants(song)
    if not queries:
        return None
    primary = queries[0]

    if primary.track and primary.artist and primary.duration > 0:
        base_params = {
            "track_name": primary.track,
            "artist_name": primary.artist,
            "duration": int(round(primary.duration)),
        }
        get_params = []
        if primary.album:
            get_params.append({**base_params, "album_name": primary.album})
        get_params.append(base_params)
        for params in get_params:
            exact = _request_json(_build_url("/get", params))
            if isinstance(exact, dict):
                result = _record_to_result(exact)
                if result is not None and result.status in ("ready", "instrumental"):
                    return result
                break

    candidates = []

    def add_records(data):
        if isinstance(data, list):
            candidates.extend(data)
        elif isinstance(data, dict):
            candidates.append(data)

    def has_strong(candidate):
        return candidate is not None and any(
            _is_strong_match(candidate, query) for query in queries
        )

    search_queries = []
    seen_search = set()
    for query in queries:
        if not query.track:
            continue
        key = (query.track.casefold(), query.artist.casefold())
        if key in seen_search:
            continue
        seen_search.add(key)
        search_queries.append(query)
        if len(search_queries) >= 4:
            break

    for query in search_queries:
        params = {"track_name": query.track}
        if query.artist:
            params["artist_name"] = query.artist
        add_records(_request_json(_build_url("/search", params)))
        best = _pick_for_queries(candidates, queries)
        if has_strong(best):
            result = _record_to_result(best)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    # Free-text search fallback with the primary and an alternate query.
    q_strings = []
    seen_q = set()
    for query in queries[:3]:
        text = f"{query.track} {query.artist}".strip()
        key = text.casefold()
        if text and key not in seen_q:
            seen_q.add(key)
            q_strings.append(text)
        if len(q_strings) >= 2:
            break
    for text in q_strings:
        add_records(_request_json(_build_url("/search", {"q": text})))
        best = _pick_for_queries(candidates, queries)
        if has_strong(best):
            result = _record_to_result(best)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    # Last resort: search by track title alone, which helps when the artist
    # is credited differently (e.g. English metadata vs a Japanese credit).
    if primary.track and primary.track.casefold() not in seen_q:
        add_records(_request_json(_build_url("/search", {"q": primary.track})))
        best = _pick_for_queries(candidates, queries)
        if has_strong(best):
            result = _record_to_result(best)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    best = _pick_for_queries(candidates, queries)
    if best is not None:
        result = _record_to_result(best)
        if result is not None and result.status in ("ready", "instrumental"):
            return result
    return None


# ---------------------------------------------------------------------------
# NetEase Cloud Music lookup (preferred for Japanese/CJK songs)
# ---------------------------------------------------------------------------

NETEASE_API = "https://music.163.com/api"
_NETEASE_HEADERS = {
    "User-Agent": USER_AGENT,
    "Referer": "https://music.163.com/",
    "Accept": "application/json",
}
_NETEASE_CREDIT_RE = re.compile(
    r"^\s*(?:"
    r"作词|作詞|作曲|编曲|編曲|词曲|词|曲|填词|填詞|"
    r"音乐总监|音樂總監|音响总监|音響總監|制作统筹|製作統籌|编曲监听|編曲監聽|"
    r"音乐制作|音樂製作|音乐工程|音樂工程|乐队统筹|樂隊統籌|音频编辑|音頻編輯|"
    r"制作人|製作人|总监制|總監製|监制|監製|制片人|製片人|总策划|總策劃|策划|策劃|"
    r"统筹|統籌|监修|監修|顾问|顧問|"
    r"钢琴|鋼琴|键盘|鍵盤|吉他|贝斯|貝斯|鼓|合音|和声|和聲|弦乐|弦樂|"
    r"录音|錄音|混音|母带|母帶|后期|後期|制作|製作|"
    r"导演|導演|摄影|攝影|美术|美術|造型|化妆|化妝|灯光|燈光|剪辑|剪輯|调色|調色|"
    r"特效|动画|動畫|字幕|翻译|翻譯|校对|校對|出品|发行|發行|宣发|宣發|"
    r"鸣谢|鳴謝|感谢|感謝|"
    r"Lyrics?|Composer|Arranger|Producer|Mix(?:ing)?|Master(?:ing)?|"
    r"Engineer|Recording|Vocal(?:s)?|Guitar|Bass|Drums?|Keyboard|Piano|"
    r"Backing\s+Vocals?|Chorus|Director|Design(?:er)?|Editor"
    r")\s*[/／]?\s*"
    r"(?:混音|母带|母帶|制作|製作|总监|總監|统筹|統籌|编辑|編輯)?"
    r"\s*[:：]",
    re.IGNORECASE,
)
_NETEASE_INSTRUMENTAL_HINTS = (
    "纯音乐", "純音樂", "此歌曲为没有填词的纯音乐", "instrumental",
)


def is_japanese_song(song):
    """True when song metadata looks Japanese/CJK (kana, Hangul or Han)."""
    if not isinstance(song, dict):
        return False
    for key in ("song_name", "song_artist", "song_album", "song_track"):
        if detect_text_language(str(song.get(key) or "")) is not None:
            return True
    return False


def _netease_get(path, params):
    global _next_request_at
    url = f"{NETEASE_API}{path}?{urllib.parse.urlencode(params)}"
    request = urllib.request.Request(url, headers=_NETEASE_HEADERS)
    with _request_lock:
        wait = _next_request_at - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        try:
            with urllib.request.urlopen(request, timeout=LYRICS_TIMEOUT) as response:
                raw = response.read()
            data = json.loads(raw.decode("utf-8", "replace"))
            _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
            return data
        except Exception as exc:
            _next_request_at = time.monotonic() + LYRICS_REQUEST_INTERVAL
            raise LyricsRequestError(f"NetEase request failed: {exc!r}") from exc


def _netease_candidate(raw):
    artists = raw.get("artists") or raw.get("ar") or []
    artist_names = [
        str(artist.get("name") or "")
        for artist in artists
        if isinstance(artist, dict) and artist.get("name")
    ]
    album = raw.get("album") or raw.get("al") or {}
    duration_ms = raw.get("duration")
    if duration_ms is None:
        duration_ms = raw.get("dt")
    duration_ms = _to_float(duration_ms)
    return {
        "id": raw.get("id"),
        "name": str(raw.get("name") or ""),
        "artists": artist_names,
        "album": str(album.get("name") or "") if isinstance(album, dict) else "",
        "duration": duration_ms / 1000.0 if duration_ms else 0.0,
    }


def _netease_record(candidate):
    # Adapt the candidate to the LRCLIB scoring helpers.
    return {
        "id": candidate["id"],
        "trackName": candidate["name"],
        "artistName": ", ".join(candidate["artists"]),
        "albumName": candidate["album"],
        "duration": candidate["duration"],
        "syncedLyrics": "netease",
        "instrumental": False,
    }


def _clean_netease_lrc(text):
    if not isinstance(text, str):
        return ""
    kept = []
    for raw_line in text.splitlines():
        content = raw_line.strip()
        if content:
            stripped = _TIMESTAMP_RE.sub("", content).strip()
            if _NETEASE_CREDIT_RE.match(stripped):
                continue
        kept.append(raw_line)
    return "\n".join(kept)


def _netease_result(candidate, status, lines=None, synced=""):
    return LyricsResult(
        status=status,
        lines=lines or [],
        synced_lyrics=synced,
        plain_lyrics="",
        instrumental=status == "instrumental",
        record_id=f"netease:{candidate['id']}",
        track_name=candidate["name"],
        artist_name=", ".join(candidate["artists"]),
        album_name=candidate["album"],
        duration=candidate["duration"],
    )


def _lookup_netease_sync(song):
    queries = extract_query_variants(song)
    if not queries:
        return None
    candidates = {}
    for query in queries[:4]:
        terms = " ".join(part for part in (query.track, query.artist) if part).strip()
        if not terms:
            continue
        data = _netease_get("/cloudsearch/pc", {
            "s": terms,
            "type": 1,
            "offset": 0,
            "total": "true",
            "limit": 6,
        })
        result = data.get("result") if isinstance(data, dict) else None
        songs = result.get("songs") if isinstance(result, dict) else None
        if not isinstance(songs, list):
            continue
        for raw in songs:
            if not isinstance(raw, dict):
                continue
            candidate = _netease_candidate(raw)
            if candidate["id"] is None or not candidate["name"]:
                continue
            score = _candidate_score(_netease_record(candidate), query)
            if score is None:
                continue
            existing = candidates.get(candidate["id"])
            if existing is None or score > existing["score"]:
                candidates[candidate["id"]] = {
                    "candidate": candidate,
                    "score": score,
                }
    if not candidates:
        return None
    ranked = sorted(
        candidates.values(), key=lambda item: item["score"], reverse=True
    )
    for entry in ranked[:3]:
        candidate = entry["candidate"]
        data = _netease_get("/song/lyric", {
            "id": candidate["id"],
            "lv": 1,
            "kv": 1,
            "tv": -1,
        })
        lrc_block = data.get("lrc") if isinstance(data, dict) else None
        raw_lrc = lrc_block.get("lyric") if isinstance(lrc_block, dict) else ""
        if not isinstance(raw_lrc, str) or not raw_lrc.strip():
            continue
        cleaned = _clean_netease_lrc(raw_lrc)
        lines = parse_lrc(cleaned)
        lowered = raw_lrc.lower()
        if len(lines) <= 1 and any(
            hint in raw_lrc or hint in lowered
            for hint in _NETEASE_INSTRUMENTAL_HINTS
        ):
            return _netease_result(candidate, "instrumental")
        if lines:
            result = _netease_result(
                candidate, "ready", lines=lines, synced=cleaned
            )
            tlyric_block = data.get("tlyric") if isinstance(data, dict) else None
            tlyric = (
                tlyric_block.get("lyric")
                if isinstance(tlyric_block, dict) else ""
            )
            result.provided_translations = _align_provided_translations(
                lines, tlyric
            )
            return result
    return None


def lookup_lyrics(song):
    """Blocking lyrics lookup; NetEase first for Japanese/CJK songs, then LRCLIB."""
    if is_japanese_song(song):
        try:
            result = _lookup_netease_sync(song)
        except LyricsRequestError as exc:
            print(f"[lyrics] NetEase unavailable: {exc}")
            result = None
        except Exception as exc:
            print(f"[lyrics] NetEase lookup error: {exc!r}")
            result = None
        if result is not None and result.status in ("ready", "instrumental"):
            if result.status == "ready":
                try:
                    ensure_translations(result, song)
                except Exception as exc:
                    print(f"[lyrics] translation error: {exc!r}")
            save_lyrics(song.get("song_id") if isinstance(song, dict) else None, result)
            return result
    try:
        result = _lookup_record_sync(song)
    except LyricsRequestError as exc:
        print(f"[lyrics] LRCLIB unavailable: {exc}")
        return unavailable_result(error=True)
    except Exception as exc:
        print(f"[lyrics] lookup error: {exc!r}")
        return unavailable_result(error=True)
    if result is None:
        if isinstance(song, dict):
            print(
                "[lyrics] no synced lyrics found for "
                f"{song.get('song_name')!r} / {song.get('song_artist')!r}"
            )
        return unavailable_result()
    if result.status in ("ready", "instrumental"):
        if result.status == "ready":
            try:
                ensure_translations(result, song)
            except Exception as exc:
                print(f"[lyrics] translation error: {exc!r}")
        save_lyrics(song.get("song_id") if isinstance(song, dict) else None, result)
    return result


_inflight = {}


def _start_lookup_task(song_id, song):
    task = _inflight.get(song_id)
    if task is not None and task.done():
        _inflight.pop(song_id, None)
        task = None
    if task is None:
        task = asyncio.create_task(asyncio.to_thread(lookup_lyrics, song))
        _inflight[song_id] = task

        def _clear(done_task, sid=song_id):
            if _inflight.get(sid) is done_task:
                _inflight.pop(sid, None)

        task.add_done_callback(_clear)
    return task


async def fetch_lyrics_async(song):
    """Return cached lyrics, or fetch once with in-flight deduplication."""
    song_id = song.get("song_id") if isinstance(song, dict) else None
    cached = load_lyrics_for_song(song)
    if cached is not None:
        return cached
    if not song_id:
        return await asyncio.to_thread(lookup_lyrics, song)
    task = _start_lookup_task(song_id, song)
    try:
        return await asyncio.shield(task)
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[lyrics] fetch error: {exc!r}")
        return unavailable_result(error=True)


async def refresh_lyrics_async(song):
    """Force a fresh LRCLIB lookup, ignoring and replacing any local file."""
    song_id = song.get("song_id") if isinstance(song, dict) else None
    if not song_id:
        return await asyncio.to_thread(lookup_lyrics, song)
    # Do not delete the old file until we know the refresh result: a rate
    # limit or network failure should leave the existing cache intact.
    task = _start_lookup_task(song_id, song)
    try:
        result = await asyncio.shield(task)
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[lyrics] refresh error: {exc!r}")
        return unavailable_result(error=True)
    if result is None:
        result = unavailable_result()
    if result.status in ("ready", "instrumental"):
        save_lyrics(song_id, result)
    elif not result.error:
        delete_lyrics(song_id)
    return result
