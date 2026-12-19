const fs = require('fs');
const os = require('os');
const path = require('path');

function expandHome(value) {
  if (value === '~') return os.homedir();
  if (value.startsWith('~/')) return path.join(os.homedir(), value.slice(2));
  return value;
}

function resolveLyricsDir() {
  const override =
    process.env.DISCORD_MUSIC_LYRICS_DIR || process.env.LYRICS_SYNC_DIR;
  if (override) return expandHome(override);
  const home = os.homedir();
  const candidates = [
    path.join(home, '.config', 'caelestia', 'shell.json'),
    path.join(home, '.config', 'caelestia', 'shell', 'config.json'),
    path.join(home, '.config', 'caelestia', 'config.json'),
  ];
  for (const file of candidates) {
    try {
      const data = JSON.parse(fs.readFileSync(file, 'utf8'));
      const dir = data && data.paths && data.paths.lyricsDir;
      if (typeof dir === 'string' && dir.trim()) {
        return expandHome(dir.trim());
      }
    } catch {
      // Try the next config location.
    }
  }
  return path.join(home, 'Music', 'lyrics');
}

function sanitizePart(value) {
  return String(value || '').replace(/[/\0]/g, '_');
}

function formatLrcTime(seconds) {
  const total = Math.max(0, Number(seconds) || 0);
  const minutes = Math.floor(total / 60);
  const secs = total - minutes * 60;
  return `[${String(minutes).padStart(2, '0')}:${secs.toFixed(2).padStart(5, '0')}]`;
}

function buildLrc(payload) {
  const artist = String(payload.artist || 'Unknown artist');
  const title = String(payload.title || 'Unknown title');
  const offset = Number(payload.offset) || 0;
  const rows = [`[ar:${artist}]`, `[ti:${title}]`];
  for (const line of payload.lines || []) {
    if (!line || typeof line.text !== 'string') continue;
    const time = (Number(line.time) || 0) - offset;
    rows.push(`${formatLrcTime(time)}${line.text.replace(/\r?\n/g, ' ')}`);
  }
  return `${rows.join('\n')}\n`;
}

function writeLyricsFile(payload) {
  if (
    !payload ||
    !payload.title ||
    !Array.isArray(payload.lines) ||
    payload.lines.length === 0
  ) {
    return null;
  }
  const artist = String(payload.artist || 'Unknown artist');
  const title = String(payload.title);
  const dir = resolveLyricsDir();
  const filePath = path.join(
    dir,
    `${sanitizePart(artist)} - ${sanitizePart(title)}.lrc`,
  );
  try {
    const content = buildLrc({ ...payload, artist, title });
    if (fs.existsSync(filePath)) {
      try {
        if (fs.readFileSync(filePath, 'utf8') === content) return filePath;
      } catch {
        // Fall through and rewrite the file.
      }
    }
    fs.mkdirSync(dir, { recursive: true });
    const tmp = `${filePath}.tmp`;
    fs.writeFileSync(tmp, content, 'utf8');
    fs.renameSync(tmp, filePath);
    return filePath;
  } catch (err) {
    console.error(`[lyrics] failed to write ${filePath}:`, err);
    return null;
  }
}

module.exports = { resolveLyricsDir, buildLrc, writeLyricsFile };
