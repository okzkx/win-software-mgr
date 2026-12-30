import React from 'react';
import { AppIcon } from '../components/AppIcon';
import { IconFolder } from '../components/Icons';
import type { WinAtlasTransport } from '../transport/types';
import type {
  FunctionCategory,
  NonAppCategory,
  OverviewDto,
  SelectedTarget,
} from '../types';
import { formatBytes, formatCount } from '../utils/format';

interface OverviewViewProps {
  transport: WinAtlasTransport;
  revision: number;
  overview: OverviewDto | null;
  isScanning: boolean;
  onStartScan: () => void;
  onJumpFolder: (folderKey: string | null) => void;
  onJumpFunction: (cat: FunctionCategory | null) => void;
  onJumpNonApp: (cat: NonAppCategory | null) => void;
  onSelectTarget: (target: SelectedTarget) => void;
  onLocatePath: (path: string) => void;
}

export const OverviewView: React.FC<OverviewViewProps> = ({
  transport,
  revision,
  overview,
  isScanning,
  onStartScan,
  onJumpFolder,
  onJumpFunction,
  onJumpNonApp,
  onSelectTarget,
  onLocatePath,
}) => {
  if (!overview) {
    return (
      <div className="wa-scroll-pane" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <div className="wa-card" style={{ maxWidth: 460, textAlign: 'center', padding: 24 }}>
          <div style={{ fontSize: 16, fontWeight: 700 }}>
            {isScanning ? '正在盘点本机应用与全盘文件归属…' : '尚未生成扫描报告'}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)' }}>
            WinAtlas 通过「自上而下软件权威锚点 + 自下而上文件 DNA 与目录边界」双向交汇，让电脑上每一字节文件都清楚交代归属。
          </div>
          {!isScanning && (
            <div>
              <button type="button" className="wa-btn wa-btn-primary" onClick={onStartScan}>
                立即开始扫描
              </button>
            </div>
          )}
        </div>
      </div>
    );
  }

  const totalBytes = Math.max(1, overview.totalBytes);
  const maxFuncBytes = Math.max(1, ...overview.functionBuckets.map((b) => b.totalBytes));
  const maxNonAppBytes = Math.max(1, ...overview.nonAppBuckets.map((b) => b.totalBytes));
  const bloat = overview.bloat;

  const firstRbPath =
    bloat?.recycle_bins
      .filter((r) => r.total_bytes > 0 && r.recycle_bin_path)
      .sort((a, b) => b.total_bytes - a.total_bytes)[0]?.recycle_bin_path ?? null;
  const firstDevPath = bloat?.dev_caches[0]?.path ?? null;
  const firstArchPath =
    bloat?.extracted_archive_candidates[0]?.archive_path ??
    bloat?.split_archive_groups[0]?.parts[0] ??
    null;

  const diagHighlights: Array<{
    key: string;
    title: string;
    desc: string;
    bytes: number;
    color: string;
    path: string;
  }> = [];
  if (bloat) {
    for (const dc of bloat.dev_caches.slice(0, 2)) {
      diagHighlights.push({
        key: `dc-${dc.path}`,
        title: `${dc.kind_label} · ${dc.activity_label}`,
        desc: dc.path,
        bytes: dc.size_bytes,
        color: 'var(--st-danger)',
        path: dc.path,
      });
    }
    for (const tip of bloat.app_health_tips.slice(0, 2)) {
      diagHighlights.push({
        key: `tip-${tip.path}`,
        title: `健康提示 · ${tip.app_or_area}`,
        desc: tip.safe_action_guide,
        bytes: tip.size_bytes,
        color: 'var(--st-warn)',
        path: tip.path,
      });
    }
  }

  return (
    <div className="wa-scroll-pane">
      <div className="wa-kpi-grid">
        <div className="wa-kpi-card" style={{ ['--kpi-accent' as string]: 'var(--accent)' }}>
          <div className="wa-kpi-label">已识别应用</div>
          <div className="wa-kpi-value">{formatCount(overview.totalApps)}</div>
          <div className="wa-kpi-sub">
            便携 {overview.portableCount} · Git 工具 {overview.gitAppCount}
          </div>
        </div>

        <div className="wa-kpi-card" style={{ ['--kpi-accent' as string]: 'var(--st-ok)' }}>
          <div className="wa-kpi-label">已归属应用文件</div>
          <div className="wa-kpi-value">{formatBytes(overview.totalAttributedBytes)}</div>
          <div className="wa-kpi-sub">
            {formatCount(overview.totalAttributedUnits)} 单元 · 占扫描空间{' '}
            {((overview.totalAttributedBytes / totalBytes) * 100).toFixed(1)}%
          </div>
        </div>

        <div className="wa-kpi-card" style={{ ['--kpi-accent' as string]: 'var(--st-warn)' }}>
          <div className="wa-kpi-label">非应用文件分类</div>
          <div className="wa-kpi-value">{formatBytes(overview.totalNonAppBytes)}</div>
          <div className="wa-kpi-sub">
            {formatCount(overview.totalNonAppUnits)} 单元 · 11 类语义目录
          </div>
        </div>

        <div className="wa-kpi-card" style={{ ['--kpi-accent' as string]: 'var(--st-danger)' }}>
          <div className="wa-kpi-label">建议核对清理空间</div>
          <div className="wa-kpi-value" style={{ color: 'var(--st-danger)' }}>
            {formatBytes(overview.totalCleanupCandidateBytes)}
          </div>
          <div className="wa-kpi-sub">含孤立残留、独立安装包与临时缓存</div>
        </div>
      </div>

      {bloat && (
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">
              全盘专项空间体检（与 MCP 同口径 · 严格只读）
              <span className="wa-badge is-info">已索引 {overview.volumeCount} 卷</span>
            </span>
            <span className="wa-card-hint">点击任意可定位条目直跳全盘归属目录树</span>
          </div>

          <div className="wa-kpi-grid">
            <button
              type="button"
              className="wa-kpi-card"
              style={{
                ['--kpi-accent' as string]: 'var(--st-warn)',
                cursor: firstRbPath ? 'pointer' : 'default',
                textAlign: 'left',
                fontFamily: 'inherit',
              }}
              onClick={() => firstRbPath && onLocatePath(firstRbPath)}
            >
              <div className="wa-kpi-label">系统回收站独立占用</div>
              <div className="wa-kpi-value" style={{ fontSize: 17 }}>
                {formatBytes(bloat.recycle_bin_total_bytes)}
              </div>
              <div className="wa-kpi-sub">
                {formatCount(bloat.recycle_bin_total_files)} 个已删文件（独立隔离）
              </div>
            </button>

            <button
              type="button"
              className="wa-kpi-card"
              style={{
                ['--kpi-accent' as string]: 'var(--st-danger)',
                cursor: firstDevPath ? 'pointer' : 'default',
                textAlign: 'left',
                fontFamily: 'inherit',
              }}
              onClick={() => firstDevPath && onLocatePath(firstDevPath)}
            >
              <div className="wa-kpi-label">开发构建缓存与转储</div>
              <div className="wa-kpi-value" style={{ fontSize: 17 }}>
                {formatBytes(bloat.dev_cache_total_bytes)}
              </div>
              <div className="wa-kpi-sub">
                {bloat.dev_caches.length} 项 · 沉睡 {formatBytes(bloat.dormant_dev_cache_bytes)}
              </div>
            </button>

            <button
              type="button"
              className="wa-kpi-card"
              style={{
                ['--kpi-accent' as string]: 'var(--accent)',
                cursor: firstArchPath ? 'pointer' : 'default',
                textAlign: 'left',
                fontFamily: 'inherit',
              }}
              onClick={() => firstArchPath && onLocatePath(firstArchPath)}
            >
              <div className="wa-kpi-label">已解压待核对压缩包</div>
              <div className="wa-kpi-value" style={{ fontSize: 17 }}>
                {formatBytes(bloat.extracted_archive_total_bytes)}
              </div>
              <div className="wa-kpi-sub">
                {bloat.extracted_archive_candidates.length} 组对照 ·{' '}
                {bloat.split_archive_groups.length} 组分卷
              </div>
            </button>

            <div className="wa-kpi-card" style={{ ['--kpi-accent' as string]: 'var(--st-muted)' }}>
              <div className="wa-kpi-label">系统保留核心文件</div>
              <div className="wa-kpi-value" style={{ fontSize: 17 }}>
                {formatBytes(bloat.system_reserved_total_bytes)}
              </div>
              <div className="wa-kpi-sub">
                {bloat.system_reserved_files.length} 项（pagefile / hiberfil）
              </div>
            </div>
          </div>

          {diagHighlights.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
              {diagHighlights.map((hl) => (
                <button
                  key={hl.key}
                  type="button"
                  className="wa-row-card"
                  onClick={() => onLocatePath(hl.path)}
                >
                  <div className="wa-row-main">
                    <div className="wa-row-top">
                      <span className="wa-dot" style={{ background: hl.color }} />
                      <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                        {hl.title}
                      </span>
                    </div>
                    <div className="wa-row-sub wa-mono">{hl.desc}</div>
                  </div>
                  <span className="wa-size-num">{formatBytes(hl.bytes)}</span>
                </button>
              ))}
            </div>
          )}
        </section>
      )}

      {overview.folderBuckets && overview.folderBuckets.length > 0 && (
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">按文件夹分布（应用与残留 · 点击直达）</span>
            <button
              type="button"
              className="wa-btn wa-btn-sm wa-btn-subtle"
              onClick={() => onJumpFolder(null)}
            >
              查看全部 {overview.folderBuckets.length} 个文件夹 →
            </button>
          </div>
          <div className="wa-folder-overview-grid">
            {overview.folderBuckets
              .filter((b) => b.groupKind !== 'registry_only')
              .slice(0, 8)
              .map((bucket) => (
                <button
                  key={bucket.folderKey}
                  type="button"
                  className="wa-row-card"
                  style={{ flexDirection: 'column', alignItems: 'stretch', gap: 5 }}
                  onClick={() => onJumpFolder(bucket.folderKey)}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                    <div className="wa-row-top" style={{ minWidth: 0 }}>
                      <span
                        className={`wa-folder-icon ${bucket.groupKind === 'residue' ? 'is-residue' : ''}`}
                        aria-hidden="true"
                      >
                        <IconFolder size={13} />
                      </span>
                      <span className="wa-row-title wa-mono" style={{ fontSize: 12 }} title={bucket.folderPath}>
                        {bucket.folderPath}
                      </span>
                    </div>
                    <span className="wa-size-num" style={{ fontSize: 12 }}>
                      {formatBytes(bucket.totalBytes)}
                    </span>
                  </div>
                  <div className="wa-chip-group">
                    {bucket.appCount > 0 && <span className="wa-badge">{bucket.appCount} 应用</span>}
                    {bucket.residueCount > 0 && (
                      <span className="wa-badge is-danger">{bucket.residueCount} 残留</span>
                    )}
                    {bucket.isCustomDirectory && <span className="wa-badge is-info">自定义</span>}
                  </div>
                </button>
              ))}
          </div>
        </section>
      )}

      <div className="wa-two-col">
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">按功能领域分类（点击进入）</span>
            <span className="wa-card-hint">应用数 / 归属磁盘占用</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {overview.functionBuckets.map((bucket) => {
              const pct = Math.max(
                bucket.totalBytes > 0 ? 2 : 0,
                (bucket.totalBytes / maxFuncBytes) * 100,
              );
              return (
                <button
                  key={bucket.id}
                  type="button"
                  className="wa-row-card"
                  style={{ flexDirection: 'column', alignItems: 'stretch', gap: 5 }}
                  onClick={() => onJumpFunction(bucket.category)}
                >
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                    }}
                  >
                    <div className="wa-row-top">
                      <span className="wa-dot" style={{ background: bucket.accentHex }} />
                      <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                        {bucket.label}
                      </span>
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexShrink: 0 }}>
                      <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                        {bucket.appCount} 应用
                      </span>
                      <span className="wa-size-num" style={{ minWidth: 68, textAlign: 'right' }}>
                        {formatBytes(bucket.totalBytes)}
                      </span>
                    </div>
                  </div>
                  <div className="wa-micro-bar" style={{ width: '100%' }}>
                    <div
                      className="wa-micro-bar-fill"
                      style={{ width: `${pct}%`, background: bucket.accentHex }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        </section>

        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">非应用文件语义分类（点击进入）</span>
            <span className="wa-card-hint">单元数 / 空间占用</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {overview.nonAppBuckets.map((bucket) => {
              const pct = Math.max(
                bucket.totalBytes > 0 ? 2 : 0,
                (bucket.totalBytes / maxNonAppBytes) * 100,
              );
              return (
                <button
                  key={bucket.id}
                  type="button"
                  className="wa-row-card"
                  style={{ flexDirection: 'column', alignItems: 'stretch', gap: 5 }}
                  onClick={() => onJumpNonApp(bucket.category)}
                >
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                    }}
                  >
                    <div className="wa-row-top">
                      <span className="wa-dot" style={{ background: bucket.accentHex }} />
                      <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                        {bucket.label}
                      </span>
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexShrink: 0 }}>
                      <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                        {bucket.unitCount} 项
                      </span>
                      <span
                        className="wa-size-num"
                        style={{
                          minWidth: 68,
                          textAlign: 'right',
                          color: bucket.isCleanupCandidate ? 'var(--st-danger)' : undefined,
                        }}
                      >
                        {formatBytes(bucket.totalBytes)}
                      </span>
                    </div>
                  </div>
                  <div className="wa-micro-bar" style={{ width: '100%' }}>
                    <div
                      className="wa-micro-bar-fill"
                      style={{ width: `${pct}%`, background: bucket.accentHex }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        </section>
      </div>

      {overview.folderBuckets && overview.folderBuckets.length > 0 && (
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">按文件夹分布（应用与残留 · 点击直达）</span>
            <button
              type="button"
              className="wa-btn wa-btn-sm wa-btn-subtle"
              onClick={() => onJumpFolder(null)}
            >
              查看全部 {overview.folderBuckets.length} 个文件夹 →
            </button>
          </div>
          <div className="wa-folder-overview-grid">
            {overview.folderBuckets
              .filter((b) => b.groupKind !== 'registry_only')
              .slice(0, 8)
              .map((bucket) => (
                <button
                  key={bucket.folderKey}
                  type="button"
                  className="wa-row-card"
                  style={{ flexDirection: 'column', alignItems: 'stretch', gap: 5 }}
                  onClick={() => onJumpFolder(bucket.folderKey)}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                    <div className="wa-row-top" style={{ minWidth: 0 }}>
                      <span
                        className={`wa-folder-icon ${bucket.groupKind === 'residue' ? 'is-residue' : ''}`}
                        aria-hidden="true"
                      >
                        <IconFolder size={13} />
                      </span>
                      <span className="wa-row-title wa-mono" style={{ fontSize: 12 }} title={bucket.folderPath}>
                        {bucket.folderPath}
                      </span>
                    </div>
                    <span className="wa-size-num" style={{ fontSize: 12 }}>
                      {formatBytes(bucket.totalBytes)}
                    </span>
                  </div>
                  <div className="wa-chip-group">
                    {bucket.appCount > 0 && <span className="wa-badge">{bucket.appCount} 应用</span>}
                    {bucket.residueCount > 0 && (
                      <span className="wa-badge is-danger">{bucket.residueCount} 残留</span>
                    )}
                    {bucket.isCustomDirectory && <span className="wa-badge is-info">自定义</span>}
                  </div>
                </button>
              ))}
          </div>
        </section>
      )}

      <div className="wa-two-col">
        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">体积最大的已识别应用</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            {overview.topApps.map((app) => (
              <button
                key={app.id}
                type="button"
                className="wa-row-card"
                onClick={() => onSelectTarget({ kind: 'app', appId: app.id })}
              >
                <div className="wa-row-top" style={{ minWidth: 0, flex: 1 }}>
                  <AppIcon
                    transport={transport}
                    revision={revision}
                    appId={app.id}
                    name={app.name}
                    accentHex={app.accentHex}
                    size={22}
                  />
                  <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                    {app.name}
                  </span>
                  <span
                    className="wa-badge"
                    style={{
                      color: app.accentHex,
                      background: `color-mix(in srgb, ${app.accentHex} 12%, transparent)`,
                    }}
                  >
                    {app.functionShortLabel}
                  </span>
                </div>
                <span className="wa-size-num">{formatBytes(app.displayBytes)}</span>
              </button>
            ))}
          </div>
        </section>

        <section className="wa-card">
          <div className="wa-card-header">
            <span className="wa-card-title">体积最大的非应用目录/文件</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            {overview.topNonAppUnits.map((unit) => (
              <button
                key={unit.id}
                type="button"
                className="wa-row-card"
                onClick={() => onSelectTarget({ kind: 'file_unit', unitId: unit.id })}
              >
                <div className="wa-row-top" style={{ minWidth: 0, flex: 1 }}>
                  <span className="wa-dot" style={{ background: unit.accentHex }} />
                  <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                    {unit.name}
                  </span>
                  <span
                    className="wa-badge"
                    style={{
                      color: unit.accentHex,
                      background: `color-mix(in srgb, ${unit.accentHex} 12%, transparent)`,
                    }}
                  >
                    {unit.ownerSubLabel}
                  </span>
                </div>
                <span className="wa-size-num">{formatBytes(unit.sizeBytes)}</span>
              </button>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
};
