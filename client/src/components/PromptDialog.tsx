import { useEffect, useState } from 'react';
import type { Prompt } from '../types';
import { formatTime } from '../format';
import { CoverArt } from './CoverArt';

interface Props {
  prompt: Prompt;
  promptCount: number;
  onAnswer: (index: number) => void;
  onCancel: () => void;
}

export function PromptDialog({ prompt, promptCount, onAnswer, onCancel }: Props) {
  const [now, setNow] = useState(() => Date.now() / 1000);

  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now() / 1000), 200);
    return () => window.clearInterval(id);
  }, []);

  const remaining = Math.max(0, prompt.expires_at - now);
  const total = Math.max(0.1, prompt.expires_at - prompt.created_at);
  const percent = Math.min(100, (remaining / total) * 100);
  const geo = prompt.kind === 'geo';
  const replacement = prompt.kind === 'replacement';
  const failed = geo || replacement;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onCancel();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onCancel]);

  return (
    <div className="modal-overlay prompt-overlay" role="presentation">
      <div
        className="modal prompt-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="prompt-title"
      >
        <div className="prompt-header">
          <div>
            <span className="eyebrow">
              {replacement
                ? 'Video failed'
                : geo
                  ? 'Geo-blocked video'
                  : 'Search results'}
              {promptCount > 1 ? ` · 1 of ${promptCount}` : ''}
            </span>
            <h2 id="prompt-title">
              {replacement
                ? 'Pick a replacement'
                : geo
                  ? 'Pick a different upload'
                  : 'Choose a result'}
            </h2>
            <p className="prompt-query">“{prompt.query}”</p>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onCancel}
            aria-label="Cancel prompt"
            title="Cancel"
          >
            ✕
          </button>
        </div>

        <div className="prompt-timer" aria-hidden="true">
          <span style={{ width: `${percent}%` }} />
        </div>
        <p className="prompt-timer-text" role="status">
          {prompt.auto_pick
            ? `Auto-selecting the first result in ${Math.ceil(remaining)}s`
            : `Expires in ${Math.ceil(remaining)}s`}
        </p>

        <ol className="prompt-options">
          {prompt.options.map((option, index) => (
            <li key={`${option.song_id ?? index}-${index}`}>
              <button
                type="button"
                className="prompt-option"
                onClick={() => onAnswer(index)}
              >
                <span className="prompt-option-index">{index + 1}</span>
                <CoverArt
                  src={option.song_cover}
                  alt=""
                  size="sm"
                  className="prompt-cover"
                />
                <span className="prompt-option-text">
                  <span className="prompt-option-title">{option.song_name}</span>
                  <span className="prompt-option-artist">
                    {option.song_artist}
                  </span>
                </span>
                <span className="prompt-option-duration">
                  {formatTime(option.song_duration)}
                </span>
              </button>
            </li>
          ))}
        </ol>

        <div className="prompt-footer">
          <button type="button" className="ghost-btn" onClick={onCancel}>
            {failed ? 'Skip song' : 'Cancel'}
          </button>
        </div>
      </div>
    </div>
  );
}
