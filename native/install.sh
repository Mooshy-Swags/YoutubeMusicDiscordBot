#!/usr/bin/env bash
# Build and install the native Rust Discord Music Remote client.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$SCRIPT_DIR"

cargo build --release
BIN="$SCRIPT_DIR/target/release/discord-music-remote-native"
if [ ! -x "$BIN" ]; then
  echo "Native build not found: $BIN" >&2
  exit 1
fi

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
INSTALL_DIR="$DATA_HOME/discord-music-remote-native"
BIN_DIR="$HOME/.local/bin"
ICON_SRC="$REPO_DIR/client/public/icons/icon-512.png"
mkdir -p "$INSTALL_DIR" "$BIN_DIR" "$DATA_HOME/applications" \
  "$DATA_HOME/icons/hicolor/512x512/apps"
cp -f "$BIN" "$INSTALL_DIR/discord-music-remote-native"
ln -sf "$INSTALL_DIR/discord-music-remote-native" "$BIN_DIR/discord-music-remote-native"
if [ -f "$ICON_SRC" ]; then
  cp -f "$ICON_SRC" "$DATA_HOME/icons/hicolor/512x512/apps/discord-music-remote-native.png"
fi

cat > "$DATA_HOME/applications/discord-music-remote-native.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Discord Music Remote (Native)
GenericName=Music Player
Comment=Control the Discord music bot
Exec="$INSTALL_DIR/discord-music-remote-native"
Icon=discord-music-remote-native
Terminal=false
Categories=AudioVideo;Audio;Player;Music;
Keywords=music;player;audio;queue;lyrics;playlist;discord;
StartupWMClass=discord-music-remote-native
StartupNotify=true
DESKTOP
chmod +x "$DATA_HOME/applications/discord-music-remote-native.desktop"

echo "Built and installed Discord Music Remote (Native) to $INSTALL_DIR"
echo "Run: discord-music-remote-native (or from the app menu)"
echo "Data (login config + local playlists): ${XDG_DATA_HOME:-$HOME/.local/share}/discord-music-remote-native/"
