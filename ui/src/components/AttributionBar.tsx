import React from 'react';
import type {
  ActiveViewId,
  FunctionCategory,
  NonAppCategory,
  OverviewDto,
  ScanStatusDto,
} from '../types';
import { formatBytes, formatCount } from '../utils/format';

interface AttributionBarProps {
  overview: OverviewDto | null;
  scanStatus: ScanStatusDto;
  onJumpFunction: (cat: FunctionCategory | null) => void;
  onJumpNonApp: (cat: NonAppCategory | null) => void;
  onSelectView: (view: ActiveViewId) => void;
}

const STAGE_LABELS = ['1/3 采集权威软件锚点', '2/3 全盘目录树索引', '3/3 双向归属交汇'];

export const AttributionBar: React.FC<AttributionBarProps> = ({
  overview,
  scanStatus,
  onJumpFunction,
  onJumpNonApp,
  onSelectView,
}) => {
  if (scanStatus.isScanning) {
    const prog = scanStatus.progress;
    const stageIdx = prog?.stageIndex ?? 0;
    const detail = prog
      ? prog.scannedFiles > 0 || prog.scannedDirs > 0
        ? `${prog.stageLabel}${prog.currentTarget ? ` · ${prog.currentTarget}` : ''} ｜ 已扫 ${formatCount(prog.scannedFiles)} 文件 / ${formatCount(prog.scannedDirs)} 目录（${formatBytes(prog.scannedBytes)}）· ${(prog.elapsedMs / 1000).toFixed(1)}s`
        : `${prog.stageLabel}${prog.currentTarget ? ` · ${prog.currentTarget}` : ''} · ${(prog.elapsedMs / 1000).toFixed(1)}s`
      : scanStatus.statusNotice || '正在并发扫描 Windows 软件权威锚点与全盘文件归属...';

    return (
      <section className="wa-attr-bar" aria-label="扫描进度">
        <div className="wa-attr-track">
          {STAGE_LABELS.map((label, idx) => (
            <div
              key={label}
              style={{
                flex: 1,
                height: '100%',
                background:
                  idx < stageIdx
                    ? 'var(--st-ok)'
                    : idx === stageIdx
                      ? 'var(--accent)'
                      : 'transparent',
                transition: 'background 180ms ease',
              }}
            />
          ))}
        </div>
        <div className="wa-attr-legend-row">
          <div style={{ display: 'flex', alignItems: 'center', gap: 7, minWidth: 0 }}>
            <span className="wa-dot" style={{ background: 'var(--st-warn)' }} />
            <span
              style={{
                fontSize: 11.5,
                fontWeight: 500,
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {detail}
            </span>
          </div>
          <div className="wa-stage-pills wa-hide-md">
            {STAGE_LABELS.map((label, idx) => (
              <span
                key={label}
                className={`wa-stage-pill ${
                  idx < stageIdx ? 'is-done' : idx === stageIdx ? 'is-active' : ''
                }`}
              >
                {label}
              </span>
            ))}
          </div>
        </div>
      </section>
    );
  }

  if (!overview) {
    return (
      <section className="wa-attr-bar" aria-label="归属全景条">
        <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
          {scanStatus.statusNotice || '准备就绪，点击右上角「重新扫描」开始盘点本机应用与文件归属'}
        </div>
      </section>
    );
  }

  const total = Math.max(1, overview.totalBytes);
  const attrPct = (overview.totalAttributedBytes / total) * 100;
  const nonAppKeep = Math.max(0, overview.totalNonAppBytes - overview.totalCleanupCandidateBytes);
  const keepPct = (nonAppKeep / total) * 100;
  const cleanupPct = (overview.totalCleanupCandidateBytes / total) * 100;

  const segments: Array<{
    key: string;
    bytes: number;
    color: string;
    title: string;
    onClick: () => void;
  }> = [];

  let topFuncBytes = 0;
  for (const b of overview.functionBuckets.slice(0, 5)) {
    if (b.totalBytes > 0) {
      topFuncBytes += b.totalBytes;
      segments.push({
        key: `fn-${b.id}`,
        bytes: b.totalBytes,
        color: b.accentHex,
        title: `${b.label}：${formatBytes(b.totalBytes)}`,
        onClick: () => onJumpFunction(b.category),
      });
    }
  }

  const otherFuncBytes = Math.max(0, overview.totalAttributedBytes - topFuncBytes);
  if (otherFuncBytes > 0) {
    segments.push({
      key: 'fn-other',
      bytes: otherFuncBytes,
      color: '#1d6fa5',
      title: `其余应用域：${formatBytes(otherFuncBytes)}`,
      onClick: () => onJumpFunction(null),
    });
  }
  if (nonAppKeep > 0) {
    segments.push({
      key: 'nonapp-keep',
      bytes: nonAppKeep,
      color: '#b4690e',
      title: `非应用保留资产：${formatBytes(nonAppKeep)}`,
      onClick: () => onJumpNonApp('personal_documents'),
    });
  }
  if (overview.totalCleanupCandidateBytes > 0) {
    segments.push({
      key: 'cleanup',
      bytes: overview.totalCleanupCandidateBytes,
      color: '#c82d4b',
      title: `残留/安装包/缓存候选：${formatBytes(overview.totalCleanupCandidateBytes)}`,
      onClick: () => onJumpNonApp('orphaned_app_residue'),
    });
  }

  return (
    <section className="wa-attr-bar" aria-label="存储归属全景条">
      <div className="wa-attr-track">
        {segments.map((seg) => (
          <button
            key={seg.key}
            type="button"
            className="wa-attr-seg"
            title={seg.title}
            onClick={seg.onClick}
            style={{
              flexGrow: Math.max(8, (seg.bytes / total) * 1000),
              flexBasis: 0,
              background: seg.color,
            }}
          />
        ))}
      </div>
      <div className="wa-attr-legend-row">
        <div className="wa-attr-legends">
          <button type="button" className="wa-legend-btn" onClick={() => onJumpFunction(null)}>
            <span className="wa-dot" style={{ background: 'var(--accent)' }} />
            <span>已归属应用 {attrPct.toFixed(1)}%</span>
            <span className="wa-legend-val">{formatBytes(overview.totalAttributedBytes)}</span>
          </button>
          <button type="button" className="wa-legend-btn" onClick={() => onJumpNonApp(null)}>
            <span className="wa-dot" style={{ background: 'var(--st-warn)' }} />
            <span>非应用保留 {keepPct.toFixed(1)}%</span>
            <span className="wa-legend-val">{formatBytes(nonAppKeep)}</span>
          </button>
          <button
            type="button"
            className="wa-legend-btn"
            onClick={() => onJumpNonApp('orphaned_app_residue')}
          >
            <span className="wa-dot" style={{ background: 'var(--st-danger)' }} />
            <span>残留/安装包/缓存 {cleanupPct.toFixed(1)}%</span>
            <span className="wa-legend-val is-danger">
              {formatBytes(overview.totalCleanupCandidateBytes)}
            </span>
          </button>
        </div>
        <button
          type="button"
          className="wa-legend-btn wa-hide-md"
          onClick={() => onSelectView('files')}
        >
          <span>
            {overview.totalApps} 应用 · {overview.totalFileUnits} 单元 · {overview.totalGitRepos}{' '}
            Git 仓库
          </span>
        </button>
      </div>
    </section>
  );
};
