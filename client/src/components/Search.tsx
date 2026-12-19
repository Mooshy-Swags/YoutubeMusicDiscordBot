import { useState } from 'react';
import type { FormEvent } from 'react';
import type { State } from '../types';
import { HeadphonesIcon, SearchIcon } from './Icons';

interface Props {
  state: State;
  onPlay: (query: string) => Promise<boolean>;
}

export function SearchView({ state, onPlay }: Props) {
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const inCall = state.voice !== null;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = query.trim();
    if (!trimmed || busy || !inCall) return;
    setBusy(true);
    const ok = await onPlay(trimmed);
    setBusy(false);
    if (ok) setQuery('');
  };

  return (
    <div className="search-layout">
      {!inCall && (
        <div className="not-in-call" role="status">
          <div className="not-in-call-icon">
            <HeadphonesIcon size={28} />
          </div>
          <div className="not-in-call-text">
            <strong>Not in a call</strong>
            <span>
              You can't queue songs while the bot isn't connected to a voice
              channel. Join one from Discord with <code>/join</code> first.
            </span>
          </div>
        </div>
      )}

      <section className="card search-card" aria-label="Search and queue">
        <div className="card-header">
          <h2>
            <SearchIcon size={18} />
            Add to queue
          </h2>
        </div>

        <form className="search-form" onSubmit={submit}>
          <div className="search-input-wrap">
            <SearchIcon size={20} />
            <input
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Song, artist, video URL or playlist link…"
              aria-label="Search query"
              autoComplete="off"
              enterKeyHint="search"
              disabled={!inCall}
            />
          </div>
          <button
            type="submit"
            className="primary-btn search-submit"
            disabled={!inCall || busy || !query.trim()}
          >
            {busy ? 'Searching…' : 'Play'}
          </button>
        </form>

        <p className="search-help">
          Search YouTube, paste a song or playlist URL, or give a
          comma-separated list of video IDs. If there are several search
          results, you'll get a prompt to pick one.
        </p>
      </section>

      {inCall && state.voice && (
        <section className="card info-card">
          <h3>Connected</h3>
          <p>
            Playback controls target <strong>{state.voice.name}</strong>
            {state.voice.guild_name ? ` in ${state.voice.guild_name}` : ''}.
          </p>
        </section>
      )}
    </div>
  );
}
