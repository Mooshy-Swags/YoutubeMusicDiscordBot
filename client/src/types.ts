export interface Song {
  song_id: string | null;
  song_name: string;
  song_artist: string;
  song_duration: number | null;
  song_cover: string | null;
  song_album?: string | null;
  requester_id?: number | null;
  requester_name?: string | null;
}

export interface QueueItem extends Song {
  number: number;
  index: number;
  current: boolean;
  requester_id: number | null;
  requester_name: string | null;
}

export interface CurrentSong extends Song {
  number: number;
  requester_id: number | null;
  requester_name: string | null;
}

export interface CurrentInfo {
  song: CurrentSong | null;
  elapsed: number;
  duration: number | null;
  progress: number;
}

export interface LyricWord {
  text: string;
  start: number;
  end: number;
}

export interface LyricsLine {
  time: number;
  text: string;
  romaji: string | null;
  translation?: string | null;
  words?: LyricWord[];
}

export type LyricsStatus =
  | 'off'
  | 'loading'
  | 'ready'
  | 'instrumental'
  | 'unavailable'
  | 'error';

export interface LyricsState {
  enabled: boolean;
  status: LyricsStatus;
  offset?: number;
  lines: LyricsLine[];
}

export interface PromptOption {
  song_id: string | null;
  song_name: string;
  song_artist: string;
  song_duration: number | null;
  song_cover: string | null;
  song_album?: string | null;
}

export interface Prompt {
  id: string;
  kind: 'search' | 'geo' | 'replacement';
  query: string;
  options: PromptOption[];
  requester_id: number | null;
  source: string;
  created_at: number;
  expires_at: number;
  auto_pick: boolean;
}

export interface BatchFailure {
  song_id: string | null;
  song_name: string;
  code: string | null;
  geo: boolean;
}

export interface DownloadBatch {
  id: number;
  title: string;
  cover: string | null;
  total: number;
  done: number;
  failed: number;
  active: boolean;
  latest: { song: Song; number: number | null } | null;
  failures: BatchFailure[];
}

export interface VoiceInfo {
  id: number;
  name: string;
  guild_id: number;
  guild_name: string;
}

export interface State {
  status: 'playing' | 'paused' | 'idle';
  voice: VoiceInfo | null;
  current: CurrentInfo;
  queue: {
    items: QueueItem[];
    current_index: number;
    songs_played: number;
    page_size: number;
    total: number;
  };
  loop_mode: 0 | 1 | 2;
  lyrics_enabled: boolean;
  lyrics: LyricsState;
  downloads: {
    pending: number;
    batches: DownloadBatch[];
  };
  prompts: Prompt[];
  user: {
    id: number | null;
    display_name: string | null;
    kind?: string;
  } | null;
}

export type LoopMode = 0 | 1 | 2;

export interface Notice {
  id: number;
  message: string;
  level: 'info' | 'error' | 'success';
}
