import { useEffect, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import type { State } from '../types';
import { formatTime, loopLabel } from '../format';
import { CoverArt } from './CoverArt';
import {
  BottomIcon,
  Forward15Icon,
  HeadphonesIcon,
  LyricsIcon,
  MusicIcon,
  NextIcon,
  PauseIcon,
  PlayIcon,
  PrevIcon,
  RepeatIcon,
  RepeatOneIcon,
  Rewind15Icon,
  TopIcon,
  YoutubeIcon,
} from './Icons';

export interface PlayerActions {
  toggle: () => void;
  previous: () => void;
  next: () => void;
  seekRelative: (delta: number) => void;
  seekTo: (position: number) => void;
  top: () => void;
  bottom: () => void;
  cycleLoop: () => void;
  toggleLyrics: () => void;
}

interface Props {
  state: State;
  elapsed: number;
  actions: PlayerActions;
  onGoSearch: () => void;
}

export function Player({ state, elapsed, actions, onGoSearch }: Props) {
  const song = state.current.song;
  const duration = state.current.duration ?? song?.song_duration ?? 0;
  const inCall = state.voice !== null;
  const canControl = inCall && song !== null;

  const [scrubbing, setScrubbing] = useState<number | null>(null);
  const scrubRef = useRef<number | null>(null);
  scrubRef.current = scrubbing;

  useEffect(() => {
    if (!song) {
      setScrubbing(null);
    }
  }, [song?.song_id]);

  const displayElapsed = scrubbing !== null ? scrubbing : elapsed;

  const commitScrub = () => {
    const value = scrubRef.current;
    if (value !== null) {
      actions.seekTo(value);
      setScrubbing(null);
    }
  };

  return (
    <section className="card now-card" aria-label="Now playing">
      {!inCall && (
        <div className="not-in-call" role="status">
          <div className="not-in-call-icon">
            <HeadphonesIcon size={28} />
          </div>
          <div className="not-in-call-text">
            <strong>Not in a call</strong>
            <span>
              The bot isn't connected to a voice channel, so playback is
              unavailable. Join a voice channel from Discord with{' '}
              <code>/join</code>, then come back.
            </span>
          </div>
        </div>
      )}

      {inCall && state.voice && (
        <div className="voice-chip-row">
          <span className="voice-chip">
            <span className="voice-dot" aria-hidden="true" />
            {state.voice.name}
            {state.voice.guild_name ? ` · ${state.voice.guild_name}` : ''}
          </span>
          <span className={`play-state play-state-${state.status}`}>
            {state.status === 'playing'
              ? 'Playing'
              : state.status === 'paused'
                ? 'Paused'
                : 'Idle'}
          </span>
        </div>
      )}

      {song ? (
        <div className="now-body">
          <div className="now-art">
            <CoverArt
              src={song.song_cover}
              alt={`${song.song_name} cover art`}
              className="hero-cover"
            />
          </div>

          <div className="now-details">
            <div className="now-meta">
              <span className="eyebrow">
                {state.status === 'playing'
                  ? 'Now playing'
                  : state.status === 'paused'
                    ? 'Paused'
                    : 'Up next'}
              </span>
              <h1 className="track-title">{song.song_name}</h1>
              <p className="track-artist">{song.song_artist}</p>
              {(song.song_album || song.requester_name) && (
                <p className="track-sub">
                  {song.song_album && <span>{song.song_album}</span>}
                  {song.song_album && song.requester_name && (
                    <span aria-hidden="true"> · </span>
                  )}
                  {song.requester_name && (
                    <span>Added by {song.requester_name}</span>
                  )}
                </p>
              )}
              {song.song_id && (
                <a
                  className="youtube-link"
                  href={`https://www.youtube.com/watch?v=${encodeURIComponent(song.song_id)}`}
                  target="_blank"
                  rel="noopener noreferrer"
                  title="Open this song on YouTube"
                >
                  <YoutubeIcon size={15} />
                  <span>Open on YouTube</span>
                </a>
              )}
            </div>

            <div className="progress-block">
              <input
                className="progress-slider"
                type="range"
                min={0}
                max={Math.max(duration, 0.1)}
                step={0.25}
                value={Math.min(displayElapsed, Math.max(duration, 0.1))}
                disabled={!canControl || !duration}
                aria-label="Seek position"
                style={
                  {
                    '--fill': `${
                      duration
                        ? Math.min(100, (displayElapsed / duration) * 100)
                        : 0
                    }%`,
                  } as CSSProperties
                }
                onPointerDown={() => setScrubbing(elapsed)}
                onTouchStart={() => setScrubbing(elapsed)}
                onChange={(event) => {
                  setScrubbing(Number(event.target.value));
                }}
                onPointerUp={commitScrub}
                onTouchEnd={commitScrub}
                onKeyUp={commitScrub}
                onBlur={commitScrub}
              />
              <div className="progress-times">
                <span>{formatTime(displayElapsed)}</span>
                <span>{duration ? `-${formatTime(Math.max(duration - displayElapsed, 0))}` : 'Live'}</span>
              </div>
            </div>

            <div className="transport" role="group" aria-label="Playback controls">
              <button
                type="button"
                className="icon-btn"
                onClick={actions.previous}
                disabled={!inCall}
                aria-label="Previous song"
                title="Previous"
              >
                <PrevIcon size={26} />
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={() => actions.seekRelative(-15)}
                disabled={!canControl}
                aria-label="Back 15 seconds"
                title="Back 15s"
              >
                <Rewind15Icon size={26} />
              </button>
              <button
                type="button"
                className="play-btn"
                onClick={actions.toggle}
                disabled={!inCall || (!song && state.queue.total === 0)}
                aria-label={state.status === 'playing' ? 'Pause' : 'Play'}
                title={state.status === 'playing' ? 'Pause' : 'Play'}
              >
                {state.status === 'playing' ? (
                  <PauseIcon size={30} />
                ) : (
                  <PlayIcon size={30} />
                )}
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={() => actions.seekRelative(15)}
                disabled={!canControl}
                aria-label="Forward 15 seconds"
                title="Forward 15s"
              >
                <Forward15Icon size={26} />
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={actions.next}
                disabled={!inCall}
                aria-label="Next song"
                title="Next"
              >
                <NextIcon size={26} />
              </button>
            </div>

            <div className="secondary-controls" role="group" aria-label="More controls">
              <button
                type="button"
                className="text-icon-btn"
                onClick={actions.top}
                disabled={!inCall || state.queue.total === 0}
                title="Jump to the start of the queue"
              >
                <TopIcon size={18} />
                <span>Top</span>
              </button>
              <button
                type="button"
                className="text-icon-btn"
                onClick={actions.bottom}
                disabled={!inCall || state.queue.total === 0}
                title="Jump to the end of the queue"
              >
                <BottomIcon size={18} />
                <span>Bottom</span>
              </button>
              <button
                type="button"
                className={`text-icon-btn ${state.loop_mode !== 0 ? 'is-active' : ''}`}
                onClick={actions.cycleLoop}
                aria-label={loopLabel(state.loop_mode)}
                title={loopLabel(state.loop_mode)}
              >
                {state.loop_mode === 2 ? (
                  <RepeatOneIcon size={18} />
                ) : (
                  <RepeatIcon size={18} />
                )}
                <span>
                  {state.loop_mode === 0
                    ? 'Loop'
                    : state.loop_mode === 1
                      ? 'Playlist'
                      : 'Song'}
                </span>
              </button>
              <button
                type="button"
                className={`text-icon-btn ${state.lyrics.enabled ? 'is-active' : ''}`}
                onClick={actions.toggleLyrics}
                aria-pressed={state.lyrics.enabled}
                title={state.lyrics.enabled ? 'Hide lyrics in the app' : 'Show lyrics in the app'}
              >
                <LyricsIcon size={18} />
                <span>Lyrics</span>
              </button>
            </div>
          </div>
        </div>
      ) : (
        <div className="empty-player">
          <div className="empty-player-art">
            <MusicIcon size={44} />
          </div>
          <h2>Nothing playing</h2>
          <p>
            {state.queue.total > 0
              ? 'Press play or pick a song from the queue to start listening.'
              : 'Search for a song, artist or playlist to fill the queue.'}
          </p>
          <button type="button" className="primary-btn" onClick={onGoSearch}>
            Find music
          </button>
        </div>
      )}
    </section>
  );
}
