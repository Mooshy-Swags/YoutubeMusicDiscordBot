import { useState } from 'react';
import type { FormEvent } from 'react';
import {
  ApiClient,
  ApiError,
  defaultServerUrl,
  loginWithPassword,
  newSessionId,
  saveConfig,
  type ClientConfig,
} from '../api';
import { LogoMark } from './Icons';

interface Props {
  notice?: string | null;
  onConnect: (config: ClientConfig) => void;
}

function normalizeServer(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return defaultServerUrl();
  if (!/^https?:\/\//i.test(trimmed)) {
    return `http://${trimmed}`;
  }
  return trimmed.replace(/\/+$/, '');
}

export function Login({ notice, onConnect }: Props) {
  const desktop = typeof window !== 'undefined' ? window.desktopMedia : undefined;
  const isDesktop = Boolean(desktop);
  const [serverInput, setServerInput] = useState(() =>
    desktop ? desktop.defaultServerUrl || '' : defaultServerUrl(),
  );
  const [token, setToken] = useState('');
  const [showServer, setShowServer] = useState(isDesktop);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const trimmedToken = token.trim();
    if (!trimmedToken) {
      setError('Enter your access token.');
      return;
    }
    setBusy(true);
    setError(null);
    const rawServer = serverInput.trim();
    if (isDesktop && !rawServer) {
      setError('Enter the server address, e.g. http://192.168.1.126:8765.');
      setBusy(false);
      return;
    }
    const serverUrl = normalizeServer(rawServer);
    const sessionId = newSessionId();

    // Try the master password first; it returns a signed session token.
    let loginStatus: number | null = null;
    try {
      const session = await loginWithPassword(serverUrl, trimmedToken);
      const config: ClientConfig = { serverUrl, token: session.token, sessionId };
      saveConfig(config);
      onConnect(config);
      return;
    } catch (err) {
      loginStatus = err instanceof ApiError ? err.status : -1;
    }

    if (loginStatus === 0) {
      setError('Could not reach the server. Check the address and that the bot is running.');
      setBusy(false);
      return;
    }
    if (loginStatus === 429) {
      setError('Too many attempts. Try again later.');
      setBusy(false);
      return;
    }

    // Otherwise treat the input as a personal access token from API_TOKENS.
    try {
      const client = new ApiClient({ serverUrl, token: trimmedToken, sessionId });
      await client.request('/api/me');
      const config: ClientConfig = { serverUrl, token: trimmedToken, sessionId };
      saveConfig(config);
      onConnect(config);
    } catch (err) {
      if (err instanceof ApiError) {
        if (err.status === 401) {
          setError(
            loginStatus === 404
              ? 'That access token was not accepted.'
              : 'Incorrect password or access token.',
          );
        } else if (err.status === 0) {
          setError('Could not reach the server. Check the address and that the bot is running.');
        } else {
          setError(err.message);
        }
      } else {
        setError('Something went wrong.');
      }
      setBusy(false);
    }
  };

  return (
    <div className="login-page">
      <form className="card login-card" onSubmit={submit}>
        <div className="login-brand">
          <LogoMark size={48} />
          <div>
            <h1>Discord Music Remote</h1>
            <p>Control the bot's queue from any device on your tailnet.</p>
          </div>
        </div>

        {notice && <div className="login-notice">{notice}</div>}

        <label className="field">
          <span>Password or access token</span>
          <input
            type="password"
            value={token}
            onChange={(event) => setToken(event.target.value)}
            placeholder="Master password or personal token"
            autoComplete="current-password"
            autoFocus
          />
        </label>

        <button
          type="button"
          className="link-btn"
          onClick={() => setShowServer((value) => !value)}
        >
          {showServer ? 'Hide server address' : 'Server address'}
        </button>
        {showServer && (
          <label className="field">
            <span>Server address</span>
            <input
              type="text"
              value={serverInput}
              onChange={(event) => setServerInput(event.target.value)}
              placeholder={isDesktop ? 'http://192.168.1.126:8765' : 'http://100.x.y.z:8765'}
              autoComplete="off"
              spellCheck={false}
            />
          </label>
        )}

        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}

        <button type="submit" className="primary-btn login-submit" disabled={busy}>
          {busy ? 'Connecting…' : 'Connect'}
        </button>

        <p className="login-help">
          Use the shared master password from <code>API_MASTER_PASSWORD</code>,
          or a personal token from <code>API_TOKENS</code> in
          <code> .env</code> (<code>discord_user_id:token</code>).
        </p>
      </form>
    </div>
  );
}
