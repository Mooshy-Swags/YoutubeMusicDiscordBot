import { useEffect, useMemo, useState } from 'react';
import type { DownloadBatch, QueueItem, State } from '../types';
import { formatTime } from '../format';
import { CoverArt } from './CoverArt';
import {
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  DragHandleIcon,
  PlayIcon,
  QueueIcon,
  TrashIcon,
} from './Icons';

interface Props {
  state: State;
  onPlay: (number: number) => void;
  onRemove: (number?: number) => void;
  onMove: (number: number, toNumber: number) => Promise<boolean>;
  onClear: () => void;
  onGoSearch: () => void;
}

function DownloadCard({ batch }: { batch: DownloadBatch }) {
  const percent = batch.total > 0 ? Math.round((batch.done / batch.total) * 100) : 0;
  return (
    <div className="download-card">
      <CoverArt src={batch.cover} alt="" size="sm" className="download-cover" />
      <div className="download-info">
        <div className="download-head">
          <strong>{batch.title}</strong>
          <span>
            {batch.done}/{batch.total}
          </span>
        </div>
        <div
          className="download-bar"
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={batch.total}
          aria-valuenow={batch.done}
        >
          <span style={{ width: `${percent}%` }} />
        </div>
        <div className="download-sub">
          {batch.latest?.song?.song_name
            ? `Downloading ${batch.latest.song.song_name}`
            : 'Preparing download…'}
          {batch.failed > 0 ? ` · ${batch.failed} failed` : ''}
        </div>
      </div>
    </div>
  );
}

export function QueueView({
  state,
  onPlay,
  onRemove,
  onMove,
  onClear,
  onGoSearch,
}: Props) {
  const total = state.queue.total;
  const pageSize = Math.max(1, state.queue.page_size);
  const totalPages = Math.max(1, Math.ceil(total / pageSize));
  const [page, setPage] = useState(0);
  const [confirmClear, setConfirmClear] = useState(false);
  const [dragNumber, setDragNumber] = useState<number | null>(null);
  const [dragOverNumber, setDragOverNumber] = useState<number | null>(null);
  const [busyMove, setBusyMove] = useState(false);

  useEffect(() => {
    if (page > totalPages - 1) setPage(totalPages - 1);
  }, [page, totalPages]);

  useEffect(() => {
    if (!confirmClear) return;
    const id = window.setTimeout(() => setConfirmClear(false), 3500);
    return () => window.clearTimeout(id);
  }, [confirmClear]);

  const pageItems = useMemo(() => {
    const start = page * pageSize;
    return state.queue.items.slice(start, start + pageSize);
  }, [state.queue.items, page, pageSize]);

  const firstNumber = state.queue.songs_played + 1;
  const lastNumber = total + state.queue.songs_played;
  const hasCurrent = state.queue.current_index < total;
  const inCall = state.voice !== null;

  const moveBy = async (item: QueueItem, direction: -1 | 1) => {
    if (busyMove) return;
    const targetNumber = item.number + direction;
    if (targetNumber < firstNumber || targetNumber > lastNumber) return;
    const offsetInPage = item.index - page * pageSize;
    setBusyMove(true);
    const ok = await onMove(item.number, targetNumber);
    setBusyMove(false);
    if (!ok) return;
    if (direction === -1 && offsetInPage === 0 && page > 0) {
      setPage(page - 1);
    } else if (
      direction === 1 &&
      offsetInPage === pageItems.length - 1 &&
      page < totalPages - 1
    ) {
      setPage(page + 1);
    }
  };

  const handleDrop = async (target: QueueItem) => {
    const sourceNumber = dragNumber;
    setDragNumber(null);
    setDragOverNumber(null);
    if (sourceNumber === null || sourceNumber === target.number || busyMove) {
      return;
    }
    setBusyMove(true);
    await onMove(sourceNumber, target.number);
    setBusyMove(false);
  };

  const pending = state.downloads.pending;
  const batches = state.downloads.batches;

  const pageWindow: number[] = [];
  const windowSize = 5;
  let windowStart = Math.max(0, page - 2);
  if (windowStart + windowSize > totalPages) {
    windowStart = Math.max(0, totalPages - windowSize);
  }
  for (let i = windowStart; i < Math.min(totalPages, windowStart + windowSize); i += 1) {
    pageWindow.push(i);
  }

  return (
    <div className="queue-layout">
      <section className="card queue-card" aria-label="Queue">
        <div className="card-header queue-header">
          <h2>
            <QueueIcon size={18} />
            Queue
            <span className="count-pill">{total}</span>
          </h2>
          <div className="queue-header-actions">
            {hasCurrent && (
              <button
                type="button"
                className="ghost-btn"
                onClick={() => onRemove()}
                disabled={!inCall && state.status === 'idle'}
                title="Remove the currently playing song"
              >
                Remove current
              </button>
            )}
            {total > 0 && (
              <button
                type="button"
                className={`ghost-btn ${confirmClear ? 'is-danger' : ''}`}
                onClick={() => {
                  if (confirmClear) {
                    setConfirmClear(false);
                    onClear();
                  } else {
                    setConfirmClear(true);
                  }
                }}
              >
                {confirmClear ? 'Confirm clear?' : 'Clear'}
              </button>
            )}
          </div>
        </div>

        {(pending > 0 || batches.length > 0) && (
          <div className="downloads-list">
            {batches.map((batch) => (
              <DownloadCard key={batch.id} batch={batch} />
            ))}
            {pending > 0 && batches.length === 0 && (
              <div className="download-single">
                <div className="spinner" aria-hidden="true" />
                <span>
                  {pending} song{pending === 1 ? '' : 's'} downloading…
                </span>
              </div>
            )}
          </div>
        )}

        {total === 0 ? (
          <div className="empty-queue">
            <div className="empty-queue-icon">
              <QueueIcon size={32} />
            </div>
            <h3>Your queue is empty</h3>
            <p>Find a song or paste a playlist link to start building the queue.</p>
            <button type="button" className="primary-btn" onClick={onGoSearch}>
              Find music
            </button>
          </div>
        ) : (
          <>
            <p className="queue-hint">
              Drag to reorder on desktop, or use the arrows on any device.
            </p>
            <ol className="queue-list" aria-label="Queued songs">
              {pageItems.map((item) => {
                const isDragTarget =
                  dragOverNumber === item.number && dragNumber !== item.number;
                const isDragging = dragNumber === item.number;
                const classes = [
                  'queue-item',
                  item.current ? 'is-current' : '',
                  isDragTarget ? 'is-drop-target' : '',
                  isDragging ? 'is-dragging' : '',
                ]
                  .filter(Boolean)
                  .join(' ');
                return (
                  <li
                    key={`${item.song_id}-${item.number}`}
                    className={classes}
                    draggable
                    onDragStart={(event) => {
                      event.dataTransfer.effectAllowed = 'move';
                      event.dataTransfer.setData('text/plain', String(item.number));
                      setDragNumber(item.number);
                    }}
                    onDragEnd={() => {
                      setDragNumber(null);
                      setDragOverNumber(null);
                    }}
                    onDragOver={(event) => {
                      if (dragNumber === null) return;
                      event.preventDefault();
                      event.dataTransfer.dropEffect = 'move';
                      if (dragOverNumber !== item.number) {
                        setDragOverNumber(item.number);
                      }
                    }}
                    onDragLeave={() => {
                      if (dragOverNumber === item.number) {
                        setDragOverNumber(null);
                      }
                    }}
                    onDrop={(event) => {
                      event.preventDefault();
                      void handleDrop(item);
                    }}
                  >
                    <span className="drag-handle" aria-hidden="true">
                      <DragHandleIcon size={18} />
                    </span>

                    <button
                      type="button"
                      className="queue-play-btn"
                      onClick={() => onPlay(item.number)}
                      disabled={!inCall}
                      title={
                        inCall
                          ? `Play ${item.song_name}`
                          : 'The bot is not in a call'
                      }
                      aria-label={`Play ${item.song_name}`}
                    >
                      <CoverArt
                        src={item.song_cover}
                        alt=""
                        size="sm"
                        className="queue-cover"
                      />
                      <span className="queue-hover-play" aria-hidden="true">
                        <PlayIcon size={18} />
                      </span>
                      {item.current && (
                        <span
                          className={`playing-bars ${
                            state.status === 'playing' ? '' : 'is-paused'
                          }`}
                          aria-label="Currently playing"
                        >
                          <i />
                          <i />
                          <i />
                        </span>
                      )}
                    </button>

                    <div className="queue-main">
                      <span className="queue-number">{item.number}</span>
                      <div className="queue-text">
                        <span className="queue-title">{item.song_name}</span>
                        <span className="queue-artist">
                          {item.song_artist}
                          {item.requester_name && (
                            <>
                              <span aria-hidden="true"> · </span>
                              <span className="queue-requester">
                                {item.requester_name}
                              </span>
                            </>
                          )}
                        </span>
                      </div>
                    </div>

                    <span className="queue-duration">
                      {formatTime(item.song_duration)}
                    </span>

                    <div className="queue-actions">
                      <button
                        type="button"
                        className="mini-icon-btn"
                        onClick={() => void moveBy(item, -1)}
                        disabled={busyMove || item.number <= firstNumber}
                        aria-label={`Move ${item.song_name} up`}
                        title="Move up"
                      >
                        <ChevronUpIcon size={18} />
                      </button>
                      <button
                        type="button"
                        className="mini-icon-btn"
                        onClick={() => void moveBy(item, 1)}
                        disabled={busyMove || item.number >= lastNumber}
                        aria-label={`Move ${item.song_name} down`}
                        title="Move down"
                      >
                        <ChevronDownIcon size={18} />
                      </button>
                      <button
                        type="button"
                        className="mini-icon-btn danger"
                        onClick={() => onRemove(item.number)}
                        aria-label={`Remove ${item.song_name}`}
                        title="Remove"
                      >
                        <TrashIcon size={17} />
                      </button>
                    </div>
                  </li>
                );
              })}
            </ol>

            {totalPages > 1 && (
              <nav className="pagination" aria-label="Queue pages">
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => setPage(Math.max(0, page - 1))}
                  disabled={page === 0}
                  aria-label="Previous page"
                >
                  <ChevronLeftIcon size={20} />
                </button>
                <div className="page-buttons">
                  {pageWindow.map((pageIndex) => (
                    <button
                      key={pageIndex}
                      type="button"
                      className={`page-btn ${pageIndex === page ? 'is-active' : ''}`}
                      onClick={() => setPage(pageIndex)}
                      aria-current={pageIndex === page ? 'page' : undefined}
                    >
                      {pageIndex + 1}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => setPage(Math.min(totalPages - 1, page + 1))}
                  disabled={page === totalPages - 1}
                  aria-label="Next page"
                >
                  <ChevronRightIcon size={20} />
                </button>
              </nav>
            )}
          </>
        )}
      </section>
    </div>
  );
}
