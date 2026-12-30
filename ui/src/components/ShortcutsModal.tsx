import React, { useEffect } from 'react';
import { usePresence } from '../utils/presence';
import { IconClose } from './Icons';

interface ShortcutsModalProps {
  open: boolean;
  isDesktopFull: boolean;
  onClose: () => void;
}

export const ShortcutsModal: React.FC<ShortcutsModalProps> = ({
  open,
  isDesktopFull,
  onClose,
}) => {
  const { mounted, dataState } = usePresence(open, 150);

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

  if (!mounted) return null;

  const items: Array<{ keys: string; desc: string }> = [
    { keys: 'Ctrl + K', desc: '打开全局命令面板与全盘单文件快速反查' },
    { keys: 'Ctrl + 1 ~ 6', desc: '快速切换六大工作视图（总览 / 应用 / 非应用 / 归属表 / 目录树 / 清册）' },
    { keys: 'Ctrl + R', desc: '重新扫描本机已安装软件与磁盘归属' },
    { keys: 'Ctrl + B', desc: '收起或展开左侧分类导航栏' },
    { keys: 'Alt + ← / →', desc: '沿访问历史栈后退 / 前进' },
    { keys: 'Ctrl + /', desc: '打开或关闭本快捷键速查表' },
  ];

  if (isDesktopFull) {
    items.push(
      { keys: 'Ctrl + ,', desc: '打开或关闭设置中心（主题、原生缩放、清册与集成）' },
      { keys: 'Ctrl + = / - / 0', desc: '调整或重置 80%–150% 原生 WebView 缩放（亦支持 Ctrl+滚轮）' },
    );
  }

  return (
    <div
      className="wa-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="快捷键速查表"
      aria-hidden={dataState === 'exit' || undefined}
      data-state={dataState}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="wa-dialog-card" data-state={dataState} style={{ width: 'min(520px, 92vw)' }}>
        <div className="wa-modal-header">
          <span style={{ fontWeight: 700 }}>快捷键速查表</span>
          <button type="button" className="wa-icon-btn" onClick={onClose} aria-label="关闭">
            <IconClose size={14} />
          </button>
        </div>
        <div className="wa-dialog-body">
          {items.map((item) => (
            <div
              key={item.keys}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 12,
                padding: '6px 0',
                borderBottom: '1px solid var(--border-subtle)',
              }}
            >
              <span style={{ fontSize: 12.5, color: 'var(--fg-primary)' }}>{item.desc}</span>
              <span className="wa-kbd">{item.keys}</span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};
