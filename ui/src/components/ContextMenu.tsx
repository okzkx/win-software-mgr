import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';

export type ContextMenuEntry =
  | {
      kind: 'header';
      title: string;
      subtitle?: string;
    }
  | {
      kind: 'separator';
    }
  | {
      kind: 'item';
      id: string;
      label: string;
      hint?: string;
      danger?: boolean;
      disabled?: boolean;
      onSelect: () => void;
    };

interface ContextMenuState {
  x: number;
  y: number;
  entries: ContextMenuEntry[];
}

interface ContextMenuContextValue {
  openContextMenu: (e: React.MouseEvent, entries: ContextMenuEntry[]) => void;
  closeContextMenu: () => void;
}

const ContextMenuContext = createContext<ContextMenuContextValue>({
  openContextMenu: () => {},
  closeContextMenu: () => {},
});

export function useContextMenu(): ContextMenuContextValue {
  return useContext(ContextMenuContext);
}

/** 放行原生可编辑控件，保留剪切/复制/粘贴与输入法菜单 */
export function isNativeEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  if (tag === 'TEXTAREA') return true;
  if (tag === 'INPUT') {
    const type = (target as HTMLInputElement).type.toLowerCase();
    return !['button', 'checkbox', 'radio', 'range', 'submit', 'reset', 'file'].includes(type);
  }
  return Boolean(target.closest('input, textarea, [contenteditable="true"], [contenteditable=""]'));
}

/** 折叠重复、首尾或紧贴标题栏的悬空分隔线 */
function normalizeMenuEntries(raw: ContextMenuEntry[]): ContextMenuEntry[] {
  const out: ContextMenuEntry[] = [];
  for (const item of raw) {
    if (item.kind === 'separator') {
      const prev = out[out.length - 1];
      if (!prev || prev.kind === 'separator' || prev.kind === 'header') {
        continue;
      }
      out.push(item);
    } else {
      out.push(item);
    }
  }
  while (out.length > 0 && out[out.length - 1].kind === 'separator') {
    out.pop();
  }
  return out;
}

/** 跨宿主安全复制文本到剪贴板（兼容无 clipboard 权限的 iframe 降级） */
export async function copyTextSafely(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // 继续尝试 execCommand 回退
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.left = '-9999px';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

export interface ContextMenuController {
  openContextMenu: (e: React.MouseEvent, entries: ContextMenuEntry[]) => void;
  closeContextMenu: () => void;
  menu: ContextMenuState | null;
  phase: 'enter' | 'open' | 'exit';
  pos: { left: number; top: number; origin: string; ready: boolean };
  activeIndex: number;
  setActiveIndex: React.Dispatch<React.SetStateAction<number>>;
  menuRef: React.RefObject<HTMLDivElement | null>;
  handleFallbackContextMenu: (e: React.MouseEvent) => void;
}

export function useContextMenuController(
  buildFallbackEntries: (selectedText: string) => ContextMenuEntry[],
): ContextMenuController {
  const [menu, setMenu] = useState<ContextMenuState | null>(null);
  const [phase, setPhase] = useState<'enter' | 'open' | 'exit'>('exit');
  const [pos, setPos] = useState<{ left: number; top: number; origin: string; ready: boolean }>({
    left: 0,
    top: 0,
    origin: 'top left',
    ready: false,
  });
  const [activeIndex, setActiveIndex] = useState(-1);

  const menuRef = useRef<HTMLDivElement>(null);
  const exitTimerRef = useRef<number | null>(null);

  const clearExitTimer = () => {
    if (exitTimerRef.current !== null) {
      window.clearTimeout(exitTimerRef.current);
      exitTimerRef.current = null;
    }
  };

  const closeContextMenu = useCallback(() => {
    setMenu((cur) => {
      if (!cur) return null;
      const reduced =
        typeof window !== 'undefined' &&
        window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
      if (reduced) {
        setPhase('exit');
        return null;
      }
      setPhase('exit');
      clearExitTimer();
      exitTimerRef.current = window.setTimeout(() => {
        setMenu(null);
      }, 120);
      return cur;
    });
  }, []);

  const openContextMenu = useCallback((e: React.MouseEvent, rawEntries: ContextMenuEntry[]) => {
    e.preventDefault();
    e.stopPropagation();
    const entries = normalizeMenuEntries(rawEntries);
    if (entries.length === 0) return;

    clearExitTimer();
    setPos({ left: e.clientX, top: e.clientY, origin: 'top left', ready: false });
    setActiveIndex(-1);
    setMenu({ x: e.clientX, y: e.clientY, entries });
    setPhase('enter');
  }, []);

  const handleFallbackContextMenu = useCallback(
    (e: React.MouseEvent) => {
      if (isNativeEditableTarget(e.target)) {
        closeContextMenu();
        return;
      }
      const el = e.target instanceof HTMLElement ? e.target : null;
      if (el?.closest('.wa-win-controls, .wa-modal-backdrop, .wa-context-menu')) {
        e.preventDefault();
        return;
      }
      const selectedText = window.getSelection?.()?.toString().trim() ?? '';
      const entries = buildFallbackEntries(selectedText);
      openContextMenu(e, entries);
    },
    [buildFallbackEntries, closeContextMenu, openContextMenu],
  );

  // document 级双保险，杜绝边缘缝隙漏出 WebView 默认浏览器右键菜单
  useEffect(() => {
    const onDocContextMenu = (ev: MouseEvent) => {
      if (!ev.defaultPrevented && !isNativeEditableTarget(ev.target)) {
        ev.preventDefault();
      }
    };
    document.addEventListener('contextmenu', onDocContextMenu);
    return () => document.removeEventListener('contextmenu', onDocContextMenu);
  }, []);

  // 测量真实未缩放宽高并按 8px 安全边距自动翻转与钳位（适配 80%–150% 原生缩放）
  useLayoutEffect(() => {
    if (!menu || !menuRef.current) return;
    const el = menuRef.current;
    const rect = el.getBoundingClientRect();
    const menuW = Math.max(el.offsetWidth, rect.width);
    const menuH = Math.max(el.offsetHeight, rect.height);
    const vw = Math.min(window.innerWidth, document.documentElement.clientWidth || window.innerWidth);
    const vh = Math.min(
      window.innerHeight,
      document.documentElement.clientHeight || window.innerHeight,
    );
    const margin = 8;

    let left = menu.x;
    let top = menu.y;
    let originX = 'left';
    let originY = 'top';

    if (left + menuW > vw - margin) {
      left = menu.x - menuW;
      originX = 'right';
    }
    if (top + menuH > vh - margin) {
      top = menu.y - menuH;
      originY = 'bottom';
    }

    left = Math.max(margin, Math.min(left, Math.max(margin, vw - margin - menuW)));
    top = Math.max(margin, Math.min(top, Math.max(margin, vh - margin - menuH)));

    setPos({ left, top, origin: `${originY} ${originX}`, ready: true });

    let raf2 = 0;
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => setPhase('open'));
    });
    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, [menu]);

  // 外部点击、滚动、窗口失焦、缩放及键盘导航
  useEffect(() => {
    if (!menu) return;
    const actionIndices = menu.entries
      .map((entry, idx) => (entry.kind === 'item' && !entry.disabled ? idx : -1))
      .filter((i) => i >= 0);

    const onMouseDown = (ev: MouseEvent) => {
      if (menuRef.current && ev.target instanceof Node && !menuRef.current.contains(ev.target)) {
        closeContextMenu();
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        closeContextMenu();
        return;
      }
      if (actionIndices.length === 0) return;
      if (ev.key === 'ArrowDown') {
        ev.preventDefault();
        setActiveIndex((cur) => {
          const posIdx = actionIndices.indexOf(cur);
          return actionIndices[(posIdx + 1) % actionIndices.length];
        });
      } else if (ev.key === 'ArrowUp') {
        ev.preventDefault();
        setActiveIndex((cur) => {
          const posIdx = actionIndices.indexOf(cur);
          return actionIndices[(posIdx <= 0 ? actionIndices.length : posIdx) - 1];
        });
      } else if (ev.key === 'Home') {
        ev.preventDefault();
        setActiveIndex(actionIndices[0]);
      } else if (ev.key === 'End') {
        ev.preventDefault();
        setActiveIndex(actionIndices[actionIndices.length - 1]);
      } else if ((ev.key === 'Enter' || ev.key === ' ') && activeIndex >= 0) {
        const entry = menu.entries[activeIndex];
        if (entry && entry.kind === 'item' && !entry.disabled) {
          ev.preventDefault();
          closeContextMenu();
          entry.onSelect();
        }
      }
    };
    const onDismiss = () => closeContextMenu();

    window.addEventListener('mousedown', onMouseDown, true);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('resize', onDismiss);
    window.addEventListener('blur', onDismiss);
    window.addEventListener('scroll', onDismiss, true);
    return () => {
      window.removeEventListener('mousedown', onMouseDown, true);
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('resize', onDismiss);
      window.removeEventListener('blur', onDismiss);
      window.removeEventListener('scroll', onDismiss, true);
    };
  }, [menu, activeIndex, closeContextMenu]);

  useEffect(() => () => clearExitTimer(), []);

  return {
    openContextMenu,
    closeContextMenu,
    menu,
    phase,
    pos,
    activeIndex,
    setActiveIndex,
    menuRef,
    handleFallbackContextMenu,
  };
}

interface ContextMenuProviderProps {
  children: React.ReactNode;
  controller: ContextMenuController;
}

/**
 * `.wa-root` 内单实例暖纸浮卡自定义右键菜单托管器：
 * - 全局拦截 WebView2 原生浏览器右键菜单，仅放行原生输入框；
 * - 通过 `useLayoutEffect` 在缩放后视口坐标系自动翻转防裁切，并支持完整键盘导航与双态进出场。
 */
export const ContextMenuProvider: React.FC<ContextMenuProviderProps> = ({
  children,
  controller,
}) => {
  const {
    openContextMenu,
    closeContextMenu,
    menu,
    phase,
    pos,
    activeIndex,
    setActiveIndex,
    menuRef,
    handleFallbackContextMenu,
  } = controller;

  return (
    <ContextMenuContext.Provider value={{ openContextMenu, closeContextMenu }}>
      <div className="wa-ctx-surface" onContextMenu={handleFallbackContextMenu}>
        {children}
      </div>

      {menu && (
        <div
          ref={menuRef}
          role="menu"
          aria-label="上下文操作菜单"
          aria-hidden={phase === 'exit' || undefined}
          className={`wa-context-menu ${pos.ready ? 'is-ready' : ''}`}
          data-state={phase}
          style={{
            left: pos.left,
            top: pos.top,
            ['--pop-origin' as string]: pos.origin,
          }}
        >
          {menu.entries.map((entry, idx) => {
            if (entry.kind === 'header') {
              return (
                <div key={`hdr-${idx}`} className="wa-ctx-header">
                  <div className="wa-ctx-header-title">{entry.title}</div>
                  {entry.subtitle && (
                    <div className="wa-ctx-header-sub wa-mono" title={entry.subtitle}>
                      {entry.subtitle}
                    </div>
                  )}
                </div>
              );
            }
            if (entry.kind === 'separator') {
              return <div key={`sep-${idx}`} className="wa-ctx-sep" role="separator" />;
            }
            return (
              <button
                key={entry.id}
                type="button"
                role="menuitem"
                disabled={entry.disabled}
                className={`wa-ctx-item ${entry.danger ? 'is-danger' : ''} ${
                  activeIndex === idx ? 'is-focused' : ''
                }`}
                onMouseEnter={() => !entry.disabled && setActiveIndex(idx)}
                onClick={() => {
                  if (entry.disabled) return;
                  closeContextMenu();
                  entry.onSelect();
                }}
              >
                <span>{entry.label}</span>
                {entry.hint && <span className="wa-ctx-hint">{entry.hint}</span>}
              </button>
            );
          })}
        </div>
      )}
    </ContextMenuContext.Provider>
  );
};
