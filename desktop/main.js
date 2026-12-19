const {
  app,
  BrowserWindow,
  Menu,
  Tray,
  nativeImage,
  protocol,
  ipcMain,
  shell,
} = require('electron');
const path = require('path');
const fs = require('fs');
const { MprisMedia } = require('./mpris');
const { writeLyricsFile } = require('./lyrics-sync');

const RENDERER_DIR = path.join(__dirname, 'renderer');
const startHidden = process.argv.includes('--hidden');

protocol.registerSchemesAsPrivileged([
  {
    scheme: 'app',
    privileges: {
      standard: true,
      secure: false,
      supportFetchAPI: true,
      corsEnabled: true,
      stream: true,
    },
  },
]);

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.webmanifest': 'application/manifest+json',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.mp3': 'audio/mpeg',
};

let mainWindow = null;
let media = null;
let tray = null;
let isQuitting = false;
let latestState = null;
let trayMenuKey = null;

function registerProtocol() {
  protocol.handle('app', (request) => {
    let pathname = '/';
    try {
      pathname = decodeURIComponent(new URL(request.url).pathname) || '/';
    } catch {
      pathname = '/';
    }
    if (pathname === '/') pathname = '/index.html';
    const filePath = path.resolve(RENDERER_DIR, `.${pathname}`);
    if (
      filePath.startsWith(`${RENDERER_DIR}${path.sep}`) &&
      fs.existsSync(filePath) &&
      fs.statSync(filePath).isFile()
    ) {
      const ext = path.extname(filePath).toLowerCase();
      return new Response(fs.readFileSync(filePath), {
        headers: { 'content-type': MIME_TYPES[ext] || 'application/octet-stream' },
      });
    }
    const index = path.join(RENDERER_DIR, 'index.html');
    if (fs.existsSync(index)) {
      return new Response(fs.readFileSync(index), {
        headers: { 'content-type': MIME_TYPES['.html'] },
      });
    }
    return new Response('Renderer not built. Run npm run prepare-renderer.', {
      status: 404,
      headers: { 'content-type': 'text/plain' },
    });
  });
}

function sendMediaCommand(command) {
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send('media-command', command);
  }
}

function showWindow() {
  if (!mainWindow || mainWindow.isDestroyed()) {
    createWindow();
    return;
  }
  if (mainWindow.isMinimized()) mainWindow.restore();
  mainWindow.show();
  mainWindow.focus();
}

function trayStatusLabel() {
  if (!latestState || !latestState.inCall || !latestState.title) return 'Not playing';
  const artist = latestState.artist ? ` — ${latestState.artist}` : '';
  const text = `${latestState.title}${artist}`;
  return text.length > 64 ? `${text.slice(0, 63)}…` : text;
}

function refreshTray() {
  if (!tray) return;
  const status = latestState ? latestState.status : 'idle';
  const key = `${trayStatusLabel()}|${status}|${latestState && latestState.inCall ? 1 : 0}`;
  if (key === trayMenuKey) return;
  trayMenuKey = key;
  const label = trayStatusLabel();
  tray.setToolTip(`Discord Music Remote — ${label}`);
  const playing = status === 'playing';
  const menu = Menu.buildFromTemplate([
    { label, enabled: false },
    { type: 'separator' },
    { label: playing ? 'Pause' : 'Play', click: () => sendMediaCommand({ action: 'playpause' }) },
    { label: 'Next', click: () => sendMediaCommand({ action: 'next' }) },
    { label: 'Previous', click: () => sendMediaCommand({ action: 'previous' }) },
    { type: 'separator' },
    { label: 'Show window', click: showWindow },
    {
      label: 'Quit',
      click: () => {
        isQuitting = true;
        app.quit();
      },
    },
  ]);
  tray.setContextMenu(menu);
}

function createTray() {
  try {
    const iconPath = path.join(RENDERER_DIR, 'icons', 'icon-192.png');
    let image = nativeImage.createFromPath(iconPath);
    if (!image.isEmpty()) {
      image = image.resize({ width: 32, height: 32 });
    }
    tray = new Tray(image);
    tray.setToolTip('Discord Music Remote');
    tray.on('click', showWindow);
    tray.on('double-click', showWindow);
    refreshTray();
  } catch (err) {
    console.error('[tray] failed to initialize:', err);
    tray = null;
  }
}

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 1180,
    height: 820,
    minWidth: 360,
    minHeight: 540,
    show: false,
    backgroundColor: '#090b10',
    title: 'Discord Music Remote',
    icon: path.join(RENDERER_DIR, 'icons', 'icon-512.png'),
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      backgroundThrottling: false,
    },
  });
  mainWindow.setMenuBarVisibility(false);
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    shell.openExternal(url);
    return { action: 'deny' };
  });
  mainWindow.webContents.on('will-navigate', (event, url) => {
    if (!url.startsWith('app://bundle/')) {
      event.preventDefault();
    }
  });
  mainWindow.loadURL('app://bundle/index.html');
  mainWindow.once('ready-to-show', () => {
    if (!startHidden) mainWindow.show();
  });
  mainWindow.on('close', (event) => {
    if (isQuitting || !tray) return;
    event.preventDefault();
    mainWindow.hide();
  });
  mainWindow.on('closed', () => {
    mainWindow = null;
  });
}

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.setName('Discord Music Remote');
  if (typeof app.setDesktopName === 'function') {
    app.setDesktopName('discord-music-remote.desktop');
  }

  app.on('second-instance', () => {
    showWindow();
  });

  app.whenReady().then(() => {
    registerProtocol();
    createTray();
    media = new MprisMedia({
      onCommand: sendMediaCommand,
      onRaise: showWindow,
      onQuit: () => {
        isQuitting = true;
        app.quit();
      },
    });
    media.init();
    ipcMain.on('get-default-server-url', (event) => {
      event.returnValue = process.env.DISCORD_MUSIC_SERVER || '';
    });
    ipcMain.on('media-state', (_event, state) => {
      latestState = state || null;
      if (media) media.updateState(state);
      refreshTray();
    });
    ipcMain.on('lyrics-sync', (_event, payload) => {
      writeLyricsFile(payload);
    });
    createWindow();
    app.on('activate', showWindow);
  });

  app.on('window-all-closed', () => {
    if (isQuitting || !tray) app.quit();
  });
  app.on('before-quit', () => {
    isQuitting = true;
    if (media) media.destroy();
    if (tray) {
      tray.destroy();
      tray = null;
    }
  });
}
