import { useEffect, useMemo, useRef, useState } from 'react';
import type { LyricsState, State } from '../types';
import { LyricsIcon, TranslateIcon } from './Icons';

interface Props {
  state: State;
  elapsed: number;
  onSeek: (position: number) => void;
  onEnable: () => void;
}

function findActiveIndex(lyrics: LyricsState, elapsed: number): number {
  const offset = lyrics.offset ?? 0;
  const position = elapsed + offset;
  const lines = lyrics.lines;
  let lo = 0;
  let hi = lines.length - 1;
  let result = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].time <= position + 1e-6) {
      result = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return result;
}

export function Lyrics({ state, elapsed, onSeek, onEnable }: Props) {
  const lyrics = state.lyrics;
  const activeIndex = useMemo(
    () => (lyrics.status === 'ready' ? findActiveIndex(lyrics, elapsed) : -1),
    [lyrics, elapsed],
  );
  const containerRef = useRef<HTMLDivElement>(null);
  const lineRefs = useRef(new Map<number, HTMLButtonElement>());
  const lastActiveRef = useRef(-2);
  const scrollBehaviorRef = useRef<ScrollBehavior>('auto');
  const resumeTimerRef = useRef<number | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);
  const [showTranslation, setShowTranslation] = useState(() => {
    try {
      return localStorage.getItem('ytm.remote.lyricsDisplay') === 'translation';
    } catch {
      return false;
    }
  });
  const canSeek = state.voice !== null && state.status !== 'idle';
  const hasTranslations =
    lyrics.status === 'ready' &&
    lyrics.lines.some((line) => Boolean(line.translation));
  const translationMode = showTranslation && hasTranslations;

  const toggleTranslation = () => {
    setShowTranslation((current) => {
      const next = !current;
      try {
        localStorage.setItem(
          'ytm.remote.lyricsDisplay',
          next ? 'translation' : 'reading',
        );
      } catch {
        // Storage may be unavailable; keep the toggle for this session.
      }
      return next;
    });
  };

  const clearResumeTimer = () => {
    if (resumeTimerRef.current !== null) {
      window.clearTimeout(resumeTimerRef.current);
      resumeTimerRef.current = null;
    }
  };

  const scrollToLine = (index: number, behavior: ScrollBehavior) => {
    const container = containerRef.current;
    const el = lineRefs.current.get(index);
    if (!container || !el) return;
    const containerRect = container.getBoundingClientRect();
    const lineRect = el.getBoundingClientRect();
    const target =
      container.scrollTop +
      (lineRect.top + lineRect.height / 2) -
      (containerRect.top + containerRect.height / 2);
    container.scrollTo({ top: Math.max(0, target), behavior });
  };

  const pauseAutoScroll = () => {
    setAutoScroll(false);
    clearResumeTimer();
    resumeTimerRef.current = window.setTimeout(() => {
      resumeTimerRef.current = null;
      lastActiveRef.current = -2;
      scrollBehaviorRef.current = 'smooth';
      setAutoScroll(true);
    }, 3500);
  };

  const linesKey = `${state.current.song?.song_id ?? ''}:${lyrics.status}:${lyrics.lines.length}`;
  useEffect(() => {
    clearResumeTimer();
    lastActiveRef.current = -2;
    scrollBehaviorRef.current = 'auto';
    setAutoScroll(true);
    return clearResumeTimer;
  }, [linesKey]);

  useEffect(() => {
    if (!autoScroll) return;
    if (activeIndex === lastActiveRef.current) return;
    lastActiveRef.current = activeIndex;
    if (activeIndex >= 0) {
      const behavior = scrollBehaviorRef.current;
      scrollBehaviorRef.current = 'smooth';
      scrollToLine(activeIndex, behavior);
    }
  }, [activeIndex, autoScroll, lyrics.lines, linesKey]);

  useEffect(() => clearResumeTimer, []);

  const jumpToCurrent = () => {
    clearResumeTimer();
    lastActiveRef.current = -2;
    scrollBehaviorRef.current = 'smooth';
    setAutoScroll(true);
    if (activeIndex >= 0) scrollToLine(activeIndex, 'smooth');
  };

  const hasSong = state.current.song !== null;

  return (
    <section className="card lyrics-card" aria-label="Lyrics">
      <div className="card-header">
        <h2>
          <LyricsIcon size={18} />
          Lyrics
        </h2>
        <div className="lyrics-header-actions">
          {lyrics.status === 'ready' && (
            <span className="card-sub">
              {lyrics.lines.length} line{lyrics.lines.length === 1 ? '' : 's'}
            </span>
          )}
          {hasSong && lyrics.status === 'ready' && (
            <button
              type="button"
              className={`lyrics-translate-btn ${translationMode ? 'is-active' : ''}`}
              onClick={toggleTranslation}
              disabled={!hasTranslations}
              aria-pressed={translationMode}
              title={
                hasTranslations
                  ? translationMode
                    ? 'Show readings instead of translations'
                    : 'Show translations instead of readings'
                  : 'No translation available for this song'
              }
            >
              <TranslateIcon size={14} />
              <span>Translation</span>
            </button>
          )}
        </div>
      </div>

      <div className="lyrics-body">
        {!hasSong && (
          <div className="lyrics-status">
            <p>Lyrics will appear here while a song is playing.</p>
          </div>
        )}

        {hasSong && lyrics.status === 'off' && (
          <div className="lyrics-status">
            <p>Lyrics are turned off for this session.</p>
            <button type="button" className="primary-btn" onClick={onEnable}>
              Turn on lyrics
            </button>
          </div>
        )}

        {hasSong && lyrics.status === 'loading' && (
          <div className="lyrics-status">
            <div className="lyrics-skeleton" aria-hidden="true">
              <span />
              <span />
              <span />
              <span />
              <span />
            </div>
            <p>Loading lyrics…</p>
          </div>
        )}

        {hasSong && lyrics.status === 'instrumental' && (
          <div className="lyrics-status lyrics-status-big">
            <p>Instrumental</p>
          </div>
        )}

        {hasSong && lyrics.status === 'unavailable' && (
          <div className="lyrics-status">
            <p>No synced lyrics available for this track.</p>
          </div>
        )}

        {hasSong && lyrics.status === 'error' && (
          <div className="lyrics-status">
            <p>Couldn't fetch lyrics right now.</p>
          </div>
        )}

        {hasSong && lyrics.status === 'ready' && (
          <>
            <div
              ref={containerRef}
              className="lyrics-scroll"
              onWheel={pauseAutoScroll}
              onTouchMove={pauseAutoScroll}
            >
              {lyrics.lines.map((line, index) => {
                const active = index === activeIndex;
                const offset = lyrics.offset ?? 0;
                const secondary = translationMode
                  ? line.translation || line.romaji
                  : line.romaji;
                return (
                  <button
                    key={`${index}-${line.time}`}
                    type="button"
                    ref={(node) => {
                      if (node) lineRefs.current.set(index, node);
                      else lineRefs.current.delete(index);
                    }}
                    className={`lyric-line ${active ? 'is-active' : ''} ${
                      index < activeIndex ? 'is-past' : ''
                    }`}
                    disabled={!canSeek}
                    onClick={() => onSeek(Math.max(0, line.time - offset))}
                    title={canSeek ? 'Jump to this line' : undefined}
                  >
                    {secondary && (
                      <span className="lyric-romaji">{secondary}</span>
                    )}
                    <span className="lyric-text">
                      {line.words && line.words.length > 0
                        ? line.words.map((word, wordIndex) => {
                            const offset = lyrics.offset ?? 0;
                            const position = elapsed + offset;
                            let wordClass = 'is-upcoming';
                            if (active) {
                              if (position >= word.end) wordClass = 'is-sung';
                              else if (position >= word.start) wordClass = 'is-current';
                            } else if (index < activeIndex) {
                              wordClass = 'is-sung';
                            }
                            return (
                              <span
                                key={wordIndex}
                                className={`lyric-word ${wordClass}`}
                              >
                                {word.text}
                              </span>
                            );
                          })
                        : line.text}
                    </span>
                  </button>
                );
              })}
            </div>
            {!autoScroll && (
              <button
                type="button"
                className="jump-current-btn"
                onClick={jumpToCurrent}
              >
                Jump to current line
              </button>
            )}
          </>
        )}
      </div>
    </section>
  );
}
