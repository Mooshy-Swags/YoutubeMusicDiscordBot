"""Token, master-password and session authentication helpers."""

import base64
import hashlib
import hmac
import json
import time

from ..config import env_int, env_str


def parse_tokens(raw=None):
    """Parse ``API_TOKENS`` as comma/newline separated ``user_id:token`` pairs.

    Returns a list of ``(token, user_id)`` pairs, skipping malformed entries.
    """
    if raw is None:
        raw = env_str("API_TOKENS", "")
    entries = []
    seen = set()
    for chunk in raw.replace("\n", ",").split(","):
        chunk = chunk.strip()
        if not chunk or ":" not in chunk:
            continue
        user_part, token = chunk.split(":", 1)
        user_part = user_part.strip()
        token = token.strip()
        if not user_part or not token or not user_part.isdigit():
            print(f"[api] ignoring malformed API_TOKENS entry for {user_part!r}")
            continue
        if token in seen:
            print("[api] ignoring duplicate token in API_TOKENS")
            continue
        seen.add(token)
        entries.append((token, int(user_part)))
    return entries


def extract_token(request):
    header = request.headers.get("Authorization", "")
    if header.lower().startswith("bearer "):
        token = header[7:].strip()
        if token:
            return token
    return (request.query.get("token") or "").strip() or None


def authenticate(request, tokens):
    """Return the Discord user ID matching the request token, or None."""
    token = extract_token(request)
    if not token:
        return None
    matched = None
    for expected, user_id in tokens:
        if hmac.compare_digest(expected, token):
            matched = user_id
    return matched


# ---------------------------------------------------------------------------
# Master password sessions
# ---------------------------------------------------------------------------

SESSION_CONTEXT = b"ytmusic-remote-session-v1"


def parse_master():
    """Read master-password settings; returns None when disabled."""
    password = env_str("API_MASTER_PASSWORD", "")
    if not password:
        return None
    user_raw = env_str("API_MASTER_USER_ID", "")
    user_id = int(user_raw) if user_raw.isdigit() else None
    days = env_int("API_SESSION_DAYS", 30, 1, 3650)
    return {
        "password": password,
        "user_id": user_id,
        "session_seconds": days * 86400,
    }


def _signing_key(password):
    return hashlib.sha256(SESSION_CONTEXT + b"\0" + password.encode("utf-8")).digest()


def _b64encode(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def _b64decode(text):
    padding = "=" * (-len(text) % 4)
    return base64.urlsafe_b64decode(text + padding)


def issue_session(master, now=None):
    """Create a signed, expiring session token for the master password."""
    now = time.time() if now is None else now
    payload = {
        "iat": int(now),
        "exp": int(now + master["session_seconds"]),
        "uid": master.get("user_id"),
        "kind": "master",
    }
    raw = json.dumps(payload, separators=(",", ":"), sort_keys=True).encode("utf-8")
    signature = hmac.new(
        _signing_key(master["password"]), raw, hashlib.sha256
    ).digest()
    return f"{_b64encode(raw)}.{_b64encode(signature)}"


def verify_session(token, master, now=None):
    """Return a principal for a valid session token, else None."""
    if not master or not isinstance(token, str) or "." not in token:
        return None
    try:
        payload_part, signature_part = token.split(".", 1)
        raw = _b64decode(payload_part)
        signature = _b64decode(signature_part)
    except Exception:
        return None
    expected = hmac.new(
        _signing_key(master["password"]), raw, hashlib.sha256
    ).digest()
    if not hmac.compare_digest(signature, expected):
        return None
    try:
        payload = json.loads(raw.decode("utf-8"))
    except Exception:
        return None
    if not isinstance(payload, dict):
        return None
    now = time.time() if now is None else now
    if not isinstance(payload.get("exp"), (int, float)) or payload["exp"] < now:
        return None
    user_id = payload.get("uid")
    if user_id is not None and not isinstance(user_id, int):
        return None
    return {
        "kind": "master",
        "user_id": user_id,
        "exp": int(payload["exp"]),
    }


def verify_password(password, master):
    if not master or not isinstance(password, str):
        return False
    return hmac.compare_digest(
        password.encode("utf-8"), master["password"].encode("utf-8")
    )


def authenticate(request, tokens, master=None):
    """Return a principal dict ({kind, user_id}) or None."""
    token = extract_token(request)
    if not token:
        return None
    for expected, user_id in tokens:
        if hmac.compare_digest(expected, token):
            return {"kind": "token", "user_id": user_id}
    return verify_session(token, master)
