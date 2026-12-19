export {};

declare global {
  interface Window {
    desktopMedia?: {
      isDesktop: true;
      defaultServerUrl: string;
      sendState: (state: unknown) => void;
      onCommand: (callback: (command: { action: string; value?: number }) => void) => () => void;
    };
  }
}
