import './styles/fonts.css';
import './styles/theme.css';
import './styles/app.css';
import React from 'react';
import { createRoot } from 'react-dom/client';
import { WinAtlasWorkbench } from './App';
import {
  BrowserFallbackHostBridge,
  isTauriRuntime,
  TauriHostBridge,
} from './host/tauriHostBridge';
import { BrowserPreviewTransport } from './transport/browserPreviewTransport';
import { TauriTransport } from './transport/tauriTransport';

const rootEl = document.getElementById('root');
if (rootEl) {
  const isTauri = isTauriRuntime();
  const hostBridge = isTauri ? new TauriHostBridge() : new BrowserFallbackHostBridge();
  const transport = isTauri ? new TauriTransport() : new BrowserPreviewTransport();
  createRoot(rootEl).render(
    <React.StrictMode>
      <WinAtlasWorkbench transport={transport} hostBridge={hostBridge} />
    </React.StrictMode>,
  );
}
