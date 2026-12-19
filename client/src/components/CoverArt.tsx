import { useEffect, useState } from 'react';
import { MusicIcon } from './Icons';

interface Props {
  src: string | null | undefined;
  alt?: string;
  className?: string;
  size?: 'sm' | 'md' | 'lg' | 'xl' | 'fill';
}

export function CoverArt({ src, alt = '', className = '', size }: Props) {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [src]);

  const classes = [
    'cover-art',
    size ? `cover-${size}` : '',
    !src || failed ? 'cover-placeholder' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  if (!src || failed) {
    return (
      <div className={classes} role={alt ? 'img' : undefined} aria-label={alt || undefined}>
        <MusicIcon size={size === 'sm' ? 18 : 32} />
      </div>
    );
  }

  return (
    <img
      className={classes}
      src={src}
      alt={alt}
      loading="lazy"
      decoding="async"
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
    />
  );
}
