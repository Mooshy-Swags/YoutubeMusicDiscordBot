import { useEffect, useState } from 'react';

/**
 * Re-render at a steady interval so playback time can be interpolated locally
 * between server state pushes.
 */
export function useLiveClock(active: boolean, intervalMs = 150): number {
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    if (!active) {
      setNow(performance.now());
      return;
    }
    setNow(performance.now());
    const id = window.setInterval(() => setNow(performance.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [active, intervalMs]);
  return now;
}
