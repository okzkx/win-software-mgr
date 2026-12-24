import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { open } from '@tauri-apps/plugin-dialog';
import { clampZoom } from '../utils/format';
import type { HostBridge, HostThemeMode } from './types';

export function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    Boolean((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__)
  );
}

/**
 * Tauri 桌面宿主桥接（全工程唯一允许直接调用 `@tauri-apps/api/window` 与 `plugin-dialog` 的前端文件）。
 */
export class TauriHostBridge implements HostBridge {
  readonly hostKind = 'tauri' as const;
  readonly shortcutProfile = 'desktop_full' as const;
  readonly canControlWindow = true;
  readonly canToggleTheme = true;
  readonly canZoomUi = true;
  readonly canPickDirectory = true;

  constructor() {
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.host = 'tauri';
    }
  }

  async minimizeWindow(): Promise<void> {
    await getCurrentWindow().minimize();
  }

  async toggleMaximizeWindow(): Promise<void> {
    await getCurrentWindow().toggleMaximize();
  }

  async closeWindow(): Promise<void> {
    try {
      await getCurrentWindow().close();
    } catch {
      await invoke('force_close_window');
    }
  }

  subscribeWindowMaximized(cb: (maximized: boolean) => void): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const win = getCurrentWindow();

    const sync = () => {
      void win
        .isMaximized()
        .then((m) => {
          if (!disposed) cb(m);
        })
        .catch(() => {});
    };

    sync();
    void win
      .onResized(() => {
        if (!disposed) sync();
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }

  async setUiZoom(zoom: number): Promise<number> {
    const clamped = clampZoom(zoom);
    return invoke<number>('set_ui_zoom', { zoom: clamped });
  }

  async pickDirectory(title = '选择要纳入扫描的目录'): Promise<string | null> {
    const picked = await open({
      directory: true,
      multiple: false,
      title,
    });
    if (typeof picked === 'string' && picked.trim().length > 0) {
      return picked.trim();
    }
    return null;
  }

  getHostThemeMode(): HostThemeMode | null {
    return null;
  }

  subscribeHostThemeMode(): () => void {
    return () => {};
  }
}

/** 独立浏览器预览兜底桥接（开发调试或单测使用） */
export class BrowserFallbackHostBridge implements HostBridge {
  readonly hostKind = 'browser' as const;
  readonly shortcutProfile = 'desktop_full' as const;
  readonly canControlWindow = false;
  readonly canToggleTheme = true;
  readonly canZoomUi = false;
  readonly canPickDirectory = false;

  constructor() {
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.host = 'browser';
    }
  }

  async minimizeWindow(): Promise<void> {}
  async toggleMaximizeWindow(): Promise<void> {}
  async closeWindow(): Promise<void> {}
  subscribeWindowMaximized(): () => void {
    return () => {};
  }
  async setUiZoom(zoom: number): Promise<number> {
    return clampZoom(zoom);
  }
  async pickDirectory(): Promise<string | null> {
    return null;
  }
  getHostThemeMode(): HostThemeMode | null {
    return null;
  }
  subscribeHostThemeMode(): () => void {
    return () => {};
  }
}
