const Player = require('mpris-service');

class MprisMedia {
  constructor(callbacks = {}) {
    this.player = null;
    this.state = null;
    this.receivedAt = Date.now();
    this.lastMetadataKey = null;
    this.currentTrackId = null;
    this.pendingLoopStatus = null;
    this.pendingLoopTimer = null;
    this.onCommand = callbacks.onCommand || (() => {});
    this.onRaise = callbacks.onRaise || (() => {});
    this.onQuit = callbacks.onQuit || (() => {});
  }

  init() {
    try {
      const player = Player({
        name: 'discordmusicremote',
        identity: 'Discord Music Remote',
        supportedUriSchemes: [],
        supportedMimeTypes: [],
        desktopEntry: 'discord-music-remote',
      });
      this.player = player;
      player.playbackStatus = 'Stopped';
      player.loopStatus = 'None';
      player.rate = 1.0;
      player.shuffle = false;
      player.canControl = false;
      player.canPlay = false;
      player.canPause = false;
      player.canGoNext = false;
      player.canGoPrevious = false;
      player.canSeek = false;
      this.currentTrackId = player.objectPath('track/none');
      player.metadata = { 'mpris:trackid': this.currentTrackId };
      player.getPosition = () => this.getPositionUs();

      const send = (action, value) => {
        const command = typeof value === 'number' ? { action, value } : { action };
        this.onCommand(command);
      };
      player.on('playpause', () => send('playpause'));
      player.on('play', () => send('play'));
      player.on('pause', () => send('pause'));
      player.on('stop', () => send('stop'));
      player.on('next', () => send('next'));
      player.on('previous', () => send('previous'));
      player.on('seek', (offset) => send('seek', Number(offset) / 1e6));
      player.on('position', (event) => {
        if (!event || typeof event.position !== 'number') return;
        if (event.trackId && this.currentTrackId && event.trackId !== this.currentTrackId) return;
        send('setPosition', event.position / 1e6);
      });
      player.on('loopStatus', (loopStatus) => {
        // Remember the externally requested value so a stale state push
        // arriving before the bot confirms doesn't revert the loop button.
        this.pendingLoopStatus = loopStatus;
        if (this.pendingLoopTimer) clearTimeout(this.pendingLoopTimer);
        this.pendingLoopTimer = setTimeout(() => {
          this.pendingLoopTimer = null;
          this.pendingLoopStatus = null;
          if (this.player && this.state) {
            const mode = this.state.loop_mode;
            this.player.loopStatus =
              mode === 1 ? 'Playlist' : mode === 2 ? 'Track' : 'None';
          }
        }, 2500);
        const mode = loopStatus === 'Track' ? 2 : loopStatus === 'Playlist' ? 1 : 0;
        send('setLoop', mode);
      });
      player.on('raise', () => this.onRaise());
      player.on('quit', () => this.onQuit());
      player.on('error', (err) => console.error('[mpris] error:', err));
    } catch (err) {
      console.error('[mpris] failed to initialize:', err);
      this.player = null;
    }
  }

  updateState(state) {
    const next = state || null;
    const previous = this.state;
    const resetClock =
      !previous ||
      !next ||
      previous.status !== next.status ||
      previous.song_id !== next.song_id ||
      previous.elapsed !== next.elapsed;
    this.state = next;
    if (resetClock) this.receivedAt = Date.now();
    const player = this.player;
    if (!player) return;

    const inCall = Boolean(state && state.inCall);
    const hasSong = Boolean(inCall && state.title);
    let playbackStatus = 'Stopped';
    if (hasSong) {
      if (state.status === 'playing') playbackStatus = 'Playing';
      else if (state.status === 'paused') playbackStatus = 'Paused';
    }
    player.playbackStatus = playbackStatus;
    player.canControl = inCall;
    player.canPlay = inCall;
    player.canPause = inCall;
    player.canGoNext = inCall;
    player.canGoPrevious = inCall;
    player.canSeek = inCall && hasSong;
    const desiredLoop =
      state && state.loop_mode === 1 ? 'Playlist' :
      state && state.loop_mode === 2 ? 'Track' : 'None';
    if (this.pendingLoopStatus) {
      if (desiredLoop === this.pendingLoopStatus) {
        if (this.pendingLoopTimer) clearTimeout(this.pendingLoopTimer);
        this.pendingLoopTimer = null;
        this.pendingLoopStatus = null;
        player.loopStatus = desiredLoop;
      }
      // Otherwise wait briefly for the bot's state to catch up.
    } else {
      player.loopStatus = desiredLoop;
    }

    if (hasSong) {
      const safeId = String(state.song_id || 'track').replace(/[^A-Za-z0-9_]/g, '_');
      const trackId = player.objectPath(`track/${safeId}`);
      const metadata = {
        'mpris:trackid': trackId,
        'xesam:title': String(state.title),
        'xesam:artist': [String(state.artist || 'Unknown artist')],
      };
      if (state.album) metadata['xesam:album'] = String(state.album);
      if (typeof state.duration === 'number' && state.duration > 0) {
        metadata['mpris:length'] = Math.round(state.duration * 1e6);
      }
      if (state.cover) metadata['mpris:artUrl'] = String(state.cover);
      if (state.song_id) {
        metadata['xesam:url'] = `https://www.youtube.com/watch?v=${encodeURIComponent(String(state.song_id))}`;
      }
      const key = JSON.stringify(metadata);
      this.currentTrackId = trackId;
      if (key !== this.lastMetadataKey) {
        this.lastMetadataKey = key;
        player.metadata = metadata;
      }
    } else {
      const emptyTrackId = player.objectPath('track/none');
      this.currentTrackId = emptyTrackId;
      if (this.lastMetadataKey !== null) {
        this.lastMetadataKey = null;
        player.metadata = { 'mpris:trackid': emptyTrackId };
      }
    }
  }

  getPositionUs() {
    const state = this.state;
    if (!state) return 0;
    const elapsed = Number(state.elapsed) || 0;
    if (state.status !== 'playing') {
      return Math.max(0, Math.round(elapsed * 1e6));
    }
    const extra = (Date.now() - this.receivedAt) / 1000;
    let position = elapsed + extra;
    if (typeof state.duration === 'number' && state.duration > 0) {
      position = Math.min(position, state.duration);
    }
    return Math.max(0, Math.round(position * 1e6));
  }

  destroy() {
    if (this.pendingLoopTimer) {
      clearTimeout(this.pendingLoopTimer);
      this.pendingLoopTimer = null;
    }
    if (!this.player) return;
    try {
      this.player.playbackStatus = 'Stopped';
    } catch {
      // ignore shutdown errors
    }
    this.player = null;
  }
}

module.exports = { MprisMedia };
