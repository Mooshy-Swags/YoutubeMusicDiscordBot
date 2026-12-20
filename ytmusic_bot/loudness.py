"""Download-time loudness normalisation.

Measures the average level of a track over its active (non-silent) portions
and, when it is too far from the configured target, applies a single linear
volume change to the whole file with FFmpeg.  This runs once when a song is
downloaded instead of at playback time.
"""

import array
import math
import os
import subprocess
import sys

from .config import env_bool, env_float, env_int, env_str

LOUDNESS_NORMALIZATION = env_bool("LOUDNESS_NORMALIZATION", True)
LOUDNESS_TARGET_DB = env_float("LOUDNESS_TARGET_DB", -12.0)
LOUDNESS_TOLERANCE_DB = env_float("LOUDNESS_TOLERANCE_DB", 2.0, 0.0, 60.0)
LOUDNESS_MAX_GAIN_DB = env_float("LOUDNESS_MAX_GAIN_DB", 18.0, 0.0, 60.0)
LOUDNESS_ACTIVE_THRESHOLD_DB = env_float(
    "LOUDNESS_ACTIVE_THRESHOLD_DB", -50.0, -120.0, 0.0
)
LOUDNESS_PEAK_CEILING_DB = env_float(
    "LOUDNESS_PEAK_CEILING_DB", -1.0, -60.0, 0.0
)
LOUDNESS_SAMPLE_RATE = env_int("LOUDNESS_SAMPLE_RATE", 22050, 8000, 48000)
LOUDNESS_FFMPEG_TIMEOUT = env_int("LOUDNESS_FFMPEG_TIMEOUT", 300, 10)

_FRAME_SAMPLES = 1024
_FRAME_BYTES = _FRAME_SAMPLES * 2
_FULL_SCALE = 32768.0


def measure_active_rms(path):
    """Measure active-portion RMS and peak level of an audio file.

    Returns ``(rms_db, peak_db, active_seconds)`` or ``None`` when ffmpeg
    fails or no active frames are found.  Frames below
    ``LOUDNESS_ACTIVE_THRESHOLD_DB`` (silence / near-silence) are excluded
    from the average.
    """
    try:
        proc = subprocess.Popen(
            [
                "ffmpeg",
                "-v", "error",
                "-nostdin",
                "-i", path,
                "-f", "s16le",
                "-ac", "1",
                "-ar", str(LOUDNESS_SAMPLE_RATE),
                "pipe:1",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
    except OSError as exc:
        print(f"[loudness] could not start ffmpeg: {exc!r}")
        return None

    threshold = _FULL_SCALE * (10.0 ** (LOUDNESS_ACTIVE_THRESHOLD_DB / 20.0))
    active_energy = 0.0
    active_samples = 0
    peak = 0
    buffer = bytearray()
    try:
        while True:
            chunk = proc.stdout.read(65536)
            if not chunk:
                break
            buffer.extend(chunk)
            usable = len(buffer) - (len(buffer) % _FRAME_BYTES)
            if usable <= 0:
                continue
            samples = array.array("h")
            samples.frombytes(bytes(buffer[:usable]))
            del buffer[:usable]
            if sys.byteorder != "little":
                samples.byteswap()
            for start in range(0, len(samples), _FRAME_SAMPLES):
                frame = samples[start:start + _FRAME_SAMPLES]
                if not frame:
                    continue
                low = min(frame)
                high = max(frame)
                frame_peak = max(-low, high)
                if frame_peak > peak:
                    peak = frame_peak
                total_sq = sum(value * value for value in frame)
                if total_sq <= 0:
                    continue
                rms = math.sqrt(total_sq / len(frame))
                if rms >= threshold:
                    active_energy += total_sq
                    active_samples += len(frame)
        returncode = proc.wait(timeout=LOUDNESS_FFMPEG_TIMEOUT)
    except Exception as exc:
        print(f"[loudness] measurement failed for {path}: {exc!r}")
        try:
            proc.kill()
            proc.wait()
        except Exception:
            pass
        return None

    if returncode != 0 or active_samples <= 0 or peak <= 0:
        return None
    rms_db = 10.0 * math.log10(
        (active_energy / active_samples) / (_FULL_SCALE * _FULL_SCALE)
    )
    peak_db = 20.0 * math.log10(peak / _FULL_SCALE)
    active_seconds = active_samples / float(LOUDNESS_SAMPLE_RATE)
    return rms_db, peak_db, active_seconds


def compute_gain(rms_db, peak_db):
    """Return the linear gain in dB to apply, or None when no change is needed.

    The acceptable band is ``LOUDNESS_TARGET_DB ± LOUDNESS_TOLERANCE_DB``
    (default -14 to -10 dBFS). Tracks inside it are left untouched; anything
    louder or quieter is moved toward the target.
    """
    if abs(rms_db - LOUDNESS_TARGET_DB) <= LOUDNESS_TOLERANCE_DB:
        return None
    gain = LOUDNESS_TARGET_DB - rms_db
    # Boosting must not push the track's peaks over the ceiling.
    headroom = LOUDNESS_PEAK_CEILING_DB - peak_db
    max_positive = max(0.0, min(LOUDNESS_MAX_GAIN_DB, headroom))
    gain = max(-LOUDNESS_MAX_GAIN_DB, min(gain, max_positive))
    if abs(gain) < 0.1:
        return None
    return gain


def apply_gain(path, gain_db, audio_quality=None, validator=None):
    """Re-encode ``path`` in place with a whole-track volume change."""
    quality = env_str("AUDIO_QUALITY", "2") if audio_quality is None else str(audio_quality)
    tmp = f"{path}.loudness.tmp.mp3"
    command = [
        "ffmpeg",
        "-v", "error",
        "-nostdin",
        "-y",
        "-i", path,
        "-filter:a", f"volume={gain_db:.2f}dB",
        "-c:a", "libmp3lame",
        "-q:a", quality,
        "-map_metadata", "-1",
        tmp,
    ]
    try:
        subprocess.run(
            command,
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            timeout=LOUDNESS_FFMPEG_TIMEOUT,
        )
        if validator is not None and not validator(tmp):
            raise RuntimeError("normalized audio failed integrity validation")
        os.replace(tmp, path)
        return True
    except Exception as exc:
        print(f"[loudness] gain adjustment failed for {path}: {exc!r}")
        try:
            os.remove(tmp)
        except OSError:
            pass
        return False


def normalize_file(path, audio_quality=None, validator=None):
    """Normalize ``path`` in place if its active average is out of range.

    Returns True when the file was modified, False when it was left alone or
    the adjustment failed (the original file is kept in that case).
    """
    if not LOUDNESS_NORMALIZATION:
        return False
    measurement = measure_active_rms(path)
    if measurement is None:
        return False
    rms_db, peak_db, active_seconds = measurement
    gain = compute_gain(rms_db, peak_db)
    if gain is None:
        return False
    ok = apply_gain(path, gain, audio_quality=audio_quality, validator=validator)
    if ok:
        print(
            f"[loudness] {os.path.basename(path)}: active avg {rms_db:.1f} dBFS, "
            f"peak {peak_db:.1f} dBFS -> gain {gain:+.1f} dB "
            f"(target {LOUDNESS_TARGET_DB:.1f} dBFS, "
            f"{active_seconds:.0f}s active)",
            flush=True,
        )
    return ok
