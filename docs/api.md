# Local API

The bot can expose a small HTTP + WebSocket API for the bundled web client
(`client/`) and the desktop app (`native/`). It runs inside the bot process on
the same asyncio loop, so it shares the queue, player and download state with
the Discord commands.

## Configuration

| Variable | Default | Description |
|---|---|---|
| `API_HOST` | `auto` | Interface to bind. `auto` binds the host's Tailscale IPv4 (if detected) and `127.0.0.1` only; set an explicit IP (e.g. a LAN IP) or `0.0.0.0` to listen elsewhere. |
| `API_PORT` | `8765` | TCP port. |
| `API_MASTER_PASSWORD` | — | Shared master password; the app exchanges it for a signed session token. |
| `API_MASTER_USER_ID` | — | Optional Discord user ID used as the requester for master-password sessions. Without it those songs have no requester. |
| `API_SESSION_DAYS` | `30` | Lifetime of a master-password session token. Changing the password invalidates all existing sessions. |
| `API_TOKENS` | — | Comma-separated `discord_user_id:token` pairs (alternative or addition to the master password). |
| `API_CLIENT_DIR` | `client/dist` | Built client files to serve. |

If neither `API_MASTER_PASSWORD` nor `API_TOKENS` is set, the API does not
start. The API sends permissive CORS headers (`Access-Control-Allow-Origin: *`)
for clients hosted on other origins; authentication is still required on every
route except `/api/health` and `/api/login`.

Each token maps to a Discord user ID, which is used as the requester for
songs queued from the app (so requester pings and attribution still work).

## Authentication

Every `/api/*` route except `/api/health` and `/api/login` requires a token:

- REST: `Authorization: Bearer <token>`
- WebSocket: `/api/ws?token=<token>`

Clients may also send an `X-Client-Session` header (or `client=<id>` on the
WebSocket) to identify their own device/browser session. That session id scopes
the per-session lyrics toggle; without it, requests use a default session for
the authenticated user.

There are two ways to get a token:

- **Master password**: `POST /api/login` with `{ "password": "..." }` returns
  `{ "token": "...", "user_id": ... }`. The token is HMAC-signed with a key
  derived from the password, expires after `API_SESSION_DAYS`, and is valid
  until the password changes. Failed logins are throttled per client IP.
- **Personal token**: use an entry from `API_TOKENS` directly as the Bearer
  token / WebSocket query parameter.

The authenticated principal has a `kind` (`master` or `token`). Master sessions
use `API_MASTER_USER_ID` as their Discord requester identity if set.

## Pages

The server serves `client/dist` at `/` with a SPA fallback. If the directory is
missing, `/` returns a short plain-text message with the build command.

## REST endpoints

| Method | Path | Body | Description |
|---|---|---|---|
| GET | `/api/health` | — | Unauthenticated liveness check |
| POST | `/api/login` | `{password}` | Exchange the master password for a session token |
| GET | `/api/me` | — | Current user ID / display name |
| GET | `/api/state` | — | Full state snapshot |
| POST | `/api/play` | `{query}` | Search, queue a song/URL/playlist, or return a search prompt |
| POST | `/api/pause` | — | Pause playback |
| POST | `/api/resume` | — | Resume playback |
| POST | `/api/toggle` | — | Pause/resume, or start the queue if idle |
| POST | `/api/skip` | — | Next song |
| POST | `/api/previous` | — | Previous song |
| POST | `/api/top` | — | Jump to first queue song |
| POST | `/api/bottom` | — | Jump to last queue song |
| POST | `/api/seek` | `{delta}` or `{position}` | Relative or absolute seek in seconds |
| POST | `/api/loop` | `{}` or `{mode: 0\|1\|2}` | Cycle or set loop mode (off / playlist / single) |
| POST | `/api/lyrics` | `{}` or `{enabled: bool}` | Toggle the lyrics feed for the caller's client session (`X-Client-Session`) |
| POST | `/api/queue/play` | `{number}` | Play the queue song with that displayed number |
| POST | `/api/queue/remove` | `{number?, last?}` | Remove one song, a range, or the current song |
| POST | `/api/queue/move` | `{number, to_number}` | Reorder a queued song (app-only action) |
| POST | `/api/queue/clear` | — | Clear the queue and cancel pending downloads |
| GET | `/api/queue/export` | — | Export the current queue as `{ids, count}` where `ids` is a comma-separated YouTube ID chain |
| POST | `/api/queue/import` | `{ids, mode?, title?}` | Queue a YouTube ID chain: `ids` accepts the same comma-separated IDs (or a list/links), `mode` is `append` (default) or `replace`, `title` labels the download batch; replace stops current playback and clears the queue first, then downloads run as usual |
| POST | `/api/downloads/interject` | — | Stop pending downloads/batches safely: waiting downloads are cancelled and currently active downloads finish first; returns `{stopped, finishing, stopped_batches}` |
| POST | `/api/prompts/{id}` | `{index}` | Answer a search / failure-replacement prompt |
| DELETE | `/api/prompts/{id}` | — | Cancel/skip a prompt (for replacement prompts, skips the failed song) |

Errors are JSON `{ "error": "message" }` with an appropriate status code
(`401` unauthorized, `409` not in a voice channel, `400` validation, etc.).

## WebSocket state stream

`GET /api/ws?token=…&client=<session>&lyrics=0|1` sends
`{"type": "state", "state": {...}, "partial": false}` on connect and whenever
the snapshot changes while playback is active, plus
`{"type": "notice", "message": "...", "level": "info|error"}` for async
notifications. After the initial full state, updates are sent as partial
diffs (`"partial": true`) containing only the changed top-level keys (for
example `current` while playing, or `lyrics`/`queue` only when they change);
clients merge them into the previous state. Each connection gets its own
`lyrics`/`lyrics_enabled` state based on its client session; the optional
`lyrics` query parameter restores the client's saved preference when it
connects (and after a server restart). Expiring master-password sessions are
closed with WebSocket close code `4001` (`Session expired`) when their token
expires, after which REST calls return `401`. Clients may send `"ping"`
(answered with `{"type":"pong"}`) or `"refresh"` (forces a state push).

Key state fields:

- `status`: `playing` | `paused` | `idle`; `voice`: connected channel or `null`
- `current`: current song (with `song_cover`), `elapsed`, `duration`, `progress`
- `queue`: `items` (with `number`, `index`, `current`, requester, cover),
  `page_size`, `total`
- `loop_mode`, `lyrics_enabled`
- `lyrics`: app-only lyrics feed: `enabled`, `status`
  (`off|loading|ready|instrumental|unavailable|error`), `offset` (from `APP_LYRICS_OFFSET`, default 0), and `lines`
  where each line has `time`, `text`, optional reading in `romaji` (Japanese romaji, Chinese pinyin, or Korean romanization), optional `translation` text for the configured `LYRICS_TRANSLATION_TARGET` (all languages; non-CJK languages are auto-detected), and `words`
  (`{text, start, end}`) for word-by-word highlighting
- `downloads`: pending count and active playlist batches
- `prompts`: pending search / failure-replacement choice prompts with options and expiry

The app's lyrics state is separate from the Discord panel's `📜` toggle, and the
toggle is per client session (device/browser), not per account: enabling lyrics
on one device does not show lyrics on another, and it never affects the bot's
Discord panel. Preferences are kept in each browser's local storage and
restored to the server via the WebSocket query on connect.

## Voice behaviour

The API intentionally does not join voice channels. If the bot is not in a
call, actions such as `/api/play` return `409` and the client shows a "not in a
call" state with playback disabled. Use Discord's `/join` first.
