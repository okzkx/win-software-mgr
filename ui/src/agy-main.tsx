import './styles/fonts.css';
import './styles/theme.css';
import './styles/app.css';
import React, { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { App as McpApp } from '@modelcontextprotocol/ext-apps';
import { WinAtlasWorkbench } from './App';
import { McpHostBridge } from './host/mcpHostBridge';
import { McpAppTransport } from './transport/mcpAppTransport';
import type { ActiveViewId } from './types';

function parseViewHint(raw: unknown): ActiveViewId | null {
  if (typeof raw !== 'string') return null;
  const v = raw.trim().toLowerCase();
  if (v === 'overview' || v === 'apps' || v === 'non_app' || v === 'files' || v === 'tree' || v === 'git') {
    return v;
  }
  return null;
}

const WinAtlasMcpAppShell: React.FC = () => {
  const [ready, setReady] = useState<{
    transport: McpAppTransport;
    hostBridge: McpHostBridge;
  } | null>(null);
  const [initialView, setInitialView] = useState<ActiveViewId | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    let bridge: McpHostBridge | null = null;
    let pendingCtx: ReturnType<McpApp['getHostContext']> | null = null;

    const app = new McpApp(
      {
        name: 'WinAtlas',
        version: '0.2.0',
      },
      {},
    );

    // 严格遵守 SEP-1865 顺序：在 app.connect() 之前注册全部宿主回调
    app.ontoolinput = (params) => {
      if (disposed) return;
      const v = parseViewHint((params?.arguments as Record<string, unknown> | undefined)?.initialView);
      if (v) setInitialView(v);
    };

    app.ontoolresult = (res) => {
      if (disposed) return;
      const sc = res?.structuredContent as Record<string, unknown> | undefined;
      const v = parseViewHint(sc?.initialView);
      if (v) setInitialView(v);
    };

    app.onhostcontextchanged = (ctx) => {
      if (disposed) return;
      if (bridge) {
        bridge.applyHostContext(ctx);
      } else {
        pendingCtx = ctx;
      }
    };

    const standalone = typeof window !== 'undefined' && window.parent === window;
    let timeoutId: number | null = null;
    if (standalone) {
      timeoutId = window.setTimeout(() => {
        if (!disposed) {
          setError(
            '当前页面直接运行在独立标签页中，未连接到 app-platform 或 Antigravity MCP App 宿主。请在 app-platform 或 Antigravity 中打开「WinAtlas · 视界清册」。',
          );
        }
      }, 2500);
    }

    void app
      .connect()
      .then(() => {
        if (timeoutId !== null) window.clearTimeout(timeoutId);
        if (disposed) return;
        const hostBridge = new McpHostBridge(app);
        bridge = hostBridge;
        if (pendingCtx) {
          hostBridge.applyHostContext(pendingCtx);
          pendingCtx = null;
        }
        const transport = new McpAppTransport(app);
        setReady({ transport, hostBridge });
      })
      .catch((err) => {
        if (timeoutId !== null) window.clearTimeout(timeoutId);
        if (disposed) return;
        setError(`连接 MCP App 宿主失败：${err instanceof Error ? err.message : String(err)}`);
      });

    return () => {
      disposed = true;
      if (timeoutId !== null) window.clearTimeout(timeoutId);
    };
  }, []);

  if (error) {
    return (
      <div
        className="wa-root"
        data-theme="light"
        style={{ alignItems: 'center', justifyContent: 'center', padding: 24 }}
      >
        <div className="wa-card" style={{ maxWidth: 460 }}>
          <div className="wa-card-title">WinAtlas · 视界清册 (MCP App)</div>
          <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)' }}>{error}</div>
        </div>
      </div>
    );
  }

  if (!ready) {
    return (
      <div
        className="wa-root"
        data-theme="light"
        style={{ alignItems: 'center', justifyContent: 'center', fontSize: 13, color: 'var(--fg-secondary)' }}
      >
        正在连接 WinAtlas 本地纯 Rust 服务...
      </div>
    );
  }

  return (
    <WinAtlasWorkbench
      transport={ready.transport}
      hostBridge={ready.hostBridge}
      initialViewOverride={initialView}
    />
  );
};

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <React.StrictMode>
      <WinAtlasMcpAppShell />
    </React.StrictMode>,
  );
}
