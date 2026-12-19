const { app, BrowserWindow, protocol, ipcMain, shell } = require('electron');
const path = require('path');
const fs = require('fs');
const { MprisMedia } = require('./mpris');

const RENDERER_DIR = path.join(__dirname, 'renderer');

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

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 1180,
    height: 820,
    minWidth: 360,
    minHeight: 540,
    backgroundColor: '#090b10',
    title: 'Discord Music Remote',
    icon: path.join(RENDERER_DIR, 'icons', 'icon-512.png'),
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false,
    },
  });
  mainWindow.setMenuBarVisibility(false);
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    shell.openExternal(url);
    return { action: 'deny' };
  });
  mainWindow.loadURL('app://bundle/index.html');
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
    if (!mainWindow) return;
    if (mainWindow.isMinimized()) mainWindow.restore();
    mainWindow.show();
    mainWindow.focus();
  });

  app.whenReady().then(() => {
    registerProtocol();
    media = new MprisMedia({
      onCommand: (command) => {
        if (mainWindow && !mainWindow.isDestroyed()) {
          mainWindow.webContents.send('media-command', command);
        }
      },
      onRaise: () => {
        if (!mainWindow) return;
        if (mainWindow.isMinimized()) mainWindow.restore();
        mainWindow.show();
        mainWindow.focus();
      },
      onQuit: () => app.quit(),
    });
    media.init();
    ipcMain.on('media-state', (_event, state) => {
      if (media) media.updateState(state);
    });
    createWindow();
    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0) createWindow();
    });
  });

  app.on('window-all-closed', () => app.quit());
  app.on('before-quit', () => {
    if (media) media.destroy();
  });
}
