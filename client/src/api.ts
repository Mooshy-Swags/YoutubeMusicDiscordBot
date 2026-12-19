import type { State } from './types';

export interface ClientConfig {
  serverUrl: string;
  token: string;
  sessionId: string;
}

const STORAGE_KEY = 'ytm.remote.config';
const LYRICS_PREF_KEY = 'ytm.remote.lyricsEnabled';

export function newSessionId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `s-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`;
}

export function defaultServerUrl(): string {
  if (typeof window === 'undefined') return '';
  return window.location.origin;
}

export function loadConfig(): ClientConfig | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const data = JSON.parse(raw) as Partial<ClientConfig>;
    if (typeof data.serverUrl !== 'string' || typeof data.token !== 'string') {
      return null;
    }
    if (!data.serverUrl || !data.token) return null;
    let sessionId = data.sessionId;
    if (typeof sessionId !== 'string' || !sessionId) {
      sessionId = newSessionId();
      saveConfig({ serverUrl: data.serverUrl, token: data.token, sessionId });
    }
    return { serverUrl: data.serverUrl, token: data.token, sessionId };
  } catch {
    return null;
  }
}

export function loadLyricsPref(): boolean {
  try {
    const stored = localStorage.getItem(LYRICS_PREF_KEY);
    if (stored !== null) return stored === '1';
    // Desktop app: default on so lyrics are fetched and synced to the
    // system's local LRC lyrics service (e.g. Caelestia).
    return typeof window !== 'undefined' && Boolean(window.desktopMedia);
  } catch {
    return false;
  }
}

export function saveLyricsPref(enabled: boolean) {
  try {
    localStorage.setItem(LYRICS_PREF_KEY, enabled ? '1' : '0');
  } catch {
    // Storage may be unavailable; the session still works.
  }
}

export function saveConfig(config: ClientConfig) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(config));
  } catch {
    // Storage may be unavailable (private mode); the session still works.
  }
}

export function clearConfig() {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // ignore
  }
}

export class ApiError extends Error {
  status: number;
  constructor(message: string, status: number) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

function normalizeBase(url: string): string {
  return url.replace(/\/+$/, '');
}

export class ApiClient {
  readonly baseUrl: string;
  readonly token: string;
  readonly sessionId: string;

  constructor(config: ClientConfig) {
    this.baseUrl = normalizeBase(config.serverUrl);
    this.token = config.token;
    this.sessionId = config.sessionId || newSessionId();
  }

  async request<T>(
    path: string,
    options: { method?: string; body?: unknown; timeoutMs?: number } = {},
  ): Promise<T> {
    const headers: Record<string, string> = {
      Authorization: `Bearer ${this.token}`,
      'X-Client-Session': this.sessionId,
    };
    if (options.body !== undefined) {
      headers['Content-Type'] = 'application/json';
    }
    const controller =
      options.timeoutMs !== undefined ? new AbortController() : null;
    const timer = controller
      ? window.setTimeout(() => controller.abort(), options.timeoutMs)
      : 0;
    let response: Response;
    try {
      response = await fetch(`${this.baseUrl}${path}`, {
        method: options.method ?? 'GET',
        headers,
        body:
          options.body !== undefined ? JSON.stringify(options.body) : undefined,
        cache: 'no-store',
        signal: controller ? controller.signal : undefined,
      });
    } catch {
      throw new ApiError('Could not reach the server.', 0);
    } finally {
      if (timer) window.clearTimeout(timer);
    }
    let data: unknown = null;
    try {
      data = await response.json();
    } catch {
      data = null;
    }
    if (!response.ok) {
      const message =
        typeof data === 'object' && data !== null && 'error' in data
          ? String((data as { error: unknown }).error)
          : `Request failed (${response.status}).`;
      throw new ApiError(message, response.status);
    }
    return data as T;
  }

  wsUrl(lyricsEnabled = false): string {
    const base = this.baseUrl || window.location.origin;
    const url = new URL(base);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    url.pathname = '/api/ws';
    url.search =
      `?token=${encodeURIComponent(this.token)}` +
      `&client=${encodeURIComponent(this.sessionId)}` +
      `&lyrics=${lyricsEnabled ? '1' : '0'}`;
    return url.toString();
  }
}

export async function loginWithPassword(
  serverUrl: string,
  password: string,
): Promise<{ token: string; user_id: number | null }> {
  const base = normalizeBase(serverUrl || window.location.origin);
  let response: Response;
  try {
    response = await fetch(`${base}/api/login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ password }),
      cache: 'no-store',
    });
  } catch {
    throw new ApiError('Could not reach the server.', 0);
  }
  let data: unknown = null;
  try {
    data = await response.json();
  } catch {
    data = null;
  }
  if (!response.ok) {
    const message =
      typeof data === 'object' && data !== null && 'error' in data
        ? String((data as { error: unknown }).error)
        : `Login failed (${response.status}).`;
    throw new ApiError(message, response.status);
  }
  const result = data as { token?: unknown; user_id?: unknown };
  if (typeof result?.token !== 'string' || !result.token) {
    throw new ApiError('Login failed.', 500);
  }
  return {
    token: result.token,
    user_id: typeof result.user_id === 'number' ? result.user_id : null,
  };
}

export const api = {
  me: (client: ApiClient) =>
    client.request<{ user_id: number; display_name: string | null }>('/api/me', {
      timeoutMs: 4000,
    }),
  state: (client: ApiClient) => client.request<State>('/api/state'),
  play: (client: ApiClient, query: string) =>
    client.request<{ status: string }>('/api/play', {
      method: 'POST',
      body: { query },
    }),
  pause: (client: ApiClient) =>
    client.request('/api/pause', { method: 'POST' }),
  resume: (client: ApiClient) =>
    client.request('/api/resume', { method: 'POST' }),
  toggle: (client: ApiClient) =>
    client.request('/api/toggle', { method: 'POST' }),
  skip: (client: ApiClient) => client.request('/api/skip', { method: 'POST' }),
  previous: (client: ApiClient) =>
    client.request('/api/previous', { method: 'POST' }),
  top: (client: ApiClient) => client.request('/api/top', { method: 'POST' }),
  bottom: (client: ApiClient) =>
    client.request('/api/bottom', { method: 'POST' }),
  seek: (client: ApiClient, body: { position?: number; delta?: number }) =>
    client.request('/api/seek', { method: 'POST', body }),
  setLoop: (client: ApiClient, mode?: number) =>
    client.request<{ loop_mode: number }>('/api/loop', {
      method: 'POST',
      body: mode === undefined ? {} : { mode },
    }),
  setLyrics: (client: ApiClient, enabled?: boolean) =>
    client.request<{ lyrics_enabled: boolean }>('/api/lyrics', {
      method: 'POST',
      body: enabled === undefined ? {} : { enabled },
    }),
  queuePlay: (client: ApiClient, number: number) =>
    client.request('/api/queue/play', { method: 'POST', body: { number } }),
  queueRemove: (client: ApiClient, number?: number, last?: number) =>
    client.request('/api/queue/remove', {
      method: 'POST',
      body: { number, last },
    }),
  queueMove: (client: ApiClient, number: number, toNumber: number) =>
    client.request('/api/queue/move', {
      method: 'POST',
      body: { number, to_number: toNumber },
    }),
  queueClear: (client: ApiClient) =>
    client.request('/api/queue/clear', { method: 'POST' }),
  answerPrompt: (client: ApiClient, promptId: string, index: number) =>
    client.request(`/api/prompts/${encodeURIComponent(promptId)}`, {
      method: 'POST',
      body: { index },
    }),
  cancelPrompt: (client: ApiClient, promptId: string) =>
    client.request(`/api/prompts/${encodeURIComponent(promptId)}`, {
      method: 'DELETE',
    }),
};
