"""Token parsing and constant-time authentication helpers."""

import hmac

from ..config import env_str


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
