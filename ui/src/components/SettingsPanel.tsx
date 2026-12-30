import React, { useEffect, useRef, useState } from 'react';
import type { HostBridge } from '../host/types';
import type {
  ActiveViewId,
  AppPreferences,
  GitCatalogStateDto,
  ScanScopeConfig,
  ThemeId,
} from '../types';
import { clampZoom } from '../utils/format';
import { usePresence } from '../utils/presence';
import { copyTextSafely } from './ContextMenu';
import { IconClose } from './Icons';

export type SettingsTabId = 'appearance' | 'layout' | 'scan' | 'host';

interface SettingsPanelProps {
  open: boolean;
  initialTab?: SettingsTabId;
  appVersion: string;
  prefsDir: string;
  mcpConfigSnippet: string;
  preferences: AppPreferences;
  catalogState: GitCatalogStateDto | null;
  hostBridge: HostBridge;
  onClose: () => void;
  onUpdatePreferences: (patch: Partial<AppPreferences>) => void;
  onUpdateScopeConfig: (config: ScanScopeConfig) => void;
  onOpenCatalogFolder: () => void;
  onOpenShortcuts: () => void;
  onNotify: (msg: string) => void;
}

const ZOOM_PRESETS = [0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5];

const THEME_CARDS: Array<{
  id: ThemeId;
  name: string;
  desc: string;
  canvas: string;
  surface: string;
  accent: string;
}> = [
  {
    id: 'light',
    name: '暖纸浅色',
    desc: '暖米画布配象牙白浮卡',
    canvas: '#f8f4d8',
    surface: '#fcfcf3',
    accent: '#1b568e',
  },
  {
    id: 'dark',
    name: '深色模式',
    desc: '低眩光炭黑工作台',
    canvas: '#121418',
    surface: '#1d2129',
    accent: '#6ea0ff',
  },
  {
    id: 'clean_white',
    name: '浅白模式',
    desc: '清爽浅白配纯白浮卡',
    canvas: '#f8f9fb',
    surface: '#ffffff',
    accent: '#1f5fa6',
  },
];

export const SettingsPanel: React.FC<SettingsPanelProps> = ({
  open,
  initialTab = 'appearance',
  appVersion,
  prefsDir,
  mcpConfigSnippet,
  preferences,
  catalogState,
  hostBridge,
  onClose,
  onUpdatePreferences,
  onUpdateScopeConfig,
  onOpenCatalogFolder,
  onOpenShortcuts,
  onNotify,
}) => {
  const [activeTab, setActiveTab] = useState<SettingsTabId>(initialTab);
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<number | null>(null);
  const { mounted, dataState } = usePresence(open, 160);

  useEffect(() => {
    if (open && initialTab) {
      setActiveTab(initialTab);
    }
  }, [open, initialTab]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
    };
  }, []);

  if (!mounted) return null;

  const zoomPct = Math.round(preferences.uiZoom * 100);
  const scope = catalogState?.scopeConfig;

  const handleCopySnippet = async () => {
    const ok = await copyTextSafely(mcpConfigSnippet);
    if (ok) {
      setCopied(true);
      onNotify('已复制 MCP 接入配置片段到剪贴板');
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = window.setTimeout(() => setCopied(false), 1400);
    } else {
      onNotify('复制失败，请手动选中下方代码块复制');
    }
  };

  return (
    <div
      className="wa-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="设置中心"
      aria-hidden={dataState === 'exit' || undefined}
      data-state={dataState}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="wa-settings-modal" data-state={dataState}>
        <div className="wa-modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span style={{ fontWeight: 700, fontSize: 14 }}>设置中心</span>
            <span className="wa-badge is-info">电脑应用管理 · WinAtlas v{appVersion}</span>
          </div>
          <button
            type="button"
            className="wa-icon-btn"
            onClick={onClose}
            aria-label="关闭设置中心"
          >
            <IconClose size={14} />
          </button>
        </div>

        <div className="wa-settings-body">
          <nav className="wa-settings-nav" aria-label="设置分区">
            <div className="wa-nav-heading">通用偏好</div>
            <button
              type="button"
              className={`wa-nav-item ${activeTab === 'appearance' ? 'is-active' : ''}`}
              onClick={() => setActiveTab('appearance')}
            >
              外观与显示
            </button>
            <button
              type="button"
              className={`wa-nav-item ${activeTab === 'layout' ? 'is-active' : ''}`}
              onClick={() => setActiveTab('layout')}
            >
              工作台与布局
            </button>
            <div className="wa-nav-heading" style={{ marginTop: 8 }}>
              引擎与生态
            </div>
            <button
              type="button"
              className={`wa-nav-item ${activeTab === 'scan' ? 'is-active' : ''}`}
              onClick={() => setActiveTab('scan')}
            >
              扫描与清册
            </button>
            <button
              type="button"
              className={`wa-nav-item ${activeTab === 'host' ? 'is-active' : ''}`}
              onClick={() => setActiveTab('host')}
            >
              宿主与 MCP 集成
            </button>
          </nav>

          <div className="wa-settings-content">
            <div key={activeTab} className="wa-settings-pane-enter">
            {activeTab === 'appearance' && (
              <>
                <div className="wa-card">
                  <div className="wa-card-header">
                    <span className="wa-card-title">主题配色</span>
                    {!hostBridge.canToggleTheme && (
                      <span className="wa-badge is-info">由插件宿主自动同步</span>
                    )}
                  </div>
                  {hostBridge.canToggleTheme ? (
                    <div className="wa-theme-grid">
                      {THEME_CARDS.map((card) => {
                        const active = preferences.theme === card.id;
                        return (
                          <button
                            key={card.id}
                            type="button"
                            className={`wa-theme-card ${active ? 'is-active' : ''}`}
                            onClick={() => onUpdatePreferences({ theme: card.id })}
                          >
                            <div
                              className="wa-theme-swatch"
                              style={{ background: card.canvas }}
                            >
                              <div
                                style={{
                                  width: '28%',
                                  borderRadius: 4,
                                  background: card.surface,
                                  opacity: 0.9,
                                }}
                              />
                              <div
                                style={{
                                  flex: 1,
                                  borderRadius: 4,
                                  background: card.surface,
                                  display: 'flex',
                                  flexDirection: 'column',
                                  justifyContent: 'space-between',
                                  padding: 5,
                                }}
                              >
                                <div
                                  style={{
                                    width: '56%',
                                    height: 6,
                                    borderRadius: 3,
                                    background: card.accent,
                                  }}
                                />
                                <div
                                  style={{
                                    width: '80%',
                                    height: 5,
                                    borderRadius: 3,
                                    background: card.canvas,
                                  }}
                                />
                              </div>
                            </div>
                            <div style={{ fontWeight: 600, fontSize: 12.5 }}>{card.name}</div>
                            <div style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                              {card.desc}
                            </div>
                          </button>
                        );
                      })}
                    </div>
                  ) : (
                    <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                      当前运行在 <strong>{hostBridge.hostKind.toUpperCase()} 内嵌宿主</strong>
                      （如 app-platform 或 Antigravity）中，画布、浮卡与文字色板会自动跟随宿主实时切换，无需在子应用内重复调整。
                    </div>
                  )}
                </div>

                <div className="wa-card">
                  <div className="wa-card-header">
                    <span className="wa-card-title">界面原生缩放（WebView2 锐利光栅化）</span>
                    <span className="wa-mono" style={{ fontSize: 16, fontWeight: 700, color: 'var(--accent)' }}>
                      {zoomPct}%
                    </span>
                  </div>
                  {hostBridge.canZoomUi ? (
                    <>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                        <button
                          type="button"
                          className="wa-btn"
                          onClick={() =>
                            onUpdatePreferences({ uiZoom: clampZoom(preferences.uiZoom - 0.1) })
                          }
                        >
                          − 10%
                        </button>
                        <input
                          type="range"
                          min={0.8}
                          max={1.5}
                          step={0.05}
                          value={preferences.uiZoom}
                          aria-label="界面缩放滑块"
                          style={{ flex: 1, accentColor: 'var(--accent)' }}
                          onChange={(e) =>
                            onUpdatePreferences({ uiZoom: clampZoom(Number(e.target.value)) })
                          }
                        />
                        <button
                          type="button"
                          className="wa-btn"
                          onClick={() =>
                            onUpdatePreferences({ uiZoom: clampZoom(preferences.uiZoom + 0.1) })
                          }
                        >
                          + 10%
                        </button>
                        <button
                          type="button"
                          className="wa-btn wa-btn-subtle"
                          onClick={() => onUpdatePreferences({ uiZoom: 1.0 })}
                        >
                          重置 100%
                        </button>
                      </div>
                      <div className="wa-zoom-presets">
                        {ZOOM_PRESETS.map((z) => {
                          const pct = Math.round(z * 100);
                          const active = Math.abs(preferences.uiZoom - z) < 0.005;
                          return (
                            <button
                              key={pct}
                              type="button"
                              className={`wa-btn ${active ? 'wa-btn-active-soft' : ''}`}
                              style={{ justifyContent: 'center' }}
                              onClick={() => onUpdatePreferences({ uiZoom: z })}
                            >
                              {pct}%
                            </button>
                          );
                        })}
                      </div>
                      <div className="wa-card-hint">
                        全局支持 <span className="wa-kbd">Ctrl+=</span> /{' '}
                        <span className="wa-kbd">Ctrl+-</span> /{' '}
                        <span className="wa-kbd">Ctrl+0</span> 及{' '}
                        <span className="wa-kbd">Ctrl+滚轮</span> 实时缩放并自动持久化。
                      </div>
                    </>
                  ) : (
                    <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                      当前内嵌模式下缩放比例由宿主窗口统一接管，确保外层工具栏与内嵌工作区像素密度一致。
                    </div>
                  )}
                </div>
              </>
            )}

            {activeTab === 'layout' && (
              <div className="wa-card">
                <div className="wa-card-header">
                  <span className="wa-card-title">工作台布局与默认行为</span>
                  <button type="button" className="wa-btn wa-btn-sm" onClick={onOpenShortcuts}>
                    查看快捷键速查表
                  </button>
                </div>

                <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <span>启动时自动执行首屏扫描</span>
                  <input
                    type="checkbox"
                    checked={preferences.autoScanOnStart}
                    onChange={(e) => onUpdatePreferences({ autoScanOnStart: e.target.checked })}
                  />
                </label>

                <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <span>默认打开主视图</span>
                  <select
                    className="wa-input"
                    value={preferences.defaultView}
                    onChange={(e) =>
                      onUpdatePreferences({ defaultView: e.target.value as ActiveViewId })
                    }
                  >
                    <option value="overview">总览仪表盘</option>
                    <option value="apps">按功能分类应用</option>
                    <option value="non_app">非应用文件分类</option>
                    <option value="files">全部文件归属表</option>
                    <option value="tree">全盘归属目录树</option>
                    <option value="git">Git 快照与范围</option>
                  </select>
                </label>

                <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <span>左侧导航栏宽度（{Math.round(preferences.sidebarWidth)} px）</span>
                  <input
                    type="range"
                    min={190}
                    max={340}
                    step={4}
                    value={preferences.sidebarWidth}
                    style={{ width: 180, accentColor: 'var(--accent)' }}
                    onChange={(e) =>
                      onUpdatePreferences({ sidebarWidth: Number(e.target.value) })
                    }
                  />
                </label>

                <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <span>右侧检视器宽度（{Math.round(preferences.inspectorWidth)} px）</span>
                  <input
                    type="range"
                    min={300}
                    max={540}
                    step={8}
                    value={preferences.inspectorWidth}
                    style={{ width: 180, accentColor: 'var(--accent)' }}
                    onChange={(e) =>
                      onUpdatePreferences({ inspectorWidth: Number(e.target.value) })
                    }
                  />
                </label>
              </div>
            )}

            {activeTab === 'scan' && (
              <>
                <div className="wa-card">
                  <div className="wa-card-header">
                    <span className="wa-card-title">扫描加速与增量缓存</span>
                    {catalogState && (
                      <span className="wa-badge is-info">
                        {catalogState.fastChannelStatus.recommended_backend}
                      </span>
                    )}
                  </div>
                  {scope ? (
                    <>
                      <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                        <span>启用本地增量索引缓存（二次启动秒级复扫）</span>
                        <input
                          type="checkbox"
                          checked={scope.enable_index_cache}
                          onChange={(e) =>
                            onUpdateScopeConfig({
                              ...scope,
                              enable_index_cache: e.target.checked,
                            })
                          }
                        />
                      </label>
                      <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                        <span>优先尝试 Everything / MFT 极速只读通道（不可用自动无感回退）</span>
                        <input
                          type="checkbox"
                          checked={scope.prefer_fast_channel}
                          onChange={(e) =>
                            onUpdateScopeConfig({
                              ...scope,
                              prefer_fast_channel: e.target.checked,
                            })
                          }
                        />
                      </label>
                      <div className="wa-card-hint">
                        {catalogState?.fastChannelStatus.summary_label}
                      </div>
                    </>
                  ) : (
                    <div className="wa-card-hint">正在读取扫描配置...</div>
                  )}
                </div>

                <div className="wa-card">
                  <div className="wa-card-header">
                    <span className="wa-card-title">本地私有目录（严格隔离，不污染系统或业务目录）</span>
                    <button type="button" className="wa-btn wa-btn-sm" onClick={onOpenCatalogFolder}>
                      打开清册目录
                    </button>
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>Git 资产清册仓库</div>
                  <div className="wa-code-block">{catalogState?.catalogDir || '—'}</div>
                  <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>增量索引缓存目录</div>
                  <div className="wa-code-block">{catalogState?.cacheDir || '—'}</div>
                  <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>当前宿主偏好目录</div>
                  <div className="wa-code-block">{prefsDir}</div>
                </div>
              </>
            )}

            {activeTab === 'host' && (
              <>
                <div className="wa-card">
                  <div className="wa-card-header">
                    <span className="wa-card-title">当前运行宿主与能力矩阵</span>
                    <span className="wa-badge is-ok">{hostBridge.hostKind.toUpperCase()}</span>
                  </div>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                    <span className={`wa-badge ${hostBridge.canControlWindow ? 'is-ok' : ''}`}>
                      无边框窗口控制：{hostBridge.canControlWindow ? '启用' : '宿主接管'}
                    </span>
                    <span className={`wa-badge ${hostBridge.canToggleTheme ? 'is-ok' : ''}`}>
                      主题切换：{hostBridge.canToggleTheme ? '本地切换' : '跟随宿主'}
                    </span>
                    <span className={`wa-badge ${hostBridge.canZoomUi ? 'is-ok' : ''}`}>
                      原生缩放：{hostBridge.canZoomUi ? '启用' : '宿主接管'}
                    </span>
                    <span className={`wa-badge ${hostBridge.canPickDirectory ? 'is-ok' : ''}`}>
                      系统目录选择：{hostBridge.canPickDirectory ? '可用' : '手动路径输入'}
                    </span>
                    <span className="wa-badge is-info">
                      快捷键档位：{hostBridge.shortcutProfile}
                    </span>
                  </div>
                  <div className="wa-card-hint">
                    根目录已配置标准 <code>mcp_config.json</code> 与 SEP-1865 单文件界面{' '}
                    <code>ui://winatlas/app.html</code>，将本仓库路径添加到{' '}
                    <strong>app-platform</strong> 即可自动识别为「Tauri / MCP 右侧直显」。
                  </div>
                </div>

                <div className="wa-card">
                  <div className="wa-card-header">
                    <span className="wa-card-title">AI 助手 MCP 接入配置片段（含 22 项磁盘治理工具）</span>
                    <button
                      type="button"
                      className={`wa-btn wa-btn-sm ${copied ? 'wa-btn-ok-flash' : ''}`}
                      style={{ minWidth: 84, justifyContent: 'center' }}
                      onClick={() => void handleCopySnippet()}
                    >
                      {copied ? '✓ 已复制' : '复制 JSON'}
                    </button>
                  </div>
                  <pre className="wa-code-block" style={{ margin: 0, overflowX: 'auto' }}>
                    {mcpConfigSnippet}
                  </pre>
                </div>
              </>
            )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
