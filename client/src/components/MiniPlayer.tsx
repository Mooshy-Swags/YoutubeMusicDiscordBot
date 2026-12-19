import type { State } from '../types';
import { CoverArt } from './CoverArt';
import { NextIcon, PauseIcon, PlayIcon } from './Icons';

interface Props {
  state: State;
  elapsed: number;
  onToggle: () => void;
  onNext: () => void;
  onOpen: () => void;
}

export function MiniPlayer({ state, elapsed, onToggle, onNext, onOpen }: Props) {
  const song = state.current.song;
  if (!song) return null;
  const duration = state.current.duration ?? song.song_duration ?? 0;
  const percent = duration > 0 ? Math.min(100, (elapsed / duration) * 100) : 0;
  const inCall = state.voice !== null;

  return (
    <div className="mini-player" role="region" aria-label="Now playing mini player">
      <div className="mini-progress" aria-hidden="true">
        <span style={{ width: `${percent}%` }} />
      </div>
      <button type="button" className="mini-main" onClick={onOpen}>
        <CoverArt src={song.song_cover} alt="" size="sm" className="mini-cover" />
        <span className="mini-text">
          <span className="mini-title">{song.song_name}</span>
          <span className="mini-artist">{song.song_artist}</span>
        </span>
      </button>
      <div className="mini-controls">
        <button
          type="button"
          className="icon-btn"
          onClick={onToggle}
          disabled={!inCall}
          aria-label={state.status === 'playing' ? 'Pause' : 'Play'}
        >
          {state.status === 'playing' ? (
            <PauseIcon size={22} />
          ) : (
            <PlayIcon size={22} />
          )}
        </button>
        <button
          type="button"
          className="icon-btn"
          onClick={onNext}
          disabled={!inCall}
          aria-label="Next song"
        >
          <NextIcon size={22} />
        </button>
      </div>
    </div>
  );
}
