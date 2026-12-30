import React, { useLayoutEffect, useRef, useState } from 'react';
import type { ActiveViewId } from '../types';
import {
  IconAppLogo,
  IconApps,
  IconFolder,
  IconGit,
  IconInspector,
  IconOverview,
  IconRefresh,
  IconSearch,
  IconSettings,
  IconSidebar,
  IconTable,
  IconTree,
  IconWinClose,
  IconWinMaximize,
  IconWinMinimize,
  IconWinRestore,
} from './Icons';

interface TopBarProps {
  activeView: ActiveViewId;
  sidebarCollapsed: boolean;
  inspectorVisible: boolean;
  isScanning: boolean;
  settingsOpen: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  showWindowControls: boolean;
  windowMaximized: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onToggleSidebar: () => void;
  onToggleInspector: () => void;
  onSelectView: (view: ActiveViewId) => void;
  onStartScan: () => void;
  onOpenPalette: () => void;
  onToggleSettings: () => void;
  onMinimizeWindow: () => void;
  onToggleMaximizeWindow: () => void;
  onCloseWindow: () => void;
}

const VIEW_TABS: Array<{ id: ActiveViewId; label: string; icon: React.ReactNode }> = [
  { id: 'overview', label: '总览', icon: <IconOverview size={13} /> },
  { id: 'apps', label: '应用', icon: <IconApps size={13} /> },
  { id: 'non_app', label: '非应用', icon: <IconFolder size={13} /> },
  { id: 'files', label: '归属表', icon: <IconTable size={13} /> },
  { id: 'tree', label: '目录树', icon: <IconTree size={13} /> },
  { id: 'git', label: '清册', icon: <IconGit size={13} /> },
];

export const TopBar: React.FC<TopBarProps> = ({
  activeView,
  sidebarCollapsed,
  inspectorVisible,
  isScanning,
  settingsOpen,
  canGoBack,
  canGoForward,
  showWindowControls,
  windowMaximized,
  onGoBack,
  onGoForward,
  onToggleSidebar,
  onToggleInspector,
  onSelectView,
  onStartScan,
  onOpenPalette,
  onToggleSettings,
  onMinimizeWindow,
  onToggleMaximizeWindow,
  onCloseWindow,
}) => {
  const dragOff = showWindowControls ? 'false' : undefined;
  const railRef = useRef<HTMLDivElement>(null);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const hasMeasuredRef = useRef(false);
  const [indicator, setIndicator] = useState<{ left: number; width: number; animated: boolean }>({
    left: 0,
    width: 0,
    animated: false,
  });

  useLayoutEffect(() => {
    const updateIndicator = (allowAnimate: boolean) => {
      const btn = tabRefs.current[activeView];
      if (!btn || btn.offsetWidth <= 0) {
        return;
      }
      setIndicator({
        left: btn.offsetLeft,
        width: btn.offsetWidth,
        animated: allowAnimate && hasMeasuredRef.current,
      });
      hasMeasuredRef.current = true;
    };

    updateIndicator(true);

    const rail = railRef.current;
    if (!rail || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => updateIndicator(false));
    ro.observe(rail);
    return () => ro.disconnect();
  }, [activeView]);

  return (
    <header
      className={`wa-topbar ${showWindowControls ? 'has-win-controls' : ''}`}
      data-tauri-drag-region={showWindowControls ? 'deep' : undefined}
    >
      <div className="wa-topbar-left">
        <button
          type="button"
          className={`wa-icon-btn ${!sidebarCollapsed ? 'is-active' : ''}`}
          onClick={onToggleSidebar}
          title={sidebarCollapsed ? '展开左侧导航栏 (Ctrl+B)' : '收起左侧导航栏 (Ctrl+B)'}
          aria-label="切换左侧导航栏"
        >
          <IconSidebar size={14} />
        </button>

        <div className="wa-hide-sm" style={{ display: 'inline-flex', gap: 2 }} data-tauri-drag-region={dragOff}>
          <button
            type="button"
            className="wa-icon-btn"
            disabled={!canGoBack}
            onClick={onGoBack}
            title="后退 (Alt+←)"
            aria-label="后退"
          >
            ←
          </button>
          <button
            type="button"
            className="wa-icon-btn"
            disabled={!canGoForward}
            onClick={onGoForward}
            title="前进 (Alt+→)"
            aria-label="前进"
          >
            →
          </button>
        </div>

        <span className="wa-brand">
          <span className="wa-brand-mark">
            <IconAppLogo size={20} />
          </span>
          <span>电脑应用管理</span>
          <span className="wa-brand-sub">WinAtlas</span>
        </span>
      </div>

      <nav className="wa-topbar-center" aria-label="主视图切换">
        <div
          ref={railRef}
          className={`wa-topic-tabs ${indicator.width > 0 ? 'has-indicator' : ''}`}
          role="tablist"
          data-tauri-drag-region={dragOff}
        >
          {indicator.width > 0 && (
            <span
              className={`wa-tab-indicator ${indicator.animated ? 'is-animated' : ''}`}
              aria-hidden="true"
              style={{
                transform: `translateX(${indicator.left}px)`,
                width: indicator.width,
              }}
            />
          )}
          {VIEW_TABS.map((tab) => (
            <button
              key={tab.id}
              ref={(el) => {
                tabRefs.current[tab.id] = el;
              }}
              type="button"
              role="tab"
              aria-selected={activeView === tab.id}
              className={`wa-topic-tab ${activeView === tab.id ? 'is-active' : ''}`}
              onClick={() => onSelectView(tab.id)}
            >
              {tab.icon}
              <span>{tab.label}</span>
            </button>
          ))}
        </div>
      </nav>

      <div className="wa-topbar-right" data-tauri-drag-region={dragOff}>
        <button
          type="button"
          className="wa-btn wa-btn-subtle"
          onClick={onOpenPalette}
          title="全局检索与快捷命令 (Ctrl+K)"
          aria-label="全局检索"
        >
          <IconSearch size={12} />
          <span className="wa-hide-sm">检索</span>
          <span className="wa-kbd wa-hide-md">Ctrl+K</span>
        </button>

        <button
          type="button"
          className={`wa-btn ${isScanning ? 'is-scanning' : ''}`}
          onClick={onStartScan}
          disabled={isScanning}
          title="重新扫描本机应用与全盘归属 (Ctrl+R)"
        >
          <IconRefresh size={12} />
          <span className="wa-hide-xs">{isScanning ? '扫描中…' : '重新扫描'}</span>
        </button>

        <button
          type="button"
          className={`wa-icon-btn ${inspectorVisible ? 'is-active' : ''}`}
          onClick={onToggleInspector}
          title={inspectorVisible ? '隐藏右侧检视器' : '展开右侧检视器'}
          aria-label="切换右侧检视器"
        >
          <IconInspector size={14} />
        </button>

        <button
          type="button"
          className={`wa-btn wa-btn-subtle ${settingsOpen ? 'is-active' : ''}`}
          onClick={onToggleSettings}
          title="设置中心（主题、缩放、扫描与集成 · Ctrl+,）"
          aria-label="设置中心"
          aria-expanded={settingsOpen}
        >
          <IconSettings size={13} />
          <span className="wa-hide-sm">设置</span>
        </button>
      </div>

      {showWindowControls && (
        <div
          className="wa-win-controls"
          role="group"
          aria-label="窗口控制"
          data-tauri-drag-region="false"
        >
          <button
            type="button"
            className="wa-win-btn"
            onClick={onMinimizeWindow}
            title="最小化"
            aria-label="最小化窗口"
          >
            <IconWinMinimize size={12} />
          </button>
          <button
            type="button"
            className="wa-win-btn"
            onClick={onToggleMaximizeWindow}
            title={windowMaximized ? '向下还原' : '最大化'}
            aria-label={windowMaximized ? '向下还原窗口' : '最大化窗口'}
          >
            {windowMaximized ? <IconWinRestore size={12} /> : <IconWinMaximize size={12} />}
          </button>
          <button
            type="button"
            className="wa-win-btn is-close"
            onClick={onCloseWindow}
            title="关闭"
            aria-label="关闭窗口"
          >
            <IconWinClose size={12} />
          </button>
        </div>
      )}
    </header>
  );
};
