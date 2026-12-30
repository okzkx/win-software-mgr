import React from 'react';
import type { HostKind } from '../host/types';
import type { ThemeId } from '../types';

interface StatusBarProps {
  notice: string;
  hostKind: HostKind;
  theme: ThemeId;
  uiZoom: number;
  canZoomUi: boolean;
  onOpenAppearanceSettings: () => void;
  onOpenShortcuts: () => void;
}

const THEME_LABELS: Record<ThemeId, string> = {
  light: '暖纸浅色',
  dark: '深色模式',
  clean_white: '浅白模式',
};

const HOST_LABELS: Record<HostKind, string> = {
  tauri: 'Tauri 桌面宿主',
  mcp: 'MCP 内嵌宿主',
  browser: '浏览器预览',
};

export const StatusBar: React.FC<StatusBarProps> = ({
  notice,
  hostKind,
  theme,
  uiZoom,
  canZoomUi,
  onOpenAppearanceSettings,
  onOpenShortcuts,
}) => {
  const zoomPct = Math.round(uiZoom * 100);
  const showZoomPill = canZoomUi && zoomPct !== 100;

  return (
    <footer className="wa-statusbar" role="status">
      <div className="wa-status-left">
        <span className="wa-status-text" title={notice}>
          {notice}
        </span>
      </div>
      <div className="wa-status-right">
        {showZoomPill && (
          <button
            type="button"
            className="wa-status-link is-zoom"
            onClick={onOpenAppearanceSettings}
            title="点击打开外观与显示设置调整缩放"
          >
            缩放: {zoomPct}%
          </button>
        )}
        <button
          type="button"
          className="wa-status-link"
          onClick={onOpenAppearanceSettings}
          title="打开设置中心"
        >
          {THEME_LABELS[theme]}
        </button>
        <span className="wa-hide-sm" style={{ color: 'var(--fg-muted)' }}>
          {HOST_LABELS[hostKind]}
        </span>
        <button
          type="button"
          className="wa-status-link wa-hide-sm"
          onClick={onOpenShortcuts}
          title="查看快捷键速查表 (Ctrl+/)"
        >
          快捷键 Ctrl+/
        </button>
      </div>
    </footer>
  );
};
