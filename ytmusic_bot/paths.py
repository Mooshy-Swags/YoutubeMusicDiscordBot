"""Filesystem layout for runtime data.

Everything lives inside the repository by default, under ``data/``. The
location can be overridden with the ``BOT_DATA_DIR`` environment variable
(absolute, or relative to the repository root). Legacy dotfiles/directories
from the old flat layout are migrated into the data directory on import.
"""

import shutil
from pathlib import Path

from .config import env_str

PACKAGE_DIR = Path(__file__).resolve().parent
REPO_ROOT = PACKAGE_DIR.parent

_data_setting = env_str("BOT_DATA_DIR", None)
if _data_setting:
    DATA_DIR = Path(_data_setting).expanduser()
    if not DATA_DIR.is_absolute():
        DATA_DIR = REPO_ROOT / DATA_DIR
else:
    DATA_DIR = REPO_ROOT / "data"
DATA_DIR = DATA_DIR.resolve()

MUSIC_CACHE = DATA_DIR / "music_cache"
PLAYLIST_CACHE = DATA_DIR / "playlist_cache.json"
PLAYER_STATE = DATA_DIR / "player_state.json"
TRASH_FILE = DATA_DIR / "music_trash.json"
LYRICS_DIR = DATA_DIR / "lyrics_cache"


def _migrate_legacy():
    """Move the old repo-root runtime files into the data directory once."""
    legacy_cache = REPO_ROOT / ".music_cache"
    if legacy_cache.is_dir():
        MUSIC_CACHE.mkdir(parents=True, exist_ok=True)
        moved = 0
        for item in legacy_cache.iterdir():
            target = MUSIC_CACHE / item.name
            if not target.exists():
                try:
                    shutil.move(str(item), str(target))
                    moved += 1
                except OSError as exc:
                    print(f"[data] could not migrate {item}: {exc}")
        try:
            legacy_cache.rmdir()
        except OSError:
            pass
        if moved:
            print(f"[data] migrated {moved} cached file(s) to {MUSIC_CACHE}")

    legacy_files = (
        (REPO_ROOT / ".playlist_cache.json", PLAYLIST_CACHE),
        (REPO_ROOT / ".player_state.json", PLAYER_STATE),
        (REPO_ROOT / ".music_trash.json", TRASH_FILE),
    )
    for legacy, target in legacy_files:
        if legacy.is_file() and not target.exists():
            try:
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.move(str(legacy), str(target))
                print(f"[data] migrated {legacy.name} to {target}")
            except OSError as exc:
                print(f"[data] could not migrate {legacy}: {exc}")


DATA_DIR.mkdir(parents=True, exist_ok=True)
_migrate_legacy()
MUSIC_CACHE.mkdir(parents=True, exist_ok=True)
LYRICS_DIR.mkdir(parents=True, exist_ok=True)
