"""Interactive selection prompts shared by the Discord views and local API.

A prompt is created whenever the bot needs a user to pick one of several
uploads (search results, failed-video replacements).  Both the Discord message
and the local app can resolve the same prompt; whichever answers first wins.
An unanswered prompt resolves to ``None`` unless ``auto_pick`` is set, in which
case the first option is chosen when ``timeout`` elapses.
"""

import asyncio
import time
import uuid

_prompts = {}
_change_hook = None


def set_change_hook(func):
    global _change_hook
    _change_hook = func


def _changed():
    if _change_hook is None:
        return
    try:
        _change_hook()
    except Exception:
        pass


def public_option(option):
    """Strip internal fields (such as the direct URL) from a search option."""
    if not isinstance(option, dict):
        return {}
    return {
        "song_id": option.get("song_id"),
        "song_name": option.get("song_name") or "Unknown title",
        "song_artist": option.get("song_artist") or "Unknown artist",
        "song_duration": option.get("song_duration"),
        "song_cover": option.get("song_cover"),
        "song_album": option.get("song_album"),
    }


class Prompt:
    def __init__(self, prompt_id, kind, query, options, requester_id,
                 timeout, auto_pick, source):
        self.id = prompt_id
        self.kind = kind
        self.query = query
        self.options = list(options or [])
        self.requester_id = requester_id
        self.timeout = timeout
        self.auto_pick = auto_pick
        self.source = source
        self.created_at = time.time()
        self.expires_at = self.created_at + timeout
        self.future = asyncio.get_running_loop().create_future()
        self._timer = None

    def public(self):
        return {
            "id": self.id,
            "kind": self.kind,
            "query": self.query,
            "options": [public_option(option) for option in self.options],
            "requester_id": self.requester_id,
            "source": self.source,
            "created_at": self.created_at,
            "expires_at": self.expires_at,
            "auto_pick": self.auto_pick,
        }


def create(kind, query, options, requester_id=None, timeout=30,
           auto_pick=False, source="api"):
    """Register a new prompt and start its timeout timer."""
    options = [option for option in (options or []) if isinstance(option, dict)]
    prompt_id = uuid.uuid4().hex[:12]
    prompt = Prompt(
        prompt_id, kind, query, options, requester_id,
        float(timeout), bool(auto_pick), source,
    )
    _prompts[prompt.id] = prompt

    def _on_timeout():
        if prompt.future.done():
            return
        if prompt.auto_pick and prompt.options:
            prompt.future.set_result(prompt.options[0])
        else:
            prompt.future.set_result(None)

    prompt._timer = asyncio.get_running_loop().call_later(
        max(0.0, float(timeout)), _on_timeout
    )

    def _finalize(_future):
        if prompt._timer is not None:
            prompt._timer.cancel()
            prompt._timer = None
        if _prompts.get(prompt.id) is prompt:
            _prompts.pop(prompt.id, None)
            _changed()

    prompt.future.add_done_callback(_finalize)
    _changed()
    return prompt


def answer(prompt_id, index):
    """Resolve a prompt by option index.  Returns (ok, error_message)."""
    prompt = _prompts.get(prompt_id)
    if prompt is None:
        return False, "That prompt has expired or was already answered."
    if prompt.future.done():
        return False, "That prompt has already been answered."
    try:
        index = int(index)
    except (TypeError, ValueError):
        return False, "Invalid selection."
    if not (0 <= index < len(prompt.options)):
        return False, "Invalid selection."
    prompt.future.set_result(prompt.options[index])
    return True, None


def cancel(prompt_id):
    prompt = _prompts.get(prompt_id)
    if prompt is None or prompt.future.done():
        return False
    prompt.future.set_result(None)
    return True


def get(prompt_id):
    return _prompts.get(prompt_id)


def list_prompts():
    return [
        prompt.public()
        for prompt in sorted(_prompts.values(), key=lambda item: item.created_at)
    ]
