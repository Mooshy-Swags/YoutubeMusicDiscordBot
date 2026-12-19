import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import {
  ApiClient,
  ApiError,
  api,
  clearConfig,
  loadConfig,
  loadLyricsPref,
  saveLyricsPref,
  type ClientConfig,
} from './api';
import type { Notice, State } from './types';
import { initials } from './format';
import { useLiveClock } from './hooks/useLiveClock';
import { Player, type PlayerActions } from './components/Player';
import { Lyrics } from './components/Lyrics';
import { QueueView } from './components/Queue';
import { SearchView } from './components/Search';
import { PromptDialog } from './components/PromptDialog';
import { MiniPlayer } from './components/MiniPlayer';
import { Toasts } from './components/Toasts';
import { Login } from './components/Login';
import {
  HeadphonesIcon,
  LogoMark,
  QueueIcon,
  SearchIcon,
} from './components/Icons';

type Tab = 'player' | 'queue' | 'search';
type WsStatus = 'connecting' | 'online' | 'reconnecting' | 'offline';

const TABS: { id: Tab; label: string; icon: ReactNode }[] = [
  { id: 'player', label: 'Player', icon: <HeadphonesIcon size={20} /> },
  { id: 'queue', label: 'Queue', icon: <QueueIcon size={20} /> },
  { id: 'search', label: 'Search', icon: <SearchIcon size={20} /> },
];

const STATUS_LABEL: Record<WsStatus, string> = {
  connecting: 'Connecting',
  online: 'Live',
  reconnecting: 'Reconnecting',
  offline: 'Offline',
};

function App() {
  const [config, setConfig] = useState<ClientConfig | null>(() => loadConfig());

  const handleLogout = useCallback(() => {
    clearConfig();
    setConfig(null);
  }, []);

  if (!config) {
    return <Login onConnect={setConfig} />;
  }

  return <Dashboard client={new ApiClient(config)} config={config} onLogout={handleLogout} />;
}

interface DashboardProps {
  client: ApiClient;
  config: ClientConfig;
  onLogout: () => void;
}

function Dashboard({ client, config, onLogout }: DashboardProps) {
  const [state, setState] = useState<State | null>(null);
  const [wsStatus, setWsStatus] = useState<WsStatus>('connecting');
  const [tab, setTab] = useState<Tab>('player');
  const [notices, setNotices] = useState<Notice[]>([]);
  const [showSettings, setShowSettings] = useState(false);
  const receivedAtRef = useRef(performance.now());
  const toastIdRef = useRef(0);
  const stateRef = useRef<State | null>(null);
  const lastLyricsSyncKeyRef = useRef<string | null>(null);

  const dismissToast = useCallback((id: number) => {
    setNotices((current) => current.filter((notice) => notice.id !== id));
  }, []);

  const addToast = useCallback(
    (message: string, level: Notice['level'] = 'info') => {
      toastIdRef.current += 1;
      const id = toastIdRef.current;
      setNotices((current) => [...current.slice(-3), { id, message, level }]);
      window.setTimeout(() => {
        setNotices((current) => current.filter((notice) => notice.id !== id));
      }, 4500);
    },
    [],
  );

  useEffect(() => {
    let disposed = false;
    let socket: WebSocket | null = null;
    let retryTimer = 0;
    let attempts = 0;
    let authCheckInFlight = false;

    const scheduleReconnect = () => {
      if (disposed) return;
      attempts += 1;
      setWsStatus('reconnecting');
      const delay = Math.min(6000, 600 * 2 ** Math.min(attempts - 1, 4));
      retryTimer = window.setTimeout(connect, delay);
    };

    const connect = () => {
      if (disposed) return;
      setWsStatus(attempts === 0 ? 'connecting' : 'reconnecting');
      try {
        socket = new WebSocket(client.wsUrl(loadLyricsPref()));
      } catch {
        setWsStatus('offline');
        return;
      }
      socket.onopen = () => {
        attempts = 0;
        setWsStatus('online');
      };
      socket.onmessage = (event) => {
        try {
          const message = JSON.parse(event.data) as {
            type: string;
            state?: Partial<State>;
            partial?: boolean;
            message?: string;
            level?: string;
          };
          if (message.type === 'state' && message.state) {
            const incoming = message.state;
            const partial = Boolean(message.partial);
            if (!partial || incoming.current) {
              receivedAtRef.current = performance.now();
            }
            setState((previous) =>
              !previous || !partial
                ? (incoming as State)
                : { ...previous, ...incoming },
            );
          } else if (message.type === 'notice' && message.message) {
            addToast(
              message.message,
              message.level === 'error'
                ? 'error'
                : message.level === 'success'
                  ? 'success'
                  : 'info',
            );
          }
        } catch {
          // Ignore malformed frames.
        }
      };
      socket.onclose = () => {
        if (disposed) return;
        setWsStatus('offline');
        if (authCheckInFlight) return;
        authCheckInFlight = true;
        // If the session/token expired, log out instead of retrying forever.
        api
          .me(client)
          .then(() => {
            authCheckInFlight = false;
            scheduleReconnect();
          })
          .catch((err) => {
            authCheckInFlight = false;
            if (disposed) return;
            if (err instanceof ApiError && err.status === 401) {
              onLogout();
              return;
            }
            scheduleReconnect();
          });
      };
      socket.onerror = () => {
        socket?.close();
      };
    };

    connect();
    const pingTimer = window.setInterval(() => {
      if (socket?.readyState === WebSocket.OPEN) {
        socket.send('ping');
      }
    }, 25000);

    return () => {
      disposed = true;
      window.clearTimeout(retryTimer);
      window.clearInterval(pingTimer);
      socket?.close();
    };
  }, [client, addToast, onLogout]);

  const handleError = useCallback(
    (err: unknown) => {
      if (err instanceof ApiError) {
        if (err.status === 401) {
          onLogout();
          return;
        }
        addToast(err.message, 'error');
      } else {
        addToast('Something went wrong.', 'error');
      }
    },
    [addToast, onLogout],
  );

  const run = useCallback(
    async (fn: (apiClient: ApiClient) => Promise<unknown>): Promise<boolean> => {
      try {
        await fn(client);
        return true;
      } catch (err) {
        handleError(err);
        return false;
      }
    },
    [client, handleError],
  );

  const handlePlay = useCallback(
    async (query: string): Promise<boolean> => {
      try {
        const result = (await api.play(client, query)) as {
          status?: string;
          playlist_name?: string;
          count?: number;
        };
        if (result?.status === 'playlist') {
          addToast(
            `Queued playlist “${result.playlist_name ?? 'Playlist'}” (${result.count ?? 0} songs)`,
            'success',
          );
        } else if (result?.status === 'queued') {
          addToast('Added to queue', 'success');
        }
        return true;
      } catch (err) {
        handleError(err);
        return false;
      }
    },
    [client, addToast, handleError],
  );

  const handleQueueMove = useCallback(
    (number: number, toNumber: number) =>
      run((apiClient) => api.queueMove(apiClient, number, toNumber)),
    [run],
  );

  const playing = state?.status === 'playing';
  const now = useLiveClock(Boolean(playing), tab === 'player' ? 50 : 200);
  const setLyricsVisibility = useCallback(
    async (enabled: boolean) => {
      const ok = await run((apiClient) => api.setLyrics(apiClient, enabled));
      if (ok) saveLyricsPref(enabled);
    },
    [run],
  );

  const elapsed = useMemo(() => {
    if (!state?.current.song) return 0;
    if (state.status !== 'playing') return state.current.elapsed;
    const extra = Math.max(0, (now - receivedAtRef.current) / 1000);
    const base = state.current.elapsed + extra;
    const duration = state.current.duration ?? state.current.song.song_duration;
    return duration && duration > 0 ? Math.min(base, duration) : base;
  }, [state, now]);

  stateRef.current = state;

  useEffect(() => {
    if (state?.lyrics) saveLyricsPref(Boolean(state.lyrics.enabled));
  }, [state?.lyrics?.enabled]);

  useEffect(() => {
    const desktop = window.desktopMedia;
    if (!desktop) return;
    return () => {
      desktop.sendState({
        status: 'idle',
        inCall: false,
        elapsed: 0,
        duration: null,
        song_id: null,
        title: null,
        artist: null,
        album: null,
        cover: null,
        loop_mode: 0,
      });
    };
  }, []);

  useEffect(() => {
    const desktop = window.desktopMedia;
    if (!desktop || !state) return;
    const current = state.current;
    const song = current.song;
    desktop.sendState({
      status: state.status,
      inCall: state.voice !== null,
      elapsed: current.elapsed,
      duration: current.duration ?? song?.song_duration ?? null,
      song_id: song?.song_id ?? null,
      title: song?.song_name ?? null,
      artist: song?.song_artist ?? null,
      album: song?.song_album ?? null,
      cover: song?.song_cover ?? null,
      loop_mode: state.loop_mode,
    });
  }, [state]);

  useEffect(() => {
    const desktop = window.desktopMedia;
    if (!desktop || !desktop.syncLyrics || !state) return;
    const song = state.current.song;
    const lyrics = state.lyrics;
    if (!song || !lyrics || lyrics.status !== 'ready' || lyrics.lines.length === 0) {
      return;
    }
    const artist = song.song_artist || 'Unknown artist';
    const title = song.song_name || 'Unknown title';
    const offset = lyrics.offset ?? 0;
    const linesKey = `${song.song_id}|${title}|${artist}|${offset}|${lyrics.lines
      .map((line) => `${line.time}:${line.text}`)
      .join('\n')}`;
    if (linesKey === lastLyricsSyncKeyRef.current) return;
    lastLyricsSyncKeyRef.current = linesKey;
    desktop.syncLyrics({
      title,
      artist,
      offset,
      lines: lyrics.lines.map((line) => ({ time: line.time, text: line.text })),
    });
  }, [state]);

  useEffect(() => {
    const desktop = window.desktopMedia;
    if (!desktop) return;
    return desktop.onCommand((command) => {
      const current = stateRef.current;
      const value = command.value;
      void (async () => {
        switch (command.action) {
          case 'playpause':
            await run((apiClient) => api.toggle(apiClient));
            break;
          case 'play':
            if (current?.status === 'paused') {
              await run((apiClient) => api.resume(apiClient));
            } else if (current && current.status !== 'playing') {
              await run((apiClient) => api.toggle(apiClient));
            }
            break;
          case 'pause':
          case 'stop':
            if (current?.status === 'playing') {
              await run((apiClient) => api.pause(apiClient));
            }
            break;
          case 'next':
            await run((apiClient) => api.skip(apiClient));
            break;
          case 'previous':
            await run((apiClient) => api.previous(apiClient));
            break;
          case 'seek':
            if (typeof value === 'number') {
              await run((apiClient) =>
                api.seek(apiClient, { delta: value }),
              );
            }
            break;
          case 'setPosition':
            if (typeof value === 'number') {
              await run((apiClient) =>
                api.seek(apiClient, { position: Math.max(0, value) }),
              );
            }
            break;
          case 'setLoop':
            if (typeof value === 'number') {
              await run((apiClient) => api.setLoop(apiClient, value));
            }
            break;
          default:
            break;
        }
      })();
    });
  }, [run]);

  if (!state) {
    return (
      <div className="boot-screen">
        <LogoMark size={56} />
        <div className="spinner" aria-hidden="true" />
        <p>
          {wsStatus === 'connecting'
            ? 'Connecting to the bot…'
            : 'Waiting for the bot…'}
        </p>
        <button type="button" className="ghost-btn" onClick={onLogout}>
          Log out
        </button>
      </div>
    );
  }

  const playerActions: PlayerActions = {
    toggle: () => void run((apiClient) => api.toggle(apiClient)),
    previous: () => void run((apiClient) => api.previous(apiClient)),
    next: () => void run((apiClient) => api.skip(apiClient)),
    seekRelative: (delta) =>
      void run((apiClient) => api.seek(apiClient, { delta })),
    seekTo: (position) =>
      void run((apiClient) => api.seek(apiClient, { position })),
    top: () => void run((apiClient) => api.top(apiClient)),
    bottom: () => void run((apiClient) => api.bottom(apiClient)),
    cycleLoop: () =>
      void run((apiClient) =>
        api.setLoop(apiClient, ((state.loop_mode + 1) % 3) as 0 | 1 | 2),
      ),
    toggleLyrics: () => void setLyricsVisibility(!state.lyrics.enabled),
  };

  const activePrompt = state.prompts[0];

  return (
    <>
      <div className="app-shell">
        <header className="topbar">
          <div className="brand">
            <LogoMark size={30} />
            <span className="brand-name">Discord Music Remote</span>
          </div>

          <nav className="topnav" aria-label="Primary navigation">
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                className={`nav-btn ${tab === item.id ? 'is-active' : ''}`}
                onClick={() => setTab(item.id)}
                aria-current={tab === item.id ? 'page' : undefined}
              >
                {item.icon}
                <span>{item.label}</span>
                {item.id === 'queue' && state.queue.total > 0 && (
                  <span className="nav-badge">{state.queue.total}</span>
                )}
              </button>
            ))}
          </nav>

          <div className="topbar-right">
            <span
              className={`conn-pill conn-${wsStatus}`}
              title={STATUS_LABEL[wsStatus]}
            >
              <span className="conn-dot" aria-hidden="true" />
              <span className="conn-label">{STATUS_LABEL[wsStatus]}</span>
            </span>
            <button
              type="button"
              className="avatar-btn"
              onClick={() => setShowSettings(true)}
              aria-label="Account and settings"
              title={state.user?.display_name ?? 'Settings'}
            >
              {initials(state.user?.display_name)}
            </button>
          </div>
        </header>

        <main className={`content content-${tab}`}>
          {tab === 'player' && (
            <div className="player-layout">
              <Player
                state={state}
                elapsed={elapsed}
                actions={playerActions}
                onGoSearch={() => setTab('search')}
              />
              <Lyrics
                state={state}
                elapsed={elapsed}
                onSeek={(position) =>
                  void run((apiClient) =>
                    api.seek(apiClient, { position }),
                  )
                }
                onEnable={() => void setLyricsVisibility(true)}
              />
            </div>
          )}

          {tab === 'queue' && (
            <QueueView
              state={state}
              onPlay={(number) =>
                void run((apiClient) => api.queuePlay(apiClient, number))
              }
              onRemove={(number) =>
                void run((apiClient) =>
                  api.queueRemove(apiClient, number),
                )
              }
              onMove={handleQueueMove}
              onClear={() => void run((apiClient) => api.queueClear(apiClient))}
              onGoSearch={() => setTab('search')}
            />
          )}

          {tab === 'search' && (
            <SearchView state={state} onPlay={handlePlay} />
          )}
        </main>

        {tab !== 'player' && (
          <MiniPlayer
            state={state}
            elapsed={elapsed}
            onToggle={() => void run((apiClient) => api.toggle(apiClient))}
            onNext={() => void run((apiClient) => api.skip(apiClient))}
            onOpen={() => setTab('player')}
          />
        )}

        <nav className="bottom-nav" aria-label="Primary navigation">
          {TABS.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`bottom-nav-btn ${tab === item.id ? 'is-active' : ''}`}
              onClick={() => setTab(item.id)}
              aria-current={tab === item.id ? 'page' : undefined}
            >
              <span className="bottom-nav-icon">
                {item.icon}
                {item.id === 'queue' && state.queue.total > 0 && (
                  <span className="nav-badge">{state.queue.total}</span>
                )}
              </span>
              <span>{item.label}</span>
            </button>
          ))}
        </nav>
      </div>

      {activePrompt && (
        <PromptDialog
          prompt={activePrompt}
          promptCount={state.prompts.length}
          onAnswer={(index) =>
            void run((apiClient) =>
              api.answerPrompt(apiClient, activePrompt.id, index),
            )
          }
          onCancel={() =>
            void run((apiClient) =>
              api.cancelPrompt(apiClient, activePrompt.id),
            )
          }
        />
      )}

      {showSettings && (
        <div className="modal-overlay" role="presentation">
          <div
            className="modal settings-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="settings-title"
          >
            <div className="prompt-header">
              <h2 id="settings-title">Settings</h2>
              <button
                type="button"
                className="icon-btn"
                onClick={() => setShowSettings(false)}
                aria-label="Close settings"
              >
                ✕
              </button>
            </div>
            <dl className="settings-list">
              <div>
                <dt>Signed in as</dt>
                <dd>
                  {state.user?.display_name ??
                    (state.user?.id != null
                      ? `User ${state.user.id}`
                      : 'Signed in')}
                </dd>
              </div>
              <div>
                <dt>Server</dt>
                <dd className="mono">{config.serverUrl}</dd>
              </div>
              <div>
                <dt>Voice</dt>
                <dd>
                  {state.voice
                    ? `${state.voice.name}${
                        state.voice.guild_name
                          ? ` · ${state.voice.guild_name}`
                          : ''
                      }`
                    : 'Not in a call'}
                </dd>
              </div>
              <div>
                <dt>Connection</dt>
                <dd>{STATUS_LABEL[wsStatus]}</dd>
              </div>
            </dl>
            <div className="settings-actions">
              <button
                type="button"
                className="ghost-btn"
                onClick={() => setShowSettings(false)}
              >
                Close
              </button>
              <button
                type="button"
                className="danger-btn"
                onClick={() => {
                  setShowSettings(false);
                  onLogout();
                }}
              >
                Log out
              </button>
            </div>
          </div>
        </div>
      )}

      <Toasts notices={notices} onDismiss={dismissToast} />
    </>
  );
}

export default App;
