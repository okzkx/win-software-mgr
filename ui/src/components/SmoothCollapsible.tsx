import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';

interface SmoothCollapsibleProps {
  open: boolean;
  /** 最大动画高度上限（结合视口下方可见距离动态取小，既零跳动又杜绝数千像素大列表抽帧） */
  maxAnimatedHeight?: number;
  children: React.ReactNode;
}

const EXPAND_MS = 200;
const COLLAPSE_MS = 180;

function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    Boolean(window.matchMedia?.('(prefers-reduced-motion: reduce)').matches)
  );
}

/**
 * 高性能可中断手风琴折叠容器：
 * - 收起完成后卸载内部 DOM，消除数百张隐藏卡片的布局与内存负担；
 * - 首次默认展开态直接落位 `height: auto`，零首帧闪烁；
 * - 展开/收起按「元素顶部到视口底边 + 40px」动态钳位过渡高度，超出视口外的部分不在屏幕上产生任何跳动，同时避免 CSS Grid `0fr <-> 1fr` 逐帧重排全列表；
 * - 快速连点可随时中断并从当前实时高度反向衔接。
 */
export const SmoothCollapsible: React.FC<SmoothCollapsibleProps> = ({
  open,
  maxAnimatedHeight = 900,
  children,
}) => {
  const [keepingMounted, setKeepingMounted] = useState(open);
  const outerRef = useRef<HTMLDivElement>(null);
  const innerRef = useRef<HTMLDivElement>(null);
  const phaseRef = useRef<'closed' | 'opening' | 'open' | 'closing'>(open ? 'open' : 'closed');
  const isFirstEffectRef = useRef(true);
  const timerRef = useRef<number | null>(null);
  const openRef = useRef(open);
  openRef.current = open;

  const clearTimer = () => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  };

  useEffect(() => () => clearTimer(), []);

  const shouldRender = open || keepingMounted;

  useLayoutEffect(() => {
    const first = isFirstEffectRef.current;
    isFirstEffectRef.current = false;

    const outer = outerRef.current;
    const inner = innerRef.current;
    clearTimer();

    if (first) {
      if (open && outer && inner) {
        phaseRef.current = 'open';
        outer.style.height = 'auto';
        outer.style.overflow = 'visible';
        inner.style.opacity = '1';
        inner.style.transform = 'translateY(0)';
      }
      return;
    }

    if (prefersReducedMotion()) {
      if (open) {
        setKeepingMounted(true);
        phaseRef.current = 'open';
        if (outer && inner) {
          outer.style.transition = 'none';
          outer.style.height = 'auto';
          outer.style.overflow = 'visible';
          inner.style.transition = 'none';
          inner.style.opacity = '1';
          inner.style.transform = 'translateY(0)';
        }
      } else {
        phaseRef.current = 'closed';
        setKeepingMounted(false);
      }
      return;
    }

    if (!outer || !inner) {
      if (!open) {
        phaseRef.current = 'closed';
        setKeepingMounted(false);
      }
      return;
    }

    const rect = outer.getBoundingClientRect();
    const vh = typeof window !== 'undefined' ? window.innerHeight || 840 : 840;
    const visibleBelow = Math.max(260, vh - Math.max(0, rect.top) + 40);
    const heightCap = Math.min(maxAnimatedHeight, visibleBelow);

    if (open) {
      setKeepingMounted(true);
      const wasClosed = phaseRef.current === 'closed';
      const startH = wasClosed ? 0 : Math.max(0, rect.height);

      outer.style.transition = 'none';
      outer.style.overflow = 'hidden';
      outer.style.height = 'auto';
      const measuredH = inner.scrollHeight || outer.scrollHeight;
      const targetH = Math.min(measuredH, heightCap);

      if (targetH <= 0) {
        phaseRef.current = 'open';
        outer.style.height = 'auto';
        outer.style.overflow = 'visible';
        inner.style.transition = 'none';
        inner.style.opacity = '1';
        inner.style.transform = 'translateY(0)';
        return;
      }

      phaseRef.current = 'opening';
      outer.style.height = `${startH}px`;
      inner.style.transition = 'none';
      if (startH === 0) {
        inner.style.opacity = '0';
        inner.style.transform = 'translateY(-6px)';
      }
      // 强制提交初始帧，避免浏览器合并样式跳过过渡
      void outer.offsetHeight;

      outer.style.willChange = 'height';
      inner.style.willChange = 'opacity, transform';
      outer.style.transition = `height ${EXPAND_MS}ms cubic-bezier(0.22, 1, 0.36, 1)`;
      inner.style.transition = `opacity ${EXPAND_MS - 30}ms ease, transform ${EXPAND_MS}ms cubic-bezier(0.22, 1, 0.36, 1)`;

      outer.style.height = `${targetH}px`;
      inner.style.opacity = '1';
      inner.style.transform = 'translateY(0)';

      const finishExpand = () => {
        clearTimer();
        if (!openRef.current || !outerRef.current || !innerRef.current) return;
        phaseRef.current = 'open';
        outerRef.current.style.transition = 'none';
        outerRef.current.style.height = 'auto';
        outerRef.current.style.overflow = 'visible';
        outerRef.current.style.willChange = 'auto';
        innerRef.current.style.transition = 'none';
        innerRef.current.style.willChange = 'auto';
      };

      const onEnd = (ev: TransitionEvent) => {
        if (ev.target === outer && ev.propertyName === 'height') {
          outer.removeEventListener('transitionend', onEnd);
          finishExpand();
        }
      };
      outer.addEventListener('transitionend', onEnd);
      timerRef.current = window.setTimeout(() => {
        outer.removeEventListener('transitionend', onEnd);
        finishExpand();
      }, EXPAND_MS + 40);

      return () => {
        outer.removeEventListener('transitionend', onEnd);
        clearTimer();
      };
    }

    // 收起：从当前视口内可见高度顺滑收至 0，随后卸载内部 DOM
    const liveH = rect.height > 0 ? rect.height : inner.scrollHeight;
    const startH = Math.min(liveH, heightCap);

    if (startH <= 0) {
      phaseRef.current = 'closed';
      setKeepingMounted(false);
      return;
    }

    phaseRef.current = 'closing';
    outer.style.transition = 'none';
    outer.style.overflow = 'hidden';
    outer.style.height = `${startH}px`;
    inner.style.transition = 'none';
    void outer.offsetHeight;

    outer.style.willChange = 'height';
    inner.style.willChange = 'opacity, transform';
    outer.style.transition = `height ${COLLAPSE_MS}ms cubic-bezier(0.4, 0, 0.2, 1)`;
    inner.style.transition = `opacity ${COLLAPSE_MS - 30}ms ease, transform ${COLLAPSE_MS}ms cubic-bezier(0.4, 0, 0.2, 1)`;

    outer.style.height = '0px';
    inner.style.opacity = '0';
    inner.style.transform = 'translateY(-6px)';

    const finishCollapse = () => {
      clearTimer();
      if (openRef.current) return;
      phaseRef.current = 'closed';
      if (outerRef.current) outerRef.current.style.willChange = 'auto';
      if (innerRef.current) innerRef.current.style.willChange = 'auto';
      setKeepingMounted(false);
    };

    const onEnd = (ev: TransitionEvent) => {
      if (ev.target === outer && ev.propertyName === 'height') {
        outer.removeEventListener('transitionend', onEnd);
        finishCollapse();
      }
    };
    outer.addEventListener('transitionend', onEnd);
    timerRef.current = window.setTimeout(() => {
      outer.removeEventListener('transitionend', onEnd);
      finishCollapse();
    }, COLLAPSE_MS + 40);

    return () => {
      outer.removeEventListener('transitionend', onEnd);
      clearTimer();
    };
  }, [open, maxAnimatedHeight]);

  if (!shouldRender) return null;

  return (
    <div ref={outerRef} className="wa-collapse-outer">
      <div ref={innerRef} className="wa-collapse-inner">
        {children}
      </div>
    </div>
  );
};
