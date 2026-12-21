"""aiohttp server exposing the bot's queue and controls to the local app."""

import asyncio
import ipaddress
import json
import mimetypes
import shutil
import socket
import subprocess
import time
from pathlib import Path

from aiohttp import web

from .. import paths, prompts, song_management
from ..config import env_int, env_str
from . import actions, auth, events, lyrics_service
from .actions import ActionError
from .state import build_state, principal_display, state_for_client

API_HOST = env_str("API_HOST", "auto")
API_PORT = env_int("API_PORT", 8765, 1, 65535)

_TAILSCALE_NET = ipaddress.IPv4Network("100.64.0.0/10")


def _is_tailscale_ip(value):
    try:
        return ipaddress.IPv4Address(value.strip()) in _TAILSCALE_NET
    except ValueError:
        return False


def detect_tailscale_ipv4():
    """Best-effort lookup of this host's Tailscale IPv4 address."""
    if shutil.which("tailscale"):
        try:
            result = subprocess.run(
                ["tailscale", "ip", "-4"],
                capture_output=True, text=True, timeout=2,
            )
            for line in result.stdout.splitlines():
                if _is_tailscale_ip(line):
                    return line.strip()
        except Exception:
            pass
    if shutil.which("ip"):
        try:
            result = subprocess.run(
                ["ip", "-4", "-o", "addr", "show", "dev", "tailscale0"],
                capture_output=True, text=True, timeout=2,
            )
            for token in result.stdout.split():
                if "/" in token:
                    address = token.split("/", 1)[0]
                    if _is_tailscale_ip(address):
                        return address
        except Exception:
            pass
    try:
        import fcntl
        import struct

        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            packed = struct.pack("256s", b"tailscale0")
            response = fcntl.ioctl(sock.fileno(), 0x8915, packed)  # SIOCGIFADDR
            address = socket.inet_ntoa(response[20:24])
            if _is_tailscale_ip(address):
                return address
        finally:
            sock.close()
    except Exception:
        pass
    return None


def resolve_bind_hosts():
    """Return (hosts, tailscale_ip). 'auto' listens on tailnet + loopback only."""
    configured = env_str("API_HOST", "auto")
    if configured.lower() not in ("auto", "tailscale"):
        return [configured], None
    tailscale_ip = detect_tailscale_ipv4()
    hosts = []
    if tailscale_ip:
        hosts.append(tailscale_ip)
    hosts.append("127.0.0.1")
    return hosts, tailscale_ip

_client_setting = env_str("API_CLIENT_DIR", "client/dist")
CLIENT_DIR = Path(_client_setting).expanduser()
if not CLIENT_DIR.is_absolute():
    CLIENT_DIR = paths.REPO_ROOT / CLIENT_DIR
CLIENT_DIR = CLIENT_DIR.resolve()

NO_STORE = {"Cache-Control": "no-store"}
mimetypes.add_type("application/manifest+json", ".webmanifest")
mimetypes.add_type("text/javascript", ".js")
mimetypes.add_type("image/svg+xml", ".svg")
mimetypes.add_type("image/x-icon", ".ico")

MAX_BODY_BYTES = 16 * 1024


async def _json_body(request):
    if request.content_length is not None and request.content_length > MAX_BODY_BYTES:
        raise ActionError("Request body is too large.", status=413)
    if not request.can_read_body:
        return {}
    raw = await request.read()
    if len(raw) > MAX_BODY_BYTES:
        raise ActionError("Request body is too large.", status=413)
    if not raw:
        return {}
    try:
        data = json.loads(raw.decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        raise ActionError("Invalid JSON body.")
    if not isinstance(data, dict):
        raise ActionError("JSON body must be an object.")
    return data


def _state_key_json(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


class Hub:
    """Tracks WebSocket clients and broadcasts state snapshots/notices."""

    def __init__(self, bot, tokens):
        self.bot = bot
        self.tokens = tokens
        self.clients = {}
        self.task = None
        self._wake = asyncio.Event()
        self._send_tasks = set()
        self._base_cache = {}

    def notify(self):
        self._wake.set()

    def _spawn_send(self, ws, payload):
        async def _send():
            try:
                await ws.send_str(payload)
            except Exception:
                self.clients.pop(ws, None)

        try:
            loop = asyncio.get_running_loop()
        except RuntimeError:
            return
        task = loop.create_task(_send())
        self._send_tasks.add(task)
        task.add_done_callback(self._send_tasks.discard)

    def send_notice(self, message, level="info"):
        payload = json.dumps({
            "type": "notice",
            "message": message,
            "level": level,
        })
        for ws in list(self.clients):
            self._spawn_send(ws, payload)

    async def prune_expired(self):
        now = time.time()
        for ws, info in list(self.clients.items()):
            expires_at = info.get("expires_at")
            if expires_at and expires_at <= now:
                self.clients.pop(ws, None)
                try:
                    await ws.close(code=4001, message=b"Session expired")
                except Exception:
                    pass

    def _base_serialized(self, base_state):
        """Serialize each top-level key once per broadcast, caching unchanged values."""
        keys = {}
        for key, value in base_state.items():
            cached = self._base_cache.get(key)
            if cached is not None and cached[0] == value:
                keys[key] = cached[1]
            else:
                serialized = _state_key_json(value)
                self._base_cache[key] = (value, serialized)
                keys[key] = serialized
        return keys

    async def broadcast_state(self, force=False):
        if not self.clients:
            return
        try:
            base_state = await build_state(self.bot)
        except Exception as exc:
            print(f"[api] state build failed: {exc!r}")
            return
        base_keys = self._base_serialized(base_state)
        song = song_management.get_song()
        lyrics_off = base_state["lyrics"]
        lyrics_on = None
        lyrics_on_json = None
        for ws, info in list(self.clients.items()):
            if ws not in self.clients:
                continue
            enabled = lyrics_service.is_enabled(info["client_id"])
            if enabled and lyrics_on is None:
                lyrics_on = lyrics_service.snapshot(song, True)
                lyrics_on_json = _state_key_json(lyrics_on)
            lyrics_payload = lyrics_on if enabled else lyrics_off
            personalized = state_for_client(
                base_state,
                self.bot,
                info["principal"],
                info["client_id"],
                lyrics_payload=lyrics_payload,
            )
            new_keys = dict(base_keys)
            new_keys["user"] = _state_key_json(personalized["user"])
            new_keys["lyrics_enabled"] = _state_key_json(
                personalized["lyrics_enabled"]
            )
            new_keys["lyrics"] = lyrics_on_json if enabled else base_keys["lyrics"]
            last_keys = info.get("state_keys")
            if force or last_keys is None:
                payload_state = personalized
                partial = False
            else:
                changed = {
                    key: value
                    for key, value in personalized.items()
                    if last_keys.get(key) != new_keys[key]
                }
                if not changed:
                    continue
                payload_state = changed
                partial = True
            info["state_keys"] = new_keys
            payload = json.dumps({
                "type": "state",
                "state": payload_state,
                "partial": partial,
            })
            self._spawn_send(ws, payload)

    async def run(self):
        while True:
            try:
                await asyncio.wait_for(self._wake.wait(), timeout=1.0)
            except asyncio.TimeoutError:
                pass
            self._wake.clear()
            await self.prune_expired()
            await self.broadcast_state()


CORS_HEADERS = {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Headers": "Authorization, Content-Type, X-Client-Session",
    "Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
    "Access-Control-Max-Age": "600",
}


@web.middleware
async def cors_middleware(request, handler):
    if request.method == "OPTIONS" and request.path.startswith("/api"):
        return web.Response(status=204, headers=CORS_HEADERS)
    response = await handler(request)
    if request.path.startswith("/api") and not isinstance(response, web.WebSocketResponse):
        for key, value in CORS_HEADERS.items():
            response.headers[key] = value
    return response


@web.middleware
async def auth_middleware(request, handler):
    tokens = request.app["tokens"]
    master = request.app["master"]
    path = request.path
    if path in ("/api/health", "/api/login") or not path.startswith("/api"):
        request["user"] = None
        request["user_id"] = None
        return await handler(request)
    principal = auth.authenticate(request, tokens, master)
    if principal is None:
        return web.json_response(
            {"error": "Unauthorized."}, status=401, headers=NO_STORE
        )
    request["user"] = principal
    request["user_id"] = principal.get("user_id")
    return await handler(request)


def _client_session_id(request):
    value = (
        request.headers.get("X-Client-Session")
        or request.query.get("client")
        or ""
    ).strip()
    if value and len(value) <= 128:
        return value
    principal = request.get("user") or {}
    return f"principal-{principal.get('kind')}-{principal.get('user_id')}"


def _json(data, status=200):
    return web.json_response(data, status=status, headers=NO_STORE)


def _action_routes():
    def play(request, bot, body):
        return actions.play(bot, body.get("query"), request["user_id"])

    def seek(request, bot, body):
        return actions.seek(bot, delta=body.get("delta"), position=body.get("position"))

    def loop(request, bot, body):
        return actions.set_loop(body.get("mode"))

    def lyrics(request, bot, body):
        return actions.set_lyrics(
            body.get("enabled"), client_id=_client_session_id(request)
        )

    def queue_play(request, bot, body):
        return actions.queue_play(bot, body.get("number"))

    def queue_remove(request, bot, body):
        return actions.queue_remove(
            bot, number=body.get("number"), last=body.get("last")
        )

    def queue_move(request, bot, body):
        return actions.queue_move(
            bot, number=body.get("number"), to_number=body.get("to_number")
        )

    def queue_import(request, bot, body):
        return actions.load_playlist(
            bot,
            body.get("ids"),
            mode=body.get("mode", "append"),
            title=body.get("title") or "Playlist",
            requester_id=request["user_id"],
        )

    return {
        "/api/play": play,
        "/api/pause": lambda request, bot, body: actions.pause(bot),
        "/api/resume": lambda request, bot, body: actions.resume(bot),
        "/api/toggle": lambda request, bot, body: actions.toggle_playback(bot),
        "/api/skip": lambda request, bot, body: actions.skip(bot),
        "/api/previous": lambda request, bot, body: actions.previous(bot),
        "/api/top": lambda request, bot, body: actions.top(bot),
        "/api/bottom": lambda request, bot, body: actions.bottom(bot),
        "/api/seek": seek,
        "/api/loop": loop,
        "/api/lyrics": lyrics,
        "/api/queue/play": queue_play,
        "/api/queue/remove": queue_remove,
        "/api/queue/move": queue_move,
        "/api/queue/clear": lambda request, bot, body: actions.queue_clear(bot),
        "/api/queue/export": lambda request, bot, body: actions.export_queue(),
        "/api/queue/import": queue_import,
        "/api/downloads/interject": lambda request, bot, body: actions.interject_downloads(bot),
    }


def _wrap_action(action):
    async def handler(request):
        bot = request.app["bot"]
        try:
            body = await _json_body(request)
            result = await action(request, bot, body)
        except ActionError as exc:
            events.notify_state()
            return _json({"error": exc.message}, status=exc.status)
        except Exception as exc:
            print(f"[api] {request.method} {request.path} failed: {exc!r}")
            return _json({"error": "Internal error."}, status=500)
        events.notify_state()
        return _json(result or {"ok": True})

    return handler


_LOGIN_WINDOW = 300.0
_LOGIN_MAX_FAILURES = 8
_login_failures = {}


async def handle_login(request):
    master = request.app["master"]
    if master is None:
        return _json(
            {"error": "Master password login is not enabled."}, status=404
        )
    try:
        body = await _json_body(request)
    except ActionError as exc:
        return _json({"error": exc.message}, status=exc.status)
    password = body.get("password")
    if not isinstance(password, str) or not password:
        return _json({"error": "Enter the password."}, status=400)

    remote = request.remote or "unknown"
    now = time.monotonic()
    failures = [
        stamp for stamp in _login_failures.get(remote, [])
        if now - stamp < _LOGIN_WINDOW
    ]
    if len(failures) >= _LOGIN_MAX_FAILURES:
        _login_failures[remote] = failures
        return _json(
            {"error": "Too many attempts. Try again later."}, status=429
        )
    if not auth.verify_password(password, master):
        failures.append(now)
        _login_failures[remote] = failures
        await asyncio.sleep(0.35)
        return _json({"error": "Incorrect password."}, status=401)
    _login_failures.pop(remote, None)
    token = auth.issue_session(master)
    return _json({"token": token, "user_id": master.get("user_id")})


async def handle_health(request):
    return _json({"ok": True, "service": "ytmusic-bot"})


async def handle_me(request):
    bot = request.app["bot"]
    principal = request["user"]
    return _json({
        "user_id": principal.get("user_id"),
        "display_name": principal_display(bot, principal),
        "kind": principal.get("kind"),
    })


async def handle_state(request):
    bot = request.app["bot"]
    state = await build_state(bot)
    return _json(state_for_client(
        state, bot, request["user"], _client_session_id(request)
    ))


async def handle_queue_export(request):
    return _json(await actions.export_queue())


async def handle_ws(request):
    bot = request.app["bot"]
    hub = request.app["hub"]
    principal = request["user"]
    client_id = _client_session_id(request)
    lyrics_param = (request.query.get("lyrics") or "").strip().lower()
    if lyrics_param in ("1", "true", "on"):
        lyrics_service.set_enabled(client_id, True)
    elif lyrics_param in ("0", "false", "off"):
        lyrics_service.set_enabled(client_id, False)
    info = {
        "principal": principal,
        "client_id": client_id,
        "expires_at": principal.get("exp"),
        "state_keys": None,
    }
    ws = web.WebSocketResponse(heartbeat=30, max_msg_size=64 * 1024)
    await ws.prepare(request)
    hub.clients[ws] = info
    try:
        state = await build_state(bot)
        personalized = state_for_client(state, bot, principal, client_id)
        info["state_keys"] = {
            key: _state_key_json(value)
            for key, value in personalized.items()
        }
        payload = json.dumps({
            "type": "state",
            "state": personalized,
            "partial": False,
        })
        await ws.send_str(payload)
        async for message in ws:
            if message.type == web.WSMsgType.TEXT:
                if message.data == "ping":
                    await ws.send_str('{"type":"pong"}')
                elif message.data == "refresh":
                    hub.notify()
            elif message.type == web.WSMsgType.ERROR:
                break
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[api] websocket error: {exc!r}")
    finally:
        hub.clients.pop(ws, None)
    return ws


async def handle_answer_prompt(request):
    prompt_id = request.match_info["prompt_id"]
    try:
        body = await _json_body(request)
    except ActionError as exc:
        return _json({"error": exc.message}, status=exc.status)
    ok, error = prompts.answer(prompt_id, body.get("index"))
    if not ok:
        status = 400 if "Invalid" in (error or "") else 404
        return _json({"error": error}, status=status)
    events.notify_state()
    return _json({"ok": True})


async def handle_cancel_prompt(request):
    prompt_id = request.match_info["prompt_id"]
    if not prompts.cancel(prompt_id):
        return _json({"error": "That prompt has expired or was already answered."}, status=404)
    events.notify_state()
    return _json({"ok": True})


async def handle_spa(request):
    rel = request.match_info.get("tail", "")
    if rel == "api" or rel.startswith("api/"):
        return _json({"error": "Not found."}, status=404)
    client_dir = request.app["client_dir"]
    if not client_dir.is_dir():
        return web.Response(
            status=503,
            content_type="text/plain",
            text=(
                "The web client has not been built yet. Run:\n"
                "  cd client && npm install && npm run build\n"
                "or use the Vite dev server with `npm run dev`.\n"
            ),
            headers=NO_STORE,
        )
    target = None
    if rel:
        candidate = (client_dir / rel).resolve()
        try:
            candidate.relative_to(client_dir)
            if candidate.is_file():
                target = candidate
        except ValueError:
            target = None
    if target is None:
        target = client_dir / "index.html"
    if not target.is_file():
        return web.Response(status=404, text="Not found.", headers=NO_STORE)
    headers = {}
    if target.name == "index.html" or target.name == "sw.js":
        headers["Cache-Control"] = "no-cache"
    elif "assets" in target.parts:
        headers["Cache-Control"] = "public, max-age=31536000, immutable"
    return web.FileResponse(target, headers=headers)


def create_app(bot, tokens, master):
    app = web.Application(middlewares=[cors_middleware, auth_middleware], client_max_size=MAX_BODY_BYTES)
    app["bot"] = bot
    app["tokens"] = tokens
    app["master"] = master
    app["client_dir"] = CLIENT_DIR
    hub = Hub(bot, tokens)
    app["hub"] = hub

    app.router.add_get("/api/health", handle_health)
    app.router.add_post("/api/login", handle_login)
    app.router.add_get("/api/me", handle_me)
    app.router.add_get("/api/state", handle_state)
    app.router.add_get("/api/queue/export", handle_queue_export)
    app.router.add_get("/api/ws", handle_ws)
    for path, action in _action_routes().items():
        app.router.add_post(path, _wrap_action(action))
    app.router.add_post("/api/prompts/{prompt_id}", handle_answer_prompt)
    app.router.add_delete("/api/prompts/{prompt_id}", handle_cancel_prompt)
    app.router.add_get("/{tail:.*}", handle_spa)
    return app


_runtime = {"runner": None, "hub": None, "sites": []}


async def start(bot):
    """Start the API server on the bot's event loop.  No-op without auth."""
    tokens = auth.parse_tokens()
    master = auth.parse_master()
    if not tokens and master is None:
        print("[api] neither API_TOKENS nor API_MASTER_PASSWORD is set; local API disabled")
        return False
    if master is not None and len(master["password"]) < 8:
        print("[api] warning: API_MASTER_PASSWORD is shorter than 8 characters")
    app = create_app(bot, tokens, master)
    runner = web.AppRunner(app, access_log=None)
    await runner.setup()
    hosts, tailscale_ip = resolve_bind_hosts()
    sites = []
    for host in hosts:
        site = web.TCPSite(runner, host, API_PORT)
        try:
            await site.start()
        except OSError as exc:
            print(f"[api] could not listen on {host}:{API_PORT}: {exc}")
            for started in sites:
                try:
                    await started.stop()
                except Exception:
                    pass
            await runner.cleanup()
            return False
        sites.append(site)
    hub = app["hub"]
    hub.task = asyncio.create_task(hub.run())
    _runtime["runner"] = runner
    _runtime["hub"] = hub
    _runtime["sites"] = sites
    prompts.set_change_hook(events.notify_state)
    events.set_notifiers(hub.notify, hub.send_notice)
    print("[api] listening on " + ", ".join(
        f"http://{host}:{API_PORT}" for host in hosts
    ))
    if env_str("API_HOST", "auto").lower() in ("auto", "tailscale") and not tailscale_ip:
        print(
            "[api] no Tailscale IPv4 detected; bound to loopback only. "
            "Start Tailscale or set API_HOST=<tailscale-ip> (or 0.0.0.0)."
        )
    return True


async def stop():
    hub = _runtime.get("hub")
    if hub is not None:
        if hub.task is not None:
            hub.task.cancel()
            try:
                await hub.task
            except (asyncio.CancelledError, Exception):
                pass
        for ws in list(hub.clients):
            try:
                await ws.close()
            except Exception:
                pass
        hub.clients.clear()
    for site in _runtime.get("sites") or []:
        try:
            await site.stop()
        except Exception:
            pass
    runner = _runtime.get("runner")
    if runner is not None:
        try:
            await runner.cleanup()
        except Exception:
            pass
    _runtime["runner"] = None
    _runtime["hub"] = None
    _runtime["sites"] = []
    prompts.set_change_hook(None)
    events.set_notifiers()
