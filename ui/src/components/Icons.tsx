import React from 'react';

interface IconProps {
  size?: number;
  className?: string;
}

const base = (size: number, className?: string) => ({
  width: size,
  height: size,
  viewBox: '0 0 16 16',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 1.5,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  className,
  'aria-hidden': true as const,
});

export const IconAppLogo: React.FC<IconProps> = ({ size = 20, className }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 128 128"
    fill="none"
    className={className}
    aria-hidden="true"
  >
    <defs>
      <linearGradient id="waLogoBg" x1="8" y1="8" x2="120" y2="120" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#1e5f9c" />
        <stop offset="100%" stopColor="#11365c" />
      </linearGradient>
    </defs>
    <rect
      x="6"
      y="6"
      width="116"
      height="116"
      rx="28"
      fill="url(#waLogoBg)"
      stroke="#f8f4d8"
      strokeOpacity="0.88"
      strokeWidth="4"
    />
    <rect x="56" y="83" width="16" height="14" rx="2" fill="#e5dfc6" />
    <rect x="38" y="95" width="52" height="9" rx="4.5" fill="#fcfcf3" />
    <rect x="21" y="23" width="86" height="63" rx="11" fill="#fcfcf3" />
    <rect x="28" y="30" width="72" height="49" rx="6" fill="#133b63" />
    <rect x="34" y="36" width="28" height="37" rx="4.5" fill="#f8f4d8" />
    <rect x="66" y="36" width="28" height="16.5" rx="4" fill="#34d399" />
    <rect x="66" y="56.5" width="28" height="16.5" rx="4" fill="#f5b841" />
  </svg>
);

export const IconSidebar: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.8" />
    <line x1="6" y1="2.5" x2="6" y2="13.5" />
  </svg>
);

export const IconInspector: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.8" />
    <line x1="10" y1="2.5" x2="10" y2="13.5" />
  </svg>
);

export const IconOverview: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <rect x="2" y="2" width="5" height="5" rx="1.2" />
    <rect x="9" y="2" width="5" height="5" rx="1.2" />
    <rect x="2" y="9" width="5" height="5" rx="1.2" />
    <rect x="9" y="9" width="5" height="5" rx="1.2" />
  </svg>
);

export const IconApps: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <path d="M8 2L13.5 5v6L8 14l-5.5-3V5L8 2z" />
    <path d="M2.5 5L8 8l5.5-3" />
    <line x1="8" y1="8" x2="8" y2="14" />
  </svg>
);

export const IconFolder: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3l1.3 1.5h5.3A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2z" />
  </svg>
);

export const IconTable: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
    <line x1="2" y1="6" x2="14" y2="6" />
    <line x1="2" y1="9.8" x2="14" y2="9.8" />
    <line x1="6.5" y1="6" x2="6.5" y2="13.5" />
  </svg>
);

export const IconTree: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <rect x="2" y="2" width="4" height="3.2" rx="0.8" />
    <rect x="9.5" y="6.4" width="4.5" height="3.2" rx="0.8" />
    <rect x="9.5" y="11" width="4.5" height="3.2" rx="0.8" />
    <path d="M4 5.2V12.6h5.5M4 8h5.5" />
  </svg>
);

export const IconGit: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <circle cx="4.5" cy="3.5" r="1.5" />
    <circle cx="4.5" cy="12.5" r="1.5" />
    <circle cx="11.5" cy="6" r="1.5" />
    <path d="M4.5 5v6M4.5 11c0-2.5 7-1.5 7-3.5" />
  </svg>
);

export const IconSearch: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <circle cx="7.2" cy="7.2" r="4.5" />
    <line x1="10.7" y1="10.7" x2="13.8" y2="13.8" />
  </svg>
);

export const IconRefresh: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <path d="M13.2 8a5.2 5.2 0 1 1-1.4-3.6" />
    <polyline points="13.5 2.5 13.5 5.6 10.4 5.6" />
  </svg>
);

export const IconSettings: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <circle cx="8" cy="8" r="2.3" />
    <path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1" />
  </svg>
);

export const IconShield: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <path d="M8 1.8l5 2v4c0 3.2-2.1 5.4-5 6.4-2.9-1-5-3.2-5-6.4v-4l5-2z" />
  </svg>
);

export const IconTrash: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <polyline points="2.5 4.2 13.5 4.2" />
    <path d="M5.5 4.2V2.8a.8.8 0 0 1 .8-.8h3.4a.8.8 0 0 1 .8.8v1.4" />
    <path d="M4 4.2l.7 9a1 1 0 0 0 1 .9h4.6a1 1 0 0 0 1-.9l.7-9" />
  </svg>
);

export const IconClose: React.FC<IconProps> = ({ size = 14, className }) => (
  <svg {...base(size, className)}>
    <line x1="3.5" y1="3.5" x2="12.5" y2="12.5" />
    <line x1="12.5" y1="3.5" x2="3.5" y2="12.5" />
  </svg>
);

export const IconWinMinimize: React.FC<IconProps> = ({ size = 12, className }) => (
  <svg width={size} height={size} viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.15" className={className} aria-hidden="true">
    <line x1="2" y1="6" x2="10" y2="6" />
  </svg>
);

export const IconWinMaximize: React.FC<IconProps> = ({ size = 12, className }) => (
  <svg width={size} height={size} viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.15" className={className} aria-hidden="true">
    <rect x="2" y="2" width="8" height="8" rx="0.6" />
  </svg>
);

export const IconWinRestore: React.FC<IconProps> = ({ size = 12, className }) => (
  <svg width={size} height={size} viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.15" className={className} aria-hidden="true">
    <rect x="2" y="3.5" width="6.5" height="6.5" rx="0.5" />
    <path d="M3.8 3.5V2h6.2v6.2H8.5" />
  </svg>
);

export const IconWinClose: React.FC<IconProps> = ({ size = 12, className }) => (
  <svg width={size} height={size} viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.15" className={className} aria-hidden="true">
    <line x1="2.3" y1="2.3" x2="9.7" y2="9.7" />
    <line x1="9.7" y1="2.3" x2="2.3" y2="9.7" />
  </svg>
);
