import {
  applyDocumentTheme,
  applyHostFonts,
  applyHostStyleVariables,
  type App as McpApp,
} from '@modelcontextprotocol/ext-apps';
import type { HostBridge, HostThemeMode } from './types';

type McpHostContext = ReturnType<McpApp['getHostContext']>;

/**
 * SEP-1865 MCP App 宿主桥接（同时服务 `app-platform` 右侧直显与 Antigravity Global / Aux Pane）：
 * - 实时消费 `ui/initialize` 与 `ui/notifications/host-context-changed` 下发的 `--color-*` 与 `--font-*`；
 * - 隐藏冗余窗口三键与本地主题/缩放按钮，防止与宿主主题或外框冲突。
 */
export class McpHostBridge implements HostBridge {
  readonly hostKind = 'mcp' as const;
  readonly shortcutProfile = 'embedded_safe' as const;
  readonly canControlWindow = false;
  readonly canToggleTheme = false;
  readonly canZoomUi = false;
  readonly canPickDirectory = false;

  private lastHostTheme: HostThemeMode | null = null;
  private readonly modeListeners = new Set<(mode: HostThemeMode) => void>();

  constructor(app: McpApp) {
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.host = 'mcp';
    }
    this.applyHostContext(app.getHostContext());
  }

  applyHostContext(ctx: McpHostContext): void {
    if (!ctx) return;
    if (ctx.theme === 'light' || ctx.theme === 'dark') {
      applyDocumentTheme(ctx.theme);
      if (typeof document !== 'undefined') {
        document.documentElement.dataset.theme = ctx.theme;
        document.documentElement.style.colorScheme = ctx.theme;
      }
      this.lastHostTheme = ctx.theme;
      for (const cb of this.modeListeners) {
        cb(ctx.theme);
      }
    }
    if (ctx.styles?.variables) {
      applyHostStyleVariables(ctx.styles.variables);
    }
    const cssFonts = (ctx.styles as { css?: { fonts?: string } } | undefined)?.css?.fonts;
    if (typeof cssFonts === 'string' && cssFonts.trim().length > 0) {
      applyHostFonts(cssFonts);
    }
  }

  async minimizeWindow(): Promise<void> {}
  async toggleMaximizeWindow(): Promise<void> {}
  async closeWindow(): Promise<void> {}
  subscribeWindowMaximized(): () => void {
    return () => {};
  }
  async setUiZoom(zoom: number): Promise<number> {
    return zoom;
  }
  async pickDirectory(): Promise<string | null> {
    return null;
  }

  getHostThemeMode(): HostThemeMode | null {
    return this.lastHostTheme;
  }

  subscribeHostThemeMode(cb: (mode: HostThemeMode) => void): () => void {
    this.modeListeners.add(cb);
    return () => {
      this.modeListeners.delete(cb);
    };
  }
}
