#!/usr/bin/env node
/**
 * 电脑应用管理（WinAtlas / win-software-mgr）发版辅助脚本：
 *   node scripts/release.mjs bump <version>
 *   node scripts/release.mjs verify [tagOrVersion]
 *   node scripts/release.mjs notes <version> [--out <path>]
 *   node scripts/release.mjs manifest <version> <distDir> [--repo okzkx/win-software-mgr]
 */
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..');
const DEFAULT_REPO = 'okzkx/win-software-mgr';
const PRODUCT_PREFIX = 'WinAtlas';

const SEMVER_RE =
  /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/;

function cleanVersion(input) {
  const trimmed = String(input ?? '').trim().replace(/^[vV]/, '');
  if (!SEMVER_RE.test(trimmed)) {
    throw new Error(`无效的 SemVer 版本号："${input}"（示例：0.2.0 或 0.3.0-beta.1）`);
  }
  return trimmed;
}

function isPrerelease(version) {
  const m = SEMVER_RE.exec(version);
  return Boolean(m && m[4]);
}

function readUtf8(relOrAbs) {
  const full = path.isAbsolute(relOrAbs) ? relOrAbs : path.join(root, relOrAbs);
  return fs.readFileSync(full, 'utf8');
}

function writeUtf8(relOrAbs, content) {
  const full = path.isAbsolute(relOrAbs) ? relOrAbs : path.join(root, relOrAbs);
  fs.mkdirSync(path.dirname(full), { recursive: true });
  fs.writeFileSync(full, content, 'utf8');
}

function readCargoPackageVersion(relPath) {
  const text = readUtf8(relPath);
  const pkgMatch = text.match(/\[package\][\s\S]*?(?=\r?\n\[|$)/);
  if (!pkgMatch) {
    throw new Error(`${relPath} 缺少 [package] 段`);
  }
  const verMatch = pkgMatch[0].match(/^\s*version\s*=\s*"([^"]+)"/m);
  if (!verMatch) {
    throw new Error(`${relPath} 的 [package] 段缺少 version 字段`);
  }
  return verMatch[1];
}

function writeCargoPackageVersion(relPath, nextVersion) {
  const text = readUtf8(relPath);
  const pkgMatch = text.match(/(\[package\][\s\S]*?)(?=\r?\n\[|$)/);
  if (!pkgMatch) {
    throw new Error(`${relPath} 缺少 [package] 段`);
  }
  const updatedSection = pkgMatch[1].replace(
    /^(\s*version\s*=\s*")([^"]+)(")/m,
    `$1${nextVersion}$3`,
  );
  if (updatedSection === pkgMatch[1] && readCargoPackageVersion(relPath) !== nextVersion) {
    throw new Error(`未能更新 ${relPath} 中的版本号`);
  }
  const updated =
    text.slice(0, pkgMatch.index) + updatedSection + text.slice(pkgMatch.index + pkgMatch[1].length);
  writeUtf8(relPath, updated);
}

function readJsonVersion(relPath) {
  const obj = JSON.parse(readUtf8(relPath));
  if (!obj.version) {
    throw new Error(`${relPath} 缺少 version 字段`);
  }
  return String(obj.version);
}

function writeJsonVersion(relPath, nextVersion) {
  const raw = readUtf8(relPath);
  const updated = raw.replace(/^(\s*"version"\s*:\s*")([^"]+)(")/m, `$1${nextVersion}$3`);
  const parsed = JSON.parse(updated);
  if (parsed.version !== nextVersion) {
    throw new Error(`未能更新 ${relPath} 中的 version 字段`);
  }
  writeUtf8(relPath, updated);
}

function parseChangelog(markdown) {
  const entries = [];
  const lines = markdown.replace(/\r\n/g, '\n').split('\n');
  let current = null;
  for (const line of lines) {
    const m = line.match(
      /^##\s+\[?v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)\]?(?:\s*[-–—]\s*(\d{4}-\d{2}-\d{2}))?\s*$/,
    );
    if (m) {
      if (current) {
        current.notes = current.lines.join('\n').trim();
        delete current.lines;
        entries.push(current);
      }
      current = {
        version: m[1],
        date: m[2] ?? '',
        lines: [],
      };
      continue;
    }
    if (current) {
      current.lines.push(line);
    }
  }
  if (current) {
    current.notes = current.lines.join('\n').trim();
    delete current.lines;
    entries.push(current);
  }
  return entries;
}

function sha256File(filePath) {
  const hash = crypto.createHash('sha256');
  const buf = fs.readFileSync(filePath);
  hash.update(buf);
  return {
    sha256: hash.digest('hex').toLowerCase(),
    size: buf.length,
  };
}

const VERSION_FILES = [
  { path: 'package.json', type: 'json' },
  { path: 'Cargo.toml', type: 'cargo' },
  { path: 'src-tauri/Cargo.toml', type: 'cargo' },
  { path: 'src-tauri/tauri.conf.json', type: 'json' },
  { path: 'plugin.json', type: 'json' },
];

function cmdBump(rawVersion) {
  const nextVersion = cleanVersion(rawVersion);
  for (const f of VERSION_FILES) {
    const prev = f.type === 'json' ? readJsonVersion(f.path) : readCargoPackageVersion(f.path);
    if (f.type === 'json') {
      writeJsonVersion(f.path, nextVersion);
    } else {
      writeCargoPackageVersion(f.path, nextVersion);
    }
    console.log(`[release:bump] ${f.path}: ${prev} -> ${nextVersion}`);
  }
}

function cmdVerify(expectedRaw) {
  const expected = expectedRaw ? cleanVersion(expectedRaw) : null;
  const versions = {};
  for (const f of VERSION_FILES) {
    versions[f.path] = f.type === 'json' ? readJsonVersion(f.path) : readCargoPackageVersion(f.path);
  }

  const unique = new Set(Object.values(versions));
  if (unique.size !== 1) {
    const detail = Object.entries(versions)
      .map(([k, v]) => `  - ${k}: ${v}`)
      .join('\n');
    throw new Error(`五处版本号不一致，请先运行 node scripts/release.mjs bump <ver>：\n${detail}`);
  }
  const actual = cleanVersion(Object.values(versions)[0]);
  if (expected && actual !== expected) {
    throw new Error(`当前工程版本为 ${actual}，与目标版本 ${expected} 不一致`);
  }

  const tauriConf = JSON.parse(readUtf8('src-tauri/tauri.conf.json'));
  const bundle = tauriConf?.bundle;
  if (!bundle || bundle.active !== true || !Array.isArray(bundle.targets) || !bundle.targets.includes('nsis')) {
    throw new Error('src-tauri/tauri.conf.json 中 bundle 必须开启 active: true 且 targets 包含 "nsis"');
  }
  const nsis = bundle?.windows?.nsis;
  if (!nsis || nsis.installMode !== 'both') {
    throw new Error('src-tauri/tauri.conf.json 中 bundle.windows.nsis.installMode 必须为 "both"');
  }
  if (!Array.isArray(nsis.languages) || !nsis.languages.includes('SimpChinese')) {
    throw new Error('src-tauri/tauri.conf.json 中 bundle.windows.nsis.languages 必须包含 "SimpChinese"');
  }
  if (nsis.displayLanguageSelector !== false) {
    throw new Error('src-tauri/tauri.conf.json 中 bundle.windows.nsis.displayLanguageSelector 必须为 false');
  }

  const changelogPath = path.join(root, 'CHANGELOG.md');
  if (!fs.existsSync(changelogPath)) {
    throw new Error('缺少根目录 CHANGELOG.md');
  }
  const entries = parseChangelog(readUtf8('CHANGELOG.md'));
  const matched = entries.find((e) => e.version === actual);
  if (!matched || !matched.notes) {
    throw new Error(`CHANGELOG.md 缺少版本 [${actual}] 的更新说明段落`);
  }

  console.log(
    `[release:verify] 通过：version=${actual} (${isPrerelease(actual) ? 'beta/prerelease' : 'stable'}), nsis=both+SimpChinese, changelog=ok`,
  );
}

function cmdNotes(rawVersion, args) {
  const ver = cleanVersion(rawVersion);
  const outIdx = args.indexOf('--out');
  const outPath = outIdx >= 0 ? args[outIdx + 1] : null;
  const entries = parseChangelog(readUtf8('CHANGELOG.md'));
  const matched = entries.find((e) => e.version === ver);
  if (!matched || !matched.notes) {
    throw new Error(`CHANGELOG.md 中未找到版本 ${ver} 的更新说明`);
  }
  const body = matched.notes + '\n';
  if (outPath) {
    writeUtf8(outPath, body);
    console.log(`[release:notes] 已写入 ${outPath}`);
  } else {
    process.stdout.write(body);
  }
}

function cmdManifest(rawVersion, distDirArg, args) {
  const ver = cleanVersion(rawVersion);
  if (!distDirArg) {
    throw new Error('缺少产物目录参数：node scripts/release.mjs manifest <version> <distDir>');
  }
  const distDir = path.isAbsolute(distDirArg) ? distDirArg : path.join(root, distDirArg);
  if (!fs.existsSync(distDir)) {
    throw new Error(`产物目录不存在：${distDir}`);
  }
  const repoIdx = args.indexOf('--repo');
  const repo = repoIdx >= 0 && args[repoIdx + 1] ? args[repoIdx + 1].trim() : DEFAULT_REPO;
  const tag = `v${ver}`;
  const prerelease = isPrerelease(ver);

  const installerName = `${PRODUCT_PREFIX}_${ver}_x64-setup.exe`;
  const portableName = `${PRODUCT_PREFIX}_${ver}_x64.exe`;
  const mcpCliName = 'win-software-mgr-mcp.exe';

  const installerPath = path.join(distDir, installerName);
  if (!fs.existsSync(installerPath)) {
    throw new Error(`未在 ${distDir} 中找到 NSIS 安装包：${installerName}`);
  }

  const candidateArtifacts = [installerName, portableName, mcpCliName];

  const checksumLines = [];
  const digests = {};
  for (const name of candidateArtifacts) {
    const full = path.join(distDir, name);
    if (!fs.existsSync(full)) continue;
    const info = sha256File(full);
    digests[name] = info;
    checksumLines.push(`${info.sha256}  ${name}`);
  }

  const installerInfo = digests[installerName];
  const sumsPath = path.join(distDir, 'SHA256SUMS.txt');
  writeUtf8(sumsPath, checksumLines.join('\n') + '\n');

  const allEntries = parseChangelog(readUtf8('CHANGELOG.md'));
  const currentEntry = allEntries.find((e) => e.version === ver);
  const currentNotes = currentEntry?.notes || `电脑应用管理（WinAtlas）v${ver} 正式发布。`;
  const releases = allEntries
    .filter((e) => prerelease || !isPrerelease(e.version))
    .slice(0, 8)
    .map((e) => ({
      version: e.version,
      date: e.date || new Date().toISOString().slice(0, 10),
      notes: e.notes,
    }));

  if (!releases.some((r) => r.version === ver)) {
    releases.unshift({
      version: ver,
      date: new Date().toISOString().slice(0, 10),
      notes: currentNotes,
    });
  }

  const downloadUrl = `https://github.com/${repo}/releases/download/${tag}/${installerName}`;
  const releaseUrl = `https://github.com/${repo}/releases/tag/${tag}`;
  const platformEntry = {
    url: downloadUrl,
    filename: installerName,
    sha256: installerInfo.sha256,
    size: installerInfo.size,
  };

  const manifest = {
    version: ver,
    pub_date: new Date().toISOString(),
    notes: currentNotes,
    release_url: releaseUrl,
    releases,
    platforms: {
      'windows-x86_64-nsis': platformEntry,
      'windows-x86_64': platformEntry,
    },
  };

  const manifestFile = prerelease ? 'beta.json' : 'latest.json';
  const manifestPath = path.join(distDir, manifestFile);
  writeUtf8(manifestPath, JSON.stringify(manifest, null, 2) + '\n');

  const releaseNotesBody = [
    currentNotes,
    '',
    '### 下载说明与校验和（Windows x64 / SHA-256）',
    '',
    `- **NSIS 安装包（推荐，简体中文，支持安装时自由选择当前用户或所有用户系统目录）**：\`${installerName}\``,
    ...(digests[portableName]
      ? [`- **绿色便携版（免安装单文件，双击即用）**：\`${portableName}\``]
      : []),
    ...(digests[mcpCliName]
      ? [`- **纯 Rust 无头 CLI & MCP 服务（含 22 项 AI 磁盘治理工具与命令行诊断）**：\`${mcpCliName}\``]
      : []),
    '',
    '```text',
    ...checksumLines,
    '```',
    '',
  ].join('\n');
  const notesPath = path.join(distDir, 'release-notes.md');
  writeUtf8(notesPath, releaseNotesBody);

  console.log('[release:manifest] 已生成：');
  console.log(`  - ${manifestPath}`);
  console.log(`  - ${sumsPath}`);
  console.log(`  - ${notesPath}`);
  console.log(`  - NSIS SHA-256: ${installerInfo.sha256} (${(installerInfo.size / 1048576).toFixed(2)} MiB)`);
}

function main() {
  const [, , cmd, ...rest] = process.argv;
  switch (cmd) {
    case 'bump':
      if (!rest[0]) throw new Error('用法：node scripts/release.mjs bump <version>');
      cmdBump(rest[0]);
      break;
    case 'verify':
      cmdVerify(rest[0]);
      break;
    case 'notes':
      if (!rest[0]) throw new Error('用法：node scripts/release.mjs notes <version> [--out <file>]');
      cmdNotes(rest[0], rest.slice(1));
      break;
    case 'manifest':
      cmdManifest(rest[0], rest[1], rest.slice(2));
      break;
    default:
      console.error(
        '用法：\n' +
          '  node scripts/release.mjs bump <version>\n' +
          '  node scripts/release.mjs verify [tagOrVersion]\n' +
          '  node scripts/release.mjs notes <version> [--out <path>]\n' +
          '  node scripts/release.mjs manifest <version> <distDir> [--repo okzkx/win-software-mgr]',
      );
      process.exit(1);
  }
}

try {
  main();
} catch (err) {
  console.error(`[release] 失败：${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
}
