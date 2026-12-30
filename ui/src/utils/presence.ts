import { useEffect, useRef, useState } from 'react';

export type PresenceState = 'enter' | 'open' | 'exit';

/**
 * 轻量双态挂载 Hook（零第三方依赖、可中断、兼容 prefers-reduced-motion）：
 * - 打开时通过双 requestAnimationFrame 保证首帧绘制 enter 初始态再过渡到 open；
 * - 关闭时先进入 exit 态，等待 exitMs 后再真正卸载，杜绝弹窗/抽屉关闭瞬闪。
 */
export function usePresence(
  open: boolean,
  exitMs = 160,
  animateOnMount = true,
): { mounted: boolean; dataState: PresenceState } {
  const [mounted, setMounted] = useState(open);
  const [state, setState] = useState<PresenceState>(() => {
    if (!open) return 'exit';
    const reduced =
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    return !animateOnMount || reduced ? 'open' : 'enter';
  });
  const mountedRef = useRef(open);
  const isFirstEffectRef = useRef(true);

  useEffect(() => {
    const first = isFirstEffectRef.current;
    isFirstEffectRef.current = false;
    const reduced =
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

    if (open) {
      mountedRef.current = true;
      setMounted(true);
      if (reduced || (first && !animateOnMount)) {
        setState('open');
        return;
      }
      setState('enter');
      let raf2 = 0;
      const raf1 = requestAnimationFrame(() => {
        raf2 = requestAnimationFrame(() => setState('open'));
      });
      return () => {
        cancelAnimationFrame(raf1);
        cancelAnimationFrame(raf2);
      };
    }

    if (!mountedRef.current) return;
    if (reduced) {
      mountedRef.current = false;
      setState('exit');
      setMounted(false);
      return;
    }
    setState('exit');
    const timer = window.setTimeout(() => {
      mountedRef.current = false;
      setMounted(false);
    }, exitMs);
    return () => window.clearTimeout(timer);
  }, [open, exitMs, animateOnMount]);

  return { mounted, dataState: state };
}

/**
 * 在弹层退场期间保留最后一份非空数据快照，避免关闭瞬间内容先变空白再淡出。
 */
export function useRetainedValue<T>(value: T | null | undefined): T | null {
  const ref = useRef<T | null>(value ?? null);
  if (value !== null && value !== undefined) {
    ref.current = value;
  }
  return value ?? ref.current;
}
