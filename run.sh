#!/usr/bin/env bash
# Start the bot + local API, creating the venv and web client build as needed.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

PYTHON="${PYTHON:-python3}"
VENV="${VENV:-.venv}"
SKIP_BUILD=0

for arg in "$@"; do
  case "$arg" in
    --no-build)
      SKIP_BUILD=1
      ;;
    -h|--help)
      cat <<'USAGE'
Usage: ./run.sh [--no-build]

Starts the YouTube Music Discord bot together with the local app API.

  - Creates .venv and installs requirements.txt if needed.
  - Builds client/dist when the web client sources changed (needs Node/npm).
  - Starts main.py in the foreground (Ctrl+C to stop).

Set API_TOKENS in .env to enable the local app API. Use --no-build to skip
the web client build step.
USAGE
      exit 0
      ;;
    *)
      echo "Unknown option: $arg (try --help)" >&2
      exit 2
      ;;
  esac
done

if [ ! -f .env ]; then
  echo "warning: .env not found; copy .env.example to .env and set DISCORD_TOKEN" >&2
fi

if [ ! -x "$VENV/bin/python" ]; then
  echo "[run] creating virtualenv in $VENV"
  "$PYTHON" -m venv "$VENV"
fi

REQ_HASH="$(sha256sum requirements.txt | cut -d' ' -f1)"
REQ_STAMP="$VENV/.requirements.sha256"
if [ ! -f "$REQ_STAMP" ] || [ "$(cat "$REQ_STAMP")" != "$REQ_HASH" ]; then
  echo "[run] installing Python dependencies"
  "$VENV/bin/python" -m pip install -q --upgrade pip
  "$VENV/bin/python" -m pip install -q -r requirements.txt
  printf '%s\n' "$REQ_HASH" > "$REQ_STAMP"
fi

if [ "$SKIP_BUILD" -eq 0 ]; then
  NEED_BUILD=0
  if [ ! -f client/dist/index.html ]; then
    NEED_BUILD=1
  elif [ -n "$(find client/src client/public client/index.html \
      client/package.json client/vite.config.ts \
      -newer client/dist/index.html -print -quit 2>/dev/null)" ]; then
    NEED_BUILD=1
  fi

  if [ "$NEED_BUILD" -eq 1 ]; then
    if ! command -v npm >/dev/null 2>&1; then
      echo "[run] npm not found; skipping client build (the API still works, but the web app needs Node)" >&2
    else
      echo "[run] building web client"
      (
        cd client
        NPM_STAMP="node_modules/.install-stamp"
        if [ ! -d node_modules ] || [ ! -f "$NPM_STAMP" ] \
            || [ package.json -nt "$NPM_STAMP" ] \
            || [ package-lock.json -nt "$NPM_STAMP" ]; then
          npm install --no-audit --no-fund
          touch "$NPM_STAMP"
        fi
        npm run build
      )
      touch client/dist/index.html
    fi
  fi
fi

echo "[run] starting bot"
exec "$VENV/bin/python" -u main.py
