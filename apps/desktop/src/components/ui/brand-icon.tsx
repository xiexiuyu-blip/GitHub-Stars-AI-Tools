import { useId } from 'react';

type BrandIconProps = {
  className?: string;
  markClassName?: string;
  title?: string;
  /** brand：蓝底多色「灵狐仰星」标志；default：同系高清渐变圆角标志。 */
  tone?: 'default' | 'brand';
};

export function BrandIcon({ className = '', markClassName = '', title }: BrandIconProps) {
  const uid = useId().replace(/:/g, '');
  const bgId = `fsl-bg-${uid}`;
  const starId = `fsl-star-${uid}`;

  return (
    <span
      className={`app-brand-icon inline-flex shrink-0 items-center justify-center overflow-hidden ${className}`}
      title={title}
      aria-hidden={title ? undefined : true}
      role={title ? 'img' : undefined}
    >
      <svg
        viewBox="0 0 100 100"
        className={`block size-full ${markClassName}`}
        aria-hidden="true"
      >
        <defs>
          <linearGradient id={bgId} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#173EB5" />
            <stop offset="55%" stopColor="#255BE0" />
            <stop offset="100%" stopColor="#3B82F6" />
          </linearGradient>
          <linearGradient id={starId} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#FFE082" />
            <stop offset="100%" stopColor="#F59E0B" />
          </linearGradient>
        </defs>
        <rect x="0" y="0" width="100" height="100" rx="24" fill={`url(#${bgId})`} />
        <rect x="1.2" y="1.2" width="97.6" height="97.6" rx="22.8" fill="none" stroke="rgba(255,255,255,0.28)" strokeWidth="2.2" />
        <path d="M22 36 L37 48 L50 41 L63 48 L78 36 L71 72 L50 82 L29 72 Z" fill="#FFFFFF" />
        <path d="M50 41 L63 48 L78 36 L71 72 L50 82 Z" fill="#DCE8FF" opacity="0.88" />
        <path d="M29 72 L50 57 L71 72 L50 82 Z" fill="#BBD3FF" opacity="0.52" />
        <path d="M46 70 L54 70 L50 75 Z" fill="#173EB5" />
        <path d="M69 14 L72.4 23.8 L82 27.2 L72.4 30.6 L69 40.4 L65.6 30.6 L56 27.2 L65.6 23.8 Z" fill={`url(#${starId})`} />
      </svg>
    </span>
  );
}
