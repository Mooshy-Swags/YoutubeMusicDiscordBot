"""Lightweight in-process notifications from actions/prompts to the API hub."""

_state_listeners = []
_notice_listeners = []


def set_notifiers(state_fn=None, notice_fn=None):
    _state_listeners.clear()
    _notice_listeners.clear()
    if state_fn is not None:
        _state_listeners.append(state_fn)
    if notice_fn is not None:
        _notice_listeners.append(notice_fn)


def notify_state():
    for callback in list(_state_listeners):
        try:
            callback()
        except Exception:
            pass


def notify_notice(message, level="info"):
    for callback in list(_notice_listeners):
        try:
            callback(str(message), level)
        except Exception:
            pass
