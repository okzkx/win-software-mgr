import React, { useState } from 'react';
import type { GitCatalogStateDto, ScanScopeConfig } from '../types';
import { formatBytes, formatSignedBytes, normalizeDriveKey } from '../utils/format';

interface GitScopeViewProps {
  catalogState: GitCatalogStateDto | null;
  hasReport: boolean;
  canPickDirectory: boolean;
  onCommitSnapshot: (note: string | null) => Promise<void>;
  onExportMarkdown: () => Promise<void>;
  onOpenCatalogFolder: () => void;
  onToggleDrive: (driveRoot: string) => Promise<void>;
  onUpdateScopeConfig: (config: ScanScopeConfig) => Promise<void>;
  onAddCustomDir: (path: string) => Promise<void>;
  onRemoveCustomDir: (path: string) => Promise<void>;
  onPickDirectory: () => Promise<string | null>;
  onStartScan: () => void;
}

export const GitScopeView: React.FC<GitScopeViewProps> = ({
  catalogState,
  hasReport,
  canPickDirectory,
  onCommitSnapshot,
  onExportMarkdown,
  onOpenCatalogFolder,
  onToggleDrive,
  onUpdateScopeConfig,
  onAddCustomDir,
  onRemoveCustomDir,
  onPickDirectory,
  onStartScan,
}) => {
  const [snapshotNote, setSnapshotNote] = useState('');
  const [customDir, setCustomDir] = useState('');
  const [committing, setCommitting] = useState(false);

  if (!catalogState) {
    return (
      <div className="wa-scroll-pane" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <span style={{ color: 'var(--fg-muted)' }}>正在加载本地 Git 资产清册状态...</span>
      </div>
    );
  }

  const scope = catalogState.scopeConfig;
  const diff = catalogState.snapshotDiff;

  const scopeFlags: Array<{
    key: keyof Pick<
      ScanScopeConfig,
      | 'scan_program_files'
      | 'scan_app_data'
      | 'scan_program_data'
      | 'scan_downloads_and_desktop'
      | 'scan_start_menu'
      | 'scan_user_dot_dirs'
    >;
    label: string;
    desc: string;
  }> = [
    {
      key: 'scan_program_files',
      label: 'Program Files / 用户程序 / Scoop',
      desc: '扫描系统安装程序、用户程序目录与 Scoop 便携软件',
    },
    {
      key: 'scan_app_data',
      label: 'AppData (Roaming / Local / LocalLow)',
      desc: '扫描软件配置、用户数据、缓存并识别卸载后的孤立残留',
    },
    {
      key: 'scan_program_data',
      label: 'ProgramData',
      desc: '扫描系统级共享应用数据与公共运行缓存',
    },
    {
      key: 'scan_downloads_and_desktop',
      label: '下载目录与桌面 (Downloads / Desktop)',
      desc: '识别下载安装包、便携程序、文档、压缩包与影音素材',
    },
    {
      key: 'scan_start_menu',
      label: '开始菜单快捷方式 (Start Menu)',
      desc: '解析 .lnk 入口，补全未写入注册表的绿色软件路径',
    },
    {
      key: 'scan_user_dot_dirs',
      label: '用户配置点目录 (~/.xxx)',
      desc: '识别 .vscode、.cargo、.rustup、.gemini、.ollama 等研发目录',
    },
  ];

  const handleCommit = async () => {
    setCommitting(true);
    try {
      await onCommitSnapshot(snapshotNote.trim() || null);
      setSnapshotNote('');
    } finally {
      setCommitting(false);
    }
  };

  const handleAddDir = async () => {
    const trimmed = customDir.trim();
    if (!trimmed) return;
    await onAddCustomDir(trimmed);
    setCustomDir('');
  };

  return (
    <div className="wa-scroll-pane">
      {/* Git 资产清册快照 */}
      <section className="wa-card">
        <div className="wa-card-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <span className="wa-dot" style={{ background: 'var(--st-ok)' }} />
            <span className="wa-card-title">Git 资产清册与快照版本控制</span>
            <span
              className={`wa-badge ${
                catalogState.hasUncommitted
                  ? 'is-warn'
                  : catalogState.gitAvailable
                    ? 'is-ok'
                    : 'is-danger'
              }`}
            >
              {catalogState.gitAvailable
                ? catalogState.hasUncommitted
                  ? '有未提交变更'
                  : 'Git 已就绪'
                : '未检测到 Git'}
            </span>
          </div>
          <div style={{ display: 'flex', gap: 6 }}>
            <button
              type="button"
              className="wa-btn wa-btn-sm"
              disabled={!hasReport}
              onClick={() => void onExportMarkdown()}
            >
              导出 Markdown 清单
            </button>
            <button type="button" className="wa-btn wa-btn-sm" onClick={onOpenCatalogFolder}>
              打开清册目录
            </button>
          </div>
        </div>

        <div className="wa-code-block">本地独立 Git 仓库：{catalogState.catalogDir}</div>

        <div style={{ display: 'flex', gap: 8 }}>
          <input
            className="wa-input"
            style={{ flex: 1 }}
            placeholder="可选：输入本次 Git 快照备注（如：清理旧安装包与 Unity 缓存后）"
            value={snapshotNote}
            onChange={(e) => setSnapshotNote(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && hasReport && !committing) void handleCommit();
            }}
          />
          <button
            type="button"
            className="wa-btn wa-btn-primary"
            disabled={!hasReport || committing}
            onClick={() => void handleCommit()}
          >
            {committing ? '提交中...' : '保存并提交 Git 快照'}
          </button>
        </div>
      </section>

      {/* 上次快照差异 + 提交历史 */}
      <div className="wa-two-col">
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">相对上次 Git 快照的变化</span>
            {diff.baseline_created_at && (
              <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                基线：{diff.baseline_created_at}
              </span>
            )}
          </div>
          {!diff.baseline_created_at ? (
            <div style={{ fontSize: 12, color: 'var(--fg-muted)', padding: '8px 0' }}>
              尚未创建基线快照。点击上方「保存并提交 Git 快照」后，下次扫描即可自动对比新装/卸载软件与空间变化。
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 8 }}>
                <div className="wa-kpi-card" style={{ padding: 9 }}>
                  <div className="wa-kpi-label">已归属变化</div>
                  <div className="wa-kpi-value" style={{ fontSize: 14 }}>
                    {formatSignedBytes(diff.attributed_bytes_delta)}
                  </div>
                </div>
                <div className="wa-kpi-card" style={{ padding: 9 }}>
                  <div className="wa-kpi-label">非应用变化</div>
                  <div className="wa-kpi-value" style={{ fontSize: 14 }}>
                    {formatSignedBytes(diff.non_app_bytes_delta)}
                  </div>
                </div>
                <div className="wa-kpi-card" style={{ padding: 9 }}>
                  <div className="wa-kpi-label">清理候选变化</div>
                  <div className="wa-kpi-value" style={{ fontSize: 14 }}>
                    {formatSignedBytes(diff.cleanup_bytes_delta)}
                  </div>
                </div>
              </div>
              <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                新增应用 {diff.added_apps.length} · 移除应用 {diff.removed_apps.length} · 重分类{' '}
                {diff.recategorized_apps.length} · 新增大项 {diff.new_large_units.length} · 残留 +
                {diff.added_orphans.length} / -{diff.removed_orphans.length}
              </div>
              {diff.added_apps.slice(0, 4).map((a) => (
                <div key={a.id} style={{ fontSize: 11.5, color: 'var(--st-ok)' }}>
                  + 新增应用：{a.name}（{formatBytes(a.total_bytes)}）
                </div>
              ))}
              {diff.removed_apps.slice(0, 4).map((a) => (
                <div key={a.id} style={{ fontSize: 11.5, color: 'var(--st-danger)' }}>
                  − 移除应用：{a.name}
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">
              Git 快照提交历史（{catalogState.commits.length}）
            </span>
          </div>
          {catalogState.commits.length === 0 ? (
            <div style={{ fontSize: 12, color: 'var(--fg-muted)', padding: '8px 0' }}>
              暂无提交记录，保存第一份快照后将在此显示版本时间线。
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
              {catalogState.commits.slice(0, 8).map((c) => (
                <div
                  key={`${c.short_hash}-${c.timestamp}`}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                    padding: '6px 9px',
                    borderRadius: 6,
                    background: 'var(--bg-canvas)',
                    border: '1px solid var(--border-subtle)',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                    <span className="wa-mono" style={{ fontSize: 11, color: 'var(--st-ok)', fontWeight: 600 }}>
                      {c.short_hash}
                    </span>
                    <span
                      style={{
                        fontSize: 12,
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {c.message}
                    </span>
                  </div>
                  <span className="wa-mono" style={{ fontSize: 10.5, color: 'var(--fg-muted)', flexShrink: 0 }}>
                    {c.timestamp}
                  </span>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>

      {/* 本机固定盘符全盘索引勾选 */}
      <section className="wa-card">
        <div className="wa-card-header">
          <div>
            <div className="wa-card-title">
              本机固定盘符全盘索引
              <span className="wa-badge is-info">
                {catalogState.fastChannelStatus.recommended_backend}
              </span>
            </div>
            <div className="wa-card-hint">{catalogState.fastChannelStatus.summary_label}</div>
          </div>
          <button type="button" className="wa-btn wa-btn-primary" onClick={onStartScan}>
            按已选盘符扫描 ({scope.full_scan_drives.length})
          </button>
        </div>

        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(240px, 1fr))',
            gap: 10,
          }}
        >
          {catalogState.availableDrives.map((drive) => {
            const norm = normalizeDriveKey(drive.root_path);
            const checked = scope.full_scan_drives.some((d) => normalizeDriveKey(d) === norm);
            const ratio = drive.total_bytes > 0 ? (drive.used_bytes / drive.total_bytes) * 100 : 0;
            return (
              <button
                key={drive.root_path}
                type="button"
                className={`wa-row-card ${checked ? 'is-selected' : ''}`}
                style={{ flexDirection: 'column', alignItems: 'stretch', gap: 6, padding: 11 }}
                onClick={() => void onToggleDrive(drive.root_path)}
              >
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <span style={{ fontWeight: 700, fontSize: 13 }}>
                    {drive.root_path} {drive.label}
                  </span>
                  <span className={`wa-badge ${checked ? 'is-info' : ''}`}>
                    {checked ? '已勾选' : '未勾选'}
                  </span>
                </div>
                <div className="wa-micro-bar" style={{ width: '100%', height: 6 }}>
                  <div
                    className="wa-micro-bar-fill"
                    style={{
                      width: `${Math.min(100, Math.max(3, ratio))}%`,
                      background: ratio > 85 ? 'var(--st-danger)' : 'var(--accent)',
                    }}
                  />
                </div>
                <div className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-secondary)' }}>
                  已用 {formatBytes(drive.used_bytes)} / {formatBytes(drive.total_bytes)} · 可用{' '}
                  {formatBytes(drive.free_bytes)}
                </div>
              </button>
            );
          })}
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
          <button
            type="button"
            className={`wa-chip ${scope.enable_index_cache ? 'is-active' : ''}`}
            onClick={() =>
              void onUpdateScopeConfig({
                ...scope,
                enable_index_cache: !scope.enable_index_cache,
              })
            }
          >
            本地增量索引缓存：{scope.enable_index_cache ? '已启用' : '已关闭'}
          </button>
          <button
            type="button"
            className={`wa-chip ${scope.prefer_fast_channel ? 'is-active' : ''}`}
            onClick={() =>
              void onUpdateScopeConfig({
                ...scope,
                prefer_fast_channel: !scope.prefer_fast_channel,
              })
            }
          >
            极速只读通道（Everything/MFT）：{scope.prefer_fast_channel ? '优先尝试' : '仅并发遍历'}
          </button>
        </div>
      </section>

      {/* 常规扫描范围与自定义目录 */}
      <section className="wa-card">
        <div className="wa-card-header">
          <span className="wa-card-title">扫描范围与自定义目录</span>
          <button type="button" className="wa-btn wa-btn-sm" onClick={onStartScan}>
            按当前配置重新扫描
          </button>
        </div>

        <div className="wa-two-col" style={{ gap: 8 }}>
          {scopeFlags.map((flag) => {
            const enabled = scope[flag.key];
            return (
              <button
                key={flag.key}
                type="button"
                className={`wa-row-card ${enabled ? 'is-selected' : ''}`}
                style={{ flexDirection: 'column', alignItems: 'stretch', gap: 3 }}
                onClick={() =>
                  void onUpdateScopeConfig({
                    ...scope,
                    [flag.key]: !enabled,
                  })
                }
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <span style={{ fontWeight: 600, fontSize: 12.5 }}>{flag.label}</span>
                  <span className={`wa-badge ${enabled ? 'is-ok' : ''}`}>
                    {enabled ? '已启用' : '已关闭'}
                  </span>
                </div>
                <span style={{ fontSize: 11, color: 'var(--fg-muted)' }}>{flag.desc}</span>
              </button>
            );
          })}
        </div>

        <div style={{ display: 'flex', gap: 8 }}>
          <input
            className="wa-input"
            style={{ flex: 1 }}
            placeholder="输入自定义扫描目录路径（例如 D:\Softwares 或 D:\Tools）"
            value={customDir}
            onChange={(e) => setCustomDir(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleAddDir();
            }}
          />
          {canPickDirectory && (
            <button
              type="button"
              className="wa-btn"
              onClick={async () => {
                const picked = await onPickDirectory();
                if (picked) {
                  await onAddCustomDir(picked);
                }
              }}
            >
              浏览目录
            </button>
          )}
          <button type="button" className="wa-btn wa-btn-primary" onClick={() => void handleAddDir()}>
            添加目录
          </button>
        </div>

        {scope.custom_directories.length > 0 && (
          <div className="wa-chip-group">
            {scope.custom_directories.map((dir) => (
              <span key={dir} className="wa-badge is-info" style={{ gap: 6 }}>
                <span className="wa-mono">{dir}</span>
                <button
                  type="button"
                  style={{
                    border: 'none',
                    background: 'transparent',
                    color: 'inherit',
                    cursor: 'pointer',
                    padding: 0,
                  }}
                  title="移除目录"
                  onClick={() => void onRemoveCustomDir(dir)}
                >
                  ×
                </button>
              </span>
            ))}
          </div>
        )}
      </section>

      {/* 安全操作审计日志 */}
      {catalogState.recentAuditRecords.length > 0 && (
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">
              近期磁盘操作审计日志（operations.jsonl · 共 {catalogState.recentAuditRecords.length} 条）
            </span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            {catalogState.recentAuditRecords.slice(0, 12).map((rec, idx) => (
              <div
                key={`${rec.batch_id}-${idx}`}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 10,
                  padding: '6px 9px',
                  borderRadius: 6,
                  background: 'var(--bg-canvas)',
                  border: '1px solid var(--border-subtle)',
                  fontSize: 11.5,
                }}
              >
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                    <span className={`wa-badge ${rec.status === 'succeeded' ? 'is-ok' : 'is-warn'}`}>
                      {rec.operation_kind === 'recycle_clean'
                        ? '移入回收站'
                        : rec.operation_kind === 'organize_undo'
                          ? '撤销归档'
                          : '归档移动'}
                    </span>
                    <span className="wa-mono" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {rec.source_path}
                    </span>
                  </div>
                  <div style={{ color: 'var(--fg-muted)', marginTop: 2 }}>{rec.detail}</div>
                </div>
                <span className="wa-mono" style={{ flexShrink: 0 }}>
                  {formatBytes(rec.size_bytes)}
                </span>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
};
