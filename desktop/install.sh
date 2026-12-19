#!/usr/bin/env bash
# Install the packaged desktop app into ~/.local and create a desktop entry.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DIR="$SCRIPT_DIR/dist-bin/Discord Music Remote-linux-x64"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
INSTALL_DIR="$DATA_HOME/discord-music-remote"
BIN_DIR="$HOME/.local/bin"

if [ ! -x "$APP_DIR/Discord Music Remote" ]; then
  echo "Desktop build not found. Build it first:" >&2
  echo "  cd \"$SCRIPT_DIR\" && npm install && npm run package" >&2
  exit 1
fi

mkdir -p "$BIN_DIR" "$DATA_HOME/applications" \
  "$DATA_HOME/icons/hicolor/512x512/apps"

# Swap the install directory atomically so a running instance doesn't block
# updates with "Text file busy".
STAGE_DIR="$DATA_HOME/discord-music-remote.new"
OLD_DIR="$DATA_HOME/discord-music-remote.old"
rm -rf "$STAGE_DIR" "$OLD_DIR"
mkdir -p "$STAGE_DIR"
cp -a "$APP_DIR/." "$STAGE_DIR/"
if [ -d "$INSTALL_DIR" ]; then
  mv "$INSTALL_DIR" "$OLD_DIR"
fi
mv "$STAGE_DIR" "$INSTALL_DIR"
rm -rf "$OLD_DIR"
cp -f "$SCRIPT_DIR/renderer/icons/icon-512.png" \
  "$DATA_HOME/icons/hicolor/512x512/apps/discord-music-remote.png"
ln -sf "$INSTALL_DIR/Discord Music Remote" "$BIN_DIR/discord-music-remote"

cat > "$DATA_HOME/applications/discord-music-remote.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Discord Music Remote
Comment=Control the Discord music bot
Exec="$INSTALL_DIR/Discord Music Remote" --class=discord-music-remote %U
Icon=discord-music-remote
Terminal=false
Categories=AudioVideo;Audio;Player;Network;
StartupWMClass=discord-music-remote
StartupNotify=true
DESKTOP
chmod +x "$DATA_HOME/applications/discord-music-remote.desktop"

if [ "${1:-}" = "--autostart" ]; then
  mkdir -p "$HOME/.config/autostart"
  cat > "$HOME/.config/autostart/discord-music-remote.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Discord Music Remote
Comment=Control the Discord music bot
Exec="$INSTALL_DIR/Discord Music Remote" --class=discord-music-remote --hidden
Icon=discord-music-remote
Terminal=false
X-GNOME-Autostart-enabled=true
DESKTOP
  echo "Enabled autostart (starts hidden in the tray on login)"
fi

echo "Installed Discord Music Remote to $INSTALL_DIR"
echo "Launcher: discord-music-remote (or the desktop application menu)"
echo "Closing the window hides the app to the system tray; use the tray menu to quit."
