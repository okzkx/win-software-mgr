import React, { useState } from 'react';
import type { CleanupExecutionReport, CleanupPlan } from '../types';
import { formatBytes, formatCount } from '../utils/format';
import { usePresence, useRetainedValue } from '../utils/presence';
import { IconClose, IconShield, IconTrash } from './Icons';

interface CleanupConfirmModalProps {
  plan: CleanupPlan | null;
  executing: boolean;
  result: CleanupExecutionReport | null;
  error: string | null;
  onClose: () => void;
  onConfirmExecute: (note: string) => void;
}

function riskBadgeClass(level: string): string {
  switch (level) {
    case 'low_regenerable':
      return 'is-ok';
    case 'medium_review':
      return 'is-warn';
    default:
      return 'is-danger';
  }
}

export const CleanupConfirmModal: React.FC<CleanupConfirmModalProps> = ({
  plan,
  executing,
  result,
  error,
  onClose,
  onConfirmExecute,
}) => {
  const [checked, setChecked] = useState(false);
  const [note, setNote] = useState('已核对归属与风险等级，确认安全移入 Windows 回收站');
  const { mounted, dataState } = usePresence(Boolean(plan), 160);
  const displayPlan = useRetainedValue(plan);
  const displayResult = plan ? result : null;

  React.useEffect(() => {
    if (plan) {
      setChecked(false);
      setNote('已核对归属与风险等级，确认安全移入 Windows 回收站');
    }
  }, [plan?.plan_id]);

  if (!mounted || !displayPlan) return null;

  return (
    <div
      className="wa-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="两阶段安全清理预览与确认"
      aria-hidden={dataState === 'exit' || undefined}
      data-state={dataState}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !executing) onClose();
      }}
    >
      <div className="wa-dialog-card" data-state={dataState}>
        <div className="wa-modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <IconShield size={15} />
            <span style={{ fontWeight: 700 }}>两阶段安全清理预览（仅移入 Windows 回收站）</span>
          </div>
          <button
            type="button"
            className="wa-icon-btn"
            disabled={executing}
            onClick={onClose}
            aria-label="关闭"
          >
            <IconClose size={14} />
          </button>
        </div>

        <div className="wa-dialog-body">
          <div
            className="wa-card"
            style={{ padding: 10, gap: 6, background: 'var(--bg-surface)' }}
          >
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
              <span className="wa-badge is-info">计划编号：{displayPlan.plan_id}</span>
              <span className="wa-badge is-ok">可放行：{displayPlan.allowed_count} 项</span>
              {displayPlan.blocked_count > 0 && (
                <span className="wa-badge is-danger">已拦截：{displayPlan.blocked_count} 项</span>
              )}
              <span className="wa-mono" style={{ marginLeft: 'auto', fontWeight: 700 }}>
                预计释放 {formatBytes(displayPlan.estimated_reclaim_bytes)}
              </span>
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>
              安全红线：全程仅调用 Windows Shell 移入回收站，绝不静默永久删除，且逐条记入本地 Git
              审计日志（<code>operations.jsonl</code>）。
            </div>
          </div>

          {displayPlan.items.map((item) => (
            <div
              key={item.path}
              className="wa-card"
              style={{ padding: 10, gap: 5 }}
            >
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <span className={`wa-badge ${riskBadgeClass(item.risk_level)}`}>
                    {item.risk_label}
                  </span>
                  <span className={`wa-badge ${item.allowed ? 'is-ok' : 'is-danger'}`}>
                    {item.allowed ? '允许移入回收站' : '安全守卫拦截'}
                  </span>
                  <span style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>
                    {item.owner_label}
                  </span>
                </div>
                <span className="wa-mono" style={{ fontWeight: 600, fontSize: 12 }}>
                  {formatBytes(item.size_bytes)} · {formatCount(item.file_count)} 文件
                </span>
              </div>
              <div className="wa-code-block">{item.path}</div>
              <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>{item.reason}</div>
              {item.block_reason && (
                <div style={{ fontSize: 11.5, color: 'var(--st-danger)', fontWeight: 600 }}>
                  拦截原因：{item.block_reason}
                </div>
              )}
            </div>
          ))}

          {error && (
            <div
              style={{
                padding: 10,
                borderRadius: 6,
                background: 'var(--st-danger-bg)',
                color: 'var(--st-danger)',
                fontSize: 12,
              }}
            >
              {error}
            </div>
          )}

          {displayResult ? (
            <div
              className="wa-card wa-card-just-succeeded"
              style={{
                background: 'var(--st-ok-bg)',
                borderColor: 'var(--st-ok)',
                padding: 12,
              }}
            >
              <div style={{ fontWeight: 700, color: 'var(--st-ok)' }}>
                ✓ 清理完成：成功 {displayResult.succeeded_count} 项 · 跳过 {displayResult.skipped_count} 项 · 失败{' '}
                {displayResult.failed_count} 项（释放 {formatBytes(displayResult.reclaimed_bytes)}）
              </div>
              <div style={{ fontSize: 12, color: 'var(--fg-primary)' }}>
                {displayResult.recovery_hint}
              </div>
            </div>
          ) : (
            displayPlan.allowed_count > 0 && (
              <div className="wa-card" style={{ padding: 10, gap: 8 }}>
                <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12.5, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={(e) => setChecked(e.target.checked)}
                  />
                  <span>我已核对上方路径与风险评级，确认将放行项移入 Windows 回收站</span>
                </label>
                <input
                  className="wa-input"
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                  placeholder="填写审计确认说明（将记入 operations.jsonl）"
                />
              </div>
            )
          )}
        </div>

        <div className="wa-dialog-footer">
          <button
            type="button"
            className="wa-btn"
            disabled={executing}
            onClick={onClose}
          >
            {displayResult ? '完成并关闭' : '取消'}
          </button>
          {!displayResult && displayPlan.allowed_count > 0 && (
            <button
              type="button"
              className="wa-btn wa-btn-danger"
              disabled={!checked || !note.trim() || executing}
              onClick={() => onConfirmExecute(note.trim())}
            >
              <IconTrash size={12} />
              <span>{executing ? '正在移入回收站...' : '确认移入回收站'}</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
