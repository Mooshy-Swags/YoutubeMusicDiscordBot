import { useEffect, useState } from 'react';

/**
 * Re-render at a steady interval so playback time can be interpolated locally
 * between server state pushes. Pauses while the tab/window is hidden.
 */
export function useLiveClock(active: boolean, intervalMs = 150): number {
  const [now, setNow] = useState(() => performance.now());
  const [visible, setVisible] = useState(() =>
    typeof document === 'undefined' ? true : !document.hidden,
  );

  useEffect(() => {
    const onVisibility = () => setVisible(!document.hidden);
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, []);

  useEffect(() => {
    if (!active || !visible) {
      setNow(performance.now());
      return;
    }
    setNow(performance.now());
    const id = window.setInterval(() => setNow(performance.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [active, visible, intervalMs]);
  return now;
}
