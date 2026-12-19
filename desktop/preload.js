const { contextBridge, ipcRenderer } = require('electron');

let defaultServerUrl = '';
try {
  defaultServerUrl = ipcRenderer.sendSync('get-default-server-url') || '';
} catch {
  defaultServerUrl = '';
}

contextBridge.exposeInMainWorld('desktopMedia', {
  isDesktop: true,
  defaultServerUrl,
  sendState: (state) => ipcRenderer.send('media-state', state),
  syncLyrics: (payload) => ipcRenderer.send('lyrics-sync', payload),
  onCommand: (callback) => {
    const listener = (_event, command) => callback(command);
    ipcRenderer.on('media-command', listener);
    return () => ipcRenderer.removeListener('media-command', listener);
  },
});
