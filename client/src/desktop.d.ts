export {};

declare global {
  interface Window {
    desktopMedia?: {
      isDesktop: true;
      defaultServerUrl: string;
      sendState: (state: unknown) => void;
      syncLyrics?: (payload: {
        title: string;
        artist: string;
        offset: number;
        lines: { time: number; text: string }[];
      }) => void;
      onCommand: (callback: (command: { action: string; value?: number }) => void) => () => void;
    };
  }
}
