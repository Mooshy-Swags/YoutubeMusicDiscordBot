const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('desktopMedia', {
  isDesktop: true,
  defaultServerUrl: process.env.DISCORD_MUSIC_SERVER || '',
  sendState: (state) => ipcRenderer.send('media-state', state),
  onCommand: (callback) => {
    const listener = (_event, command) => callback(command);
    ipcRenderer.on('media-command', listener);
    return () => ipcRenderer.removeListener('media-command', listener);
  },
});
