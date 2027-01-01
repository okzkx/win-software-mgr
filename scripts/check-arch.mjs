#!/usr/bin/env node
/**
 * WinAtlas 架构边界自动化守护脚本：
 * 1. 根 Cargo.toml 与纯 Rust src/** 严禁引入任何 tauri 或 gpui 依赖/引用；
 * 2. 前端 ui/src/** 仅允许 transport/ 与 host/tauriHostBridge.ts 导入 @tauri-apps/*；
 * 3. src-tauri/tauri.conf.json 必须配置 decorations: false、shadow: true 与 font-src 'self' data:；
 * 4. src-tauri/capabilities/default.json 必须显式包含无边框标题栏、安全关窗与原生缩放必配权限。
 */
import fs from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..');
const errors = [];

function walk(dir, extFilter) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walk(full, extFilter));
    } else if (!extFilter || extFilter.some((e) => entry.name.endsWith(e))) {
      out.push(full);
    }
  }
  return out;
}

// 1. 根 Cargo.toml 严禁依赖 tauri 或 gpui
const rootCargo = fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8');
if (/^\s*(tauri|gpui)[\w-]*\s*=/m.test(rootCargo)) {
  errors.push('根 Cargo.toml 不得直接依赖 tauri 或 gpui crate（须保持纯 Rust 核心零耦合）');
}

// 2. 纯 Rust src/ 严禁引用 tauri:: / gpui::
for (const rsFile of walk(path.join(root, 'src'), ['.rs'])) {
  const codeOnly = fs
    .readFileSync(rsFile, 'utf8')
    .split(/\r?\n/)
    .filter((line) => !line.trimStart().startsWith('//'))
    .join('\n');
  if (/\b(tauri|gpui)::|\buse\s+(tauri|gpui)\b|extern\s+crate\s+(tauri|gpui)\b/.test(codeOnly)) {
    errors.push(`纯 Rust 核心文件存在禁止的 GUI 框架引用：${path.relative(root, rsFile)}`);
  }
}

// 3. 前端仅允许 transport/* 与 host/tauriHostBridge.ts 导入 @tauri-apps/*
for (const uiFile of walk(path.join(root, 'ui/src'), ['.ts', '.tsx'])) {
  const rel = path.normalize(path.relative(root, uiFile)).replace(/\\/g, '/');
  if (
    rel.startsWith('ui/src/transport/') ||
    rel === 'ui/src/transport.ts' ||
    rel === 'ui/src/host/tauriHostBridge.ts' ||
    rel.endsWith('.test.ts') ||
    rel.endsWith('.test.tsx')
  ) {
    continue;
  }
  const content = fs.readFileSync(uiFile, 'utf8');
  if (/from\s+['"]@tauri-apps\//.test(content) || /import\s*\(\s*['"]@tauri-apps\//.test(content)) {
    errors.push(`禁止在传输/宿主桥接层外直接导入 @tauri-apps/*：${rel}`);
  }
}

// 4. tauri.conf.json 与 capabilities 必备项校验
const tauriConf = JSON.parse(
  fs.readFileSync(path.join(root, 'src-tauri/tauri.conf.json'), 'utf8'),
);
const mainWin = tauriConf?.app?.windows?.[0];
if (!mainWin || mainWin.decorations !== false || mainWin.shadow !== true) {
  errors.push('src-tauri/tauri.conf.json 主窗口必须配置 decorations: false 且 shadow: true');
}
const csp = String(tauriConf?.app?.security?.csp ?? '');
if (!csp.includes("font-src 'self' data:")) {
  errors.push("src-tauri/tauri.conf.json CSP 必须显式放行 font-src 'self' data:");
}

const bundle = tauriConf?.bundle;
if (!bundle || bundle.active !== true || !Array.isArray(bundle.targets) || !bundle.targets.includes('nsis')) {
  errors.push('src-tauri/tauri.conf.json bundle 必须开启 active: true 且 targets 包含 "nsis"');
}
const nsis = bundle?.windows?.nsis;
if (!nsis || nsis.installMode !== 'both' || !Array.isArray(nsis.languages) || !nsis.languages.includes('SimpChinese')) {
  errors.push('src-tauri/tauri.conf.json bundle.windows.nsis 必须配置 installMode: "both" 且包含 SimpChinese');
}
if (nsis && nsis.displayLanguageSelector !== false) {
  errors.push('src-tauri/tauri.conf.json bundle.windows.nsis.displayLanguageSelector 建议设为 false（默认直接进入简体中文向导）');
}

// 5. theme.css 三主题与 SEP-1865 防漂白派生红线
const themeCss = fs.readFileSync(path.join(root, 'ui/src/styles/theme.css'), 'utf8');
if (!themeCss.includes("[data-theme='clean_white']")) {
  errors.push("ui/src/styles/theme.css 必须提供 clean_white 浅白模式主题");
}
const lightBlockMatch = themeCss.match(/\.wa-root,\s*\.wa-root\[data-theme='light'\]\s*\{([\s\S]*?)\}/);
if (lightBlockMatch) {
  const lightBody = lightBlockMatch[1];
  for (const prop of ['--bg-topbar', '--bg-rail']) {
    const lineMatch = lightBody.match(new RegExp(`${prop}:[^;]+;`));
    if (
      lineMatch &&
      (lineMatch[0].includes('--bg-surface') || lineMatch[0].includes('--color-background-secondary'))
    ) {
      errors.push(`ui/src/styles/theme.css 暖纸主题 ${prop} 严禁绑定 --bg-surface / --color-background-secondary（防 MCP 宿主漂白）`);
    }
  }
}

const caps = JSON.parse(
  fs.readFileSync(path.join(root, 'src-tauri/capabilities/default.json'), 'utf8'),
);
const permNames = new Set(
  (caps.permissions ?? []).map((p) => (typeof p === 'string' ? p : p?.identifier)),
);
for (const req of [
  'core:window:allow-start-dragging',
  'core:window:allow-minimize',
  'core:window:allow-toggle-maximize',
  'core:window:allow-close',
  'core:window:allow-destroy',
  'core:webview:allow-set-webview-zoom',
]) {
  if (!permNames.has(req)) {
    errors.push(`src-tauri/capabilities/default.json 缺少必配权限：${req}`);
  }
}

if (errors.length > 0) {
  console.error('[check:arch] 架构红线检查失败：');
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

console.log('[check:arch] WinAtlas 纯 Rust 零耦合与 Tauri 窗口权限校验通过');
