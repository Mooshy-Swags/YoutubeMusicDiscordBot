import type { Notice } from '../types';

interface Props {
  notices: Notice[];
  onDismiss: (id: number) => void;
}

export function Toasts({ notices, onDismiss }: Props) {
  if (notices.length === 0) return null;
  return (
    <div className="toasts" aria-live="polite" aria-atomic="false">
      {notices.map((notice) => (
        <div key={notice.id} className={`toast toast-${notice.level}`} role="status">
          <span>{notice.message}</span>
          <button
            type="button"
            className="toast-close"
            onClick={() => onDismiss(notice.id)}
            aria-label="Dismiss notification"
          >
            ✕
          </button>
        </div>
      ))}
    </div>
  );
}
