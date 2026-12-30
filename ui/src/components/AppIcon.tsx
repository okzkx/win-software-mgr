import React, { useEffect, useState } from 'react';
import type { WinAtlasTransport } from '../transport/types';
import { getCachedAppIcon, subscribeAppIcon } from '../utils/iconCache';

interface AppIconProps {
  transport: WinAtlasTransport;
  revision: number;
  appId: string;
  name: string;
  accentHex: string;
  size?: number;
}

function getFallbackGlyph(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return '?';
  for (const ch of trimmed) {
    if (/[\p{L}\p{N}]/u.test(ch)) {
      return ch.toUpperCase();
    }
  }
  return trimmed[0]?.toUpperCase() ?? '?';
}

/**
 * 通用应用图标组件：
 * - 优先通过批量图标缓存展示真实 Windows 程序/商店/工程图标；
 * - 未找到图标或加载中时展示以功能色柔和染底的圆角首字母徽章，避免出现破图或千篇一律的空白方块。
 */
export const AppIcon: React.FC<AppIconProps> = React.memo(({
  transport,
  revision,
  appId,
  name,
  accentHex,
  size = 24,
}) => {
  const initialCached = getCachedAppIcon(transport, revision, appId);
  const [src, setSrc] = useState<string | null | undefined>(initialCached);
  const [imgFailed, setImgFailed] = useState(false);
  const [animateReveal, setAnimateReveal] = useState(initialCached === undefined);

  useEffect(() => {
    setImgFailed(false);
    const cached = getCachedAppIcon(transport, revision, appId);
    setSrc(cached);
    setAnimateReveal(cached === undefined);
    return subscribeAppIcon(transport, revision, appId, () => {
      setSrc(getCachedAppIcon(transport, revision, appId));
    });
  }, [transport, revision, appId]);

  const showImg = typeof src === 'string' && src.length > 0 && !imgFailed;
  const radius = size >= 30 ? 8 : 6;
  const fontSize = Math.max(10, Math.round(size * 0.46));

  return (
    <span
      className={`wa-app-icon ${showImg ? 'has-img' : 'is-fallback'}`}
      style={{
        width: size,
        height: size,
        borderRadius: radius,
        fontSize,
        color: accentHex,
        background: showImg
          ? 'transparent'
          : `color-mix(in srgb, ${accentHex} 14%, var(--bg-surface))`,
        borderColor: showImg
          ? 'transparent'
          : `color-mix(in srgb, ${accentHex} 28%, var(--border-subtle))`,
      }}
      aria-hidden="true"
    >
      {showImg ? (
        <img
          src={src}
          width={size}
          height={size}
          alt=""
          decoding="async"
          className={`wa-app-icon-img ${animateReveal ? 'is-reveal' : ''}`}
          draggable={false}
          onError={() => setImgFailed(true)}
        />
      ) : (
        <span>{getFallbackGlyph(name)}</span>
      )}
    </span>
  );
});
