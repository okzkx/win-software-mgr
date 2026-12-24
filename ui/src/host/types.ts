export type HostKind = 'tauri' | 'mcp' | 'browser';
export type HostThemeMode = 'light' | 'dark';

export interface HostBridge {
  readonly hostKind: HostKind;
  readonly shortcutProfile: 'desktop_full' | 'embedded_safe';
  readonly canControlWindow: boolean;
  readonly canToggleTheme: boolean;
  readonly canZoomUi: boolean;
  readonly canPickDirectory: boolean;

  minimizeWindow(): Promise<void>;
  toggleMaximizeWindow(): Promise<void>;
  closeWindow(): Promise<void>;
  subscribeWindowMaximized(cb: (maximized: boolean) => void): () => void;

  setUiZoom(zoom: number): Promise<number>;
  pickDirectory(title?: string): Promise<string | null>;

  getHostThemeMode(): HostThemeMode | null;
  subscribeHostThemeMode(cb: (mode: HostThemeMode) => void): () => void;
}
