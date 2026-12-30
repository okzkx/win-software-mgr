import React, { useEffect, useRef, useState } from 'react';
import type { WinAtlasTransport } from '../transport/types';
import type {
  AppInspectorDto,
  CategoryMetaDto,
  FileUnitInspectorDto,
  FunctionCategory,
  NonAppCategory,
  NonAppCategoryMetaDto,
  SelectedTarget,
  TreeNodeInspectorDto,
} from '../types';
import { formatBytes, formatCount, formatTimestamp } from '../utils/format';
import { AppIcon } from './AppIcon';
import { copyTextSafely } from './ContextMenu';
import { IconTrash } from './Icons';

interface InspectorPanelProps {
  width: number;
  transport: WinAtlasTransport;
  revision: number;
  selectedTarget: SelectedTarget | null;
  functionCategories: CategoryMetaDto[];
  nonAppCategories: NonAppCategoryMetaDto[];
  onSelectTarget: (target: SelectedTarget) => void;
  onLocatePath: (path: string) => void;
  onRevealPath: (path: string) => void;
  onOpenInTerminal: (path: string) => void;
  onLaunchApp: (exePath: string) => void;
  onOverrideAppFunction: (appId: string, cat: FunctionCategory) => Promise<void>;
  onClearAppFunctionOverride: (appId: string) => Promise<void>;
  onSetAppNote: (appId: string, note: string | null) => Promise<void>;
  onOverridePathApp: (path: string, appId: string) => Promise<void>;
  onOverridePathNonApp: (path: string, cat: NonAppCategory) => Promise<void>;
  onClearPathOverride: (path: string) => Promise<void>;
  onToggleContainerDir: (path: string) => Promise<void>;
  onPreviewCleanup: (paths: string[]) => Promise<void>;
  onNotify?: (msg: string) => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  width,
  transport,
  revision,
  selectedTarget,
  functionCategories,
  nonAppCategories,
  onSelectTarget,
  onLocatePath,
  onRevealPath,
  onOpenInTerminal,
  onLaunchApp,
  onOverrideAppFunction,
  onClearAppFunctionOverride,
  onSetAppNote,
  onOverridePathApp,
  onOverridePathNonApp,
  onClearPathOverride,
  onToggleContainerDir,
  onPreviewCleanup,
  onNotify,
}) => {
  const [appDetail, setAppDetail] = useState<AppInspectorDto | null>(null);
  const [unitDetail, setUnitDetail] = useState<FileUnitInspectorDto | null>(null);
  const [treeDetail, setTreeDetail] = useState<TreeNodeInspectorDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [noteDraft, setNoteDraft] = useState('');
  const [copiedPathKey, setCopiedPathKey] = useState<string | null>(null);
  const [noteSavedFlash, setNoteSavedFlash] = useState(false);
  const copyTimerRef = useRef<number | null>(null);
  const noteTimerRef = useRef<number | null>(null);

  useEffect(() => {
    setCopiedPathKey(null);
    setNoteSavedFlash(false);
  }, [selectedTarget]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      if (noteTimerRef.current !== null) window.clearTimeout(noteTimerRef.current);
    };
  }, []);

  const handleCopyPath = async (key: string, path: string) => {
    const ok = await copyTextSafely(path);
    if (ok) {
      setCopiedPathKey(key);
      onNotify?.(`已复制路径：${path}`);
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = window.setTimeout(() => setCopiedPathKey(null), 1400);
    } else {
      onNotify?.('复制路径失败，请手动复制下方路径代码块');
    }
  };

  const handleSaveNote = async (appId: string) => {
    await onSetAppNote(appId, noteDraft.trim() || null);
    setNoteSavedFlash(true);
    if (noteTimerRef.current !== null) window.clearTimeout(noteTimerRef.current);
    noteTimerRef.current = window.setTimeout(() => setNoteSavedFlash(false), 1400);
  };

  useEffect(() => {
    let cancelled = false;
    setError(null);
    if (!selectedTarget) {
      setAppDetail(null);
      setUnitDetail(null);
      setTreeDetail(null);
      return;
    }

    setLoading(true);
    const load = async () => {
      try {
        if (selectedTarget.kind === 'app') {
          const dto = await transport.inspectApp(selectedTarget.appId);
          if (!cancelled) {
            setAppDetail(dto);
            setUnitDetail(null);
            setTreeDetail(null);
            setNoteDraft(dto.userNote ?? '');
          }
        } else if (selectedTarget.kind === 'file_unit') {
          const dto = await transport.inspectFileUnit(selectedTarget.unitId);
          if (!cancelled) {
            setUnitDetail(dto);
            setAppDetail(null);
            setTreeDetail(null);
          }
        } else {
          const dto = await transport.inspectTreeNode(
            selectedTarget.volumeIdx,
            selectedTarget.nodeId,
          );
          if (!cancelled) {
            setTreeDetail(dto);
            setAppDetail(null);
            setUnitDetail(null);
          }
        }
      } catch (e) {
        if (!cancelled) {
          setError(e instanceof Error ? e.message : String(e));
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [transport, revision, selectedTarget]);

  if (!selectedTarget) {
    return (
      <aside className="wa-inspector" style={{ width }} aria-label="右侧检视器">
        <div className="wa-insp-section" style={{ marginTop: 'auto', marginBottom: 'auto' }}>
          <div className="wa-insp-heading">选择任意应用或文件查看详情</div>
          <div style={{ fontSize: 12, color: 'var(--fg-secondary)', lineHeight: 1.65 }}>
            • 点击应用：查看主程序、用户数据、缓存分布、只读卸载/搬家建议，并一键调整功能分类。
            <br />• 点击文件单元或目录树节点：查看完整归属证据链，支持手工纠偏、标记多应用容器目录或发起两阶段回收站安全清理预览。
          </div>
        </div>
      </aside>
    );
  }

  if (loading && !appDetail && !unitDetail && !treeDetail) {
    return (
      <aside className="wa-inspector" style={{ width }} aria-label="右侧检视器">
        <div style={{ padding: 20, textAlign: 'center', color: 'var(--fg-muted)' }}>
          正在读取归属详情...
        </div>
      </aside>
    );
  }

  if (error) {
    return (
      <aside className="wa-inspector" style={{ width }} aria-label="右侧检视器">
        <div className="wa-insp-section">
          <div className="wa-insp-heading">无法加载检视详情</div>
          <div style={{ fontSize: 12, color: 'var(--st-danger)' }}>{error}</div>
        </div>
      </aside>
    );
  }

  // ------------------------------------------------------------------------
  // 1. 应用检视器
  // ------------------------------------------------------------------------
  if (appDetail) {
    const openPath = appDetail.installLocation || appDetail.executablePath;
    return (
      <aside className="wa-inspector" style={{ width }} aria-label="应用详情检视器">
        <div className="wa-insp-section">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <AppIcon
              transport={transport}
              revision={revision}
              appId={appDetail.id}
              name={appDetail.name}
              accentHex={appDetail.accentHex}
              size={32}
            />
            <span style={{ fontSize: 15, fontWeight: 700, wordBreak: 'break-word' }}>
              {appDetail.name}
            </span>
          </div>
          <div className="wa-chip-group">
            <span
              className="wa-badge"
              style={{
                color: appDetail.accentHex,
                background: `color-mix(in srgb, ${appDetail.accentHex} 12%, transparent)`,
              }}
            >
              {appDetail.functionLabel}
            </span>
            <span className="wa-badge">{appDetail.installSourceLabel}</span>
            {appDetail.version && <span className="wa-badge">v{appDetail.version}</span>}
            {appDetail.functionOverridden && <span className="wa-badge is-ok">用户手动分类</span>}
            {appDetail.missingInstallDir && (
              <span className="wa-badge is-danger">安装目录已失效</span>
            )}
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)' }}>
            发行商：{appDetail.publisher || '未知'} · 分类依据：{appDetail.functionReason}
          </div>
          {appDetail.installLocation && (
            <div className="wa-code-block">{appDetail.installLocation}</div>
          )}

          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 2 }}>
            {openPath && (
              <button
                type="button"
                className="wa-btn wa-btn-active-soft wa-btn-sm"
                onClick={() => onRevealPath(openPath)}
              >
                打开安装目录
              </button>
            )}
            {openPath && (
              <button
                type="button"
                className="wa-btn wa-btn-sm"
                onClick={() => onOpenInTerminal(openPath)}
              >
                打开终端
              </button>
            )}
            {openPath && (
              <button
                type="button"
                className={`wa-btn wa-btn-sm ${copiedPathKey === `app:${appDetail.id}` ? 'wa-btn-ok-flash' : ''}`}
                style={{ minWidth: 74, justifyContent: 'center' }}
                onClick={() => void handleCopyPath(`app:${appDetail.id}`, openPath)}
              >
                {copiedPathKey === `app:${appDetail.id}` ? '✓ 已复制' : '复制路径'}
              </button>
            )}
            {openPath && (
              <button
                type="button"
                className="wa-btn wa-btn-sm"
                onClick={() => onLocatePath(openPath)}
              >
                目录树定位
              </button>
            )}
            {appDetail.executablePath && (
              <button
                type="button"
                className="wa-btn wa-btn-sm"
                onClick={() => onLaunchApp(appDetail.executablePath!)}
              >
                启动程序
              </button>
            )}
            {appDetail.functionOverridden && (
              <button
                type="button"
                className="wa-btn wa-btn-sm wa-btn-subtle"
                onClick={() => void onClearAppFunctionOverride(appDetail.id)}
              >
                恢复自动分类
              </button>
            )}
          </div>
        </div>

        {/* 占用与角色拆分 */}
        <div className="wa-insp-section">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span className="wa-insp-heading">归属磁盘占用</span>
            <span className="wa-mono" style={{ fontSize: 15, fontWeight: 700 }}>
              {formatBytes(appDetail.displayBytes)}
            </span>
          </div>
          <div style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
            共关联 {appDetail.attributedUnitCount} 个单元 ·{' '}
            {formatCount(appDetail.attributedFileCount)} 个文件
            {appDetail.estimatedRegistryBytes
              ? ` · 注册表估算 ${formatBytes(appDetail.estimatedRegistryBytes)}`
              : ''}
          </div>
          {appDetail.roleBreakdown.map((rb) => (
            <div
              key={rb.roleLabel}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 8,
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5 }}>
                <span className="wa-dot" style={{ width: 6, height: 6, background: rb.accentHex }} />
                <span>{rb.roleLabel}</span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <div className="wa-micro-bar" style={{ width: 66 }}>
                  <div
                    className="wa-micro-bar-fill"
                    style={{ width: `${Math.max(4, rb.ratio * 100)}%`, background: rb.accentHex }}
                  />
                </div>
                <span className="wa-mono" style={{ fontSize: 11, minWidth: 64, textAlign: 'right' }}>
                  {formatBytes(rb.bytes)}
                </span>
              </div>
            </div>
          ))}
        </div>

        {/* 只读卸载与瘦身搬家建议 */}
        <div className="wa-insp-section">
          <div className="wa-insp-heading">卸载与应用内瘦身建议（只读参考）</div>
          <div style={{ fontSize: 11.5, color: 'var(--fg-secondary)', lineHeight: 1.55 }}>
            {appDetail.advice.uninstall_command_suggestion}
          </div>
          {appDetail.advice.winget_alternative && (
            <div className="wa-code-block">Winget：{appDetail.advice.winget_alternative}</div>
          )}
          {appDetail.advice.in_app_cleanup_guide && (
            <div style={{ fontSize: 11.5, color: 'var(--st-warn)' }}>
              应用内清理：{appDetail.advice.in_app_cleanup_guide}
            </div>
          )}
          {appDetail.advice.cross_drive_migration_advice && (
            <div style={{ fontSize: 11.5, color: 'var(--accent)' }}>
              跨盘搬家：{appDetail.advice.cross_drive_migration_advice}
            </div>
          )}
        </div>

        {/* 12 类功能改判 + 备注 */}
        <div className="wa-insp-section">
          <div className="wa-insp-heading">调整功能分类（立即生效并写入规则）</div>
          <div className="wa-chip-group">
            {functionCategories.map((cat) => (
              <button
                key={cat.id}
                type="button"
                className={`wa-chip ${appDetail.functionCategory === cat.id ? 'is-active' : ''}`}
                onClick={() => void onOverrideAppFunction(appDetail.id, cat.id)}
              >
                {cat.shortLabel}
              </button>
            ))}
          </div>
          <div style={{ display: 'flex', gap: 6, marginTop: 4 }}>
            <input
              className="wa-input"
              style={{ flex: 1 }}
              placeholder="可选：为该应用添加个人备注..."
              value={noteDraft}
              onChange={(e) => setNoteDraft(e.target.value)}
            />
            <button
              type="button"
              className={`wa-btn wa-btn-sm ${noteSavedFlash ? 'wa-btn-ok-flash' : ''}`}
              style={{ minWidth: 74, justifyContent: 'center' }}
              onClick={() => void handleSaveNote(appDetail.id)}
            >
              {noteSavedFlash ? '✓ 已保存' : '保存备注'}
            </button>
          </div>
        </div>

        {/* 归属于此应用的目录单元 */}
        <div className="wa-insp-section">
          <div className="wa-insp-heading">
            归属于本应用的目录与文件（{appDetail.ownedUnits.length}）
          </div>
          {appDetail.ownedUnits.length === 0 ? (
            <div style={{ fontSize: 11.5, color: 'var(--fg-muted)' }}>
              暂未在当前扫描根中匹配到独立目录，可在「Git 快照与范围」中添加自定义目录或全盘盘符。
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
              {appDetail.ownedUnits.map((u) => (
                <button
                  key={u.id}
                  type="button"
                  className="wa-row-card"
                  style={{ padding: '7px 9px' }}
                  onClick={() => onSelectTarget({ kind: 'file_unit', unitId: u.id })}
                >
                  <div className="wa-row-main">
                    <div className="wa-row-top">
                      <span
                        className="wa-badge"
                        style={{
                          color: u.roleHex,
                          background: `color-mix(in srgb, ${u.roleHex} 12%, transparent)`,
                        }}
                      >
                        {u.roleLabel}
                      </span>
                      <span className="wa-row-title" style={{ fontSize: 12 }}>
                        {u.name}
                      </span>
                    </div>
                    <div className="wa-row-sub">
                      {u.confidence}% · {u.evidence}
                    </div>
                  </div>
                  <span className="wa-size-num" style={{ fontSize: 11.5 }}>
                    {formatBytes(u.sizeBytes)}
                  </span>
                </button>
              ))}
            </div>
          )}
        </div>
      </aside>
    );
  }

  // ------------------------------------------------------------------------
  // 2. 文件单元检视器
  // ------------------------------------------------------------------------
  if (unitDetail) {
    return (
      <aside className="wa-inspector" style={{ width }} aria-label="文件单元检视器">
        <div className="wa-insp-section">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span className="wa-dot" style={{ width: 10, height: 10, background: unitDetail.accentHex }} />
            <span style={{ fontSize: 15, fontWeight: 700, wordBreak: 'break-word' }}>
              {unitDetail.name}
            </span>
          </div>
          <div className="wa-chip-group">
            <span className="wa-badge">{unitDetail.isDir ? '目录单元' : '独立文件'}</span>
            <span className="wa-badge">{unitDetail.rootLabel}</span>
            {unitDetail.isGitRepo && <span className="wa-badge is-ok">Git 仓库</span>}
            {unitDetail.hasManualOverride && <span className="wa-badge is-ok">手动规则</span>}
          </div>
          <div className="wa-code-block">{unitDetail.path}</div>
          <div className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-secondary)' }}>
            {formatBytes(unitDetail.sizeBytes)} · {formatCount(unitDetail.fileCount)} 文件 ·{' '}
            {formatCount(unitDetail.dirCount)} 子目录 · {formatTimestamp(unitDetail.modifiedTimestamp)}
          </div>

          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
            <button
              type="button"
              className="wa-btn wa-btn-active-soft wa-btn-sm"
              onClick={() => onRevealPath(unitDetail.path)}
            >
              资源管理器定位
            </button>
            <button
              type="button"
              className="wa-btn wa-btn-sm"
              onClick={() => onOpenInTerminal(unitDetail.path)}
            >
              打开终端
            </button>
            <button
              type="button"
              className={`wa-btn wa-btn-sm ${copiedPathKey === `unit:${unitDetail.id}` ? 'wa-btn-ok-flash' : ''}`}
              style={{ minWidth: 74, justifyContent: 'center' }}
              onClick={() => void handleCopyPath(`unit:${unitDetail.id}`, unitDetail.path)}
            >
              {copiedPathKey === `unit:${unitDetail.id}` ? '✓ 已复制' : '复制路径'}
            </button>
            <button
              type="button"
              className="wa-btn wa-btn-sm"
              onClick={() => onLocatePath(unitDetail.path)}
            >
              目录树定位
            </button>
            {unitDetail.linkedAppId && (
              <button
                type="button"
                className="wa-btn wa-btn-sm"
                onClick={() => onSelectTarget({ kind: 'app', appId: unitDetail.linkedAppId! })}
              >
                查看所属应用
              </button>
            )}
            {unitDetail.hasManualOverride && (
              <button
                type="button"
                className="wa-btn wa-btn-sm wa-btn-subtle"
                onClick={() => void onClearPathOverride(unitDetail.path)}
              >
                恢复自动判定
              </button>
            )}
            <button
              type="button"
              className="wa-btn wa-btn-danger wa-btn-sm"
              onClick={() => void onPreviewCleanup([unitDetail.path])}
            >
              <IconTrash size={12} />
              <span>安全清理预览</span>
            </button>
          </div>
        </div>

        <div className="wa-insp-section">
          <div className="wa-insp-heading">{unitDetail.ownerTitle}</div>
          <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>{unitDetail.ownerDesc}</div>
          <div style={{ fontSize: 11.5, color: 'var(--fg-muted)' }}>{unitDetail.ownerHint}</div>
        </div>

        {unitDetail.topFiles.length > 0 && (
          <div className="wa-insp-section">
            <div className="wa-insp-heading">内部代表性大文件样本</div>
            {unitDetail.topFiles.slice(0, 6).map((f) => (
              <div
                key={f.relative_path}
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  gap: 8,
                  fontSize: 11.5,
                }}
              >
                <span className="wa-mono" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {f.relative_path}
                </span>
                <span className="wa-mono" style={{ flexShrink: 0, color: 'var(--fg-secondary)' }}>
                  {formatBytes(f.size_bytes)}
                </span>
              </div>
            ))}
          </div>
        )}

        <div className="wa-insp-section">
          <div className="wa-insp-heading">手动归入非应用分类</div>
          <div className="wa-chip-group">
            {nonAppCategories.map((cat) => (
              <button
                key={cat.id}
                type="button"
                className={`wa-chip ${unitDetail.nonAppCategory === cat.id ? 'is-active' : ''}`}
                onClick={() => void onOverridePathNonApp(unitDetail.path, cat.id)}
              >
                {cat.shortLabel}
              </button>
            ))}
          </div>
        </div>

        {unitDetail.candidateApps.length > 0 && (
          <div className="wa-insp-section">
            <div className="wa-insp-heading">手动归属到已有应用</div>
            <div className="wa-chip-group">
              {unitDetail.candidateApps.map((cand) => (
                <button
                  key={cand.id}
                  type="button"
                  className={`wa-chip ${unitDetail.linkedAppId === cand.id ? 'is-active' : ''}`}
                  onClick={() => void onOverridePathApp(unitDetail.path, cand.id)}
                >
                  <AppIcon
                    transport={transport}
                    revision={revision}
                    appId={cand.id}
                    name={cand.name}
                    accentHex={cand.accentHex}
                    size={16}
                  />
                  <span>{cand.name}</span>
                </button>
              ))}
            </div>
          </div>
        )}
      </aside>
    );
  }

  // ------------------------------------------------------------------------
  // 3. 全盘目录树节点检视器
  // ------------------------------------------------------------------------
  if (treeDetail) {
    return (
      <aside className="wa-inspector" style={{ width }} aria-label="目录树节点检视器">
        <div className="wa-insp-section">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span className="wa-dot" style={{ width: 10, height: 10, background: treeDetail.accentHex }} />
            <span style={{ fontSize: 15, fontWeight: 700, wordBreak: 'break-word' }}>
              {treeDetail.name}
            </span>
          </div>
          <div className="wa-chip-group">
            <span className="wa-badge">{treeDetail.isDir ? '目录节点' : '单个文件'}</span>
            {treeDetail.boundaryLabel && <span className="wa-badge is-info">{treeDetail.boundaryLabel}</span>}
            {treeDetail.fingerprintLabel && <span className="wa-badge">{treeDetail.fingerprintLabel}</span>}
            {treeDetail.isContainerDir && <span className="wa-badge is-warn">多应用容器目录</span>}
            {treeDetail.hasManualOverride && <span className="wa-badge is-ok">手动规则</span>}
          </div>
          <div className="wa-code-block">{treeDetail.fullPath}</div>
          <div className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-secondary)' }}>
            {formatBytes(treeDetail.sizeBytes)} · {formatCount(treeDetail.fileCount)} 文件 ·{' '}
            {formatCount(treeDetail.dirCount)} 子目录 · {formatTimestamp(treeDetail.modifiedTimestamp)}
          </div>

          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
            <button
              type="button"
              className="wa-btn wa-btn-active-soft wa-btn-sm"
              onClick={() => onRevealPath(treeDetail.fullPath)}
            >
              资源管理器定位
            </button>
            <button
              type="button"
              className="wa-btn wa-btn-sm"
              onClick={() => onOpenInTerminal(treeDetail.fullPath)}
            >
              打开终端
            </button>
            <button
              type="button"
              className={`wa-btn wa-btn-sm ${copiedPathKey === `tree:${treeDetail.fullPath}` ? 'wa-btn-ok-flash' : ''}`}
              style={{ minWidth: 74, justifyContent: 'center' }}
              onClick={() => void handleCopyPath(`tree:${treeDetail.fullPath}`, treeDetail.fullPath)}
            >
              {copiedPathKey === `tree:${treeDetail.fullPath}` ? '✓ 已复制' : '复制路径'}
            </button>
            {treeDetail.linkedAppId && (
              <button
                type="button"
                className="wa-btn wa-btn-sm"
                onClick={() => onSelectTarget({ kind: 'app', appId: treeDetail.linkedAppId! })}
              >
                查看所属应用
              </button>
            )}
            {treeDetail.isDir && (
              <button
                type="button"
                className="wa-btn wa-btn-sm"
                onClick={() => void onToggleContainerDir(treeDetail.fullPath)}
              >
                {treeDetail.isContainerDir ? '取消容器标记' : '标为多应用容器'}
              </button>
            )}
            {treeDetail.hasManualOverride && (
              <button
                type="button"
                className="wa-btn wa-btn-sm wa-btn-subtle"
                onClick={() => void onClearPathOverride(treeDetail.fullPath)}
              >
                恢复自动判定
              </button>
            )}
            {!treeDetail.isAccessDenied && !treeDetail.isRecycleBin && (
              <button
                type="button"
                className="wa-btn wa-btn-danger wa-btn-sm"
                onClick={() => void onPreviewCleanup([treeDetail.fullPath])}
              >
                <IconTrash size={12} />
                <span>安全清理预览</span>
              </button>
            )}
          </div>
        </div>

        <div className="wa-insp-section">
          <div className="wa-insp-heading">{treeDetail.ownerTitle}</div>
          <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>{treeDetail.ownerDesc}</div>
        </div>

        <div className="wa-insp-section">
          <div className="wa-insp-heading">完整归属证据链</div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            {treeDetail.evidenceChain.map((line, i) => (
              <div
                key={i}
                style={{
                  fontSize: 11.5,
                  color: 'var(--fg-secondary)',
                  padding: '5px 8px',
                  borderRadius: 5,
                  background: 'var(--code-bg)',
                  wordBreak: 'break-all',
                }}
              >
                {line}
              </div>
            ))}
          </div>
        </div>

        {!treeDetail.isAccessDenied && !treeDetail.isRecycleBin && (
          <>
            <div className="wa-insp-section">
              <div className="wa-insp-heading">手动归入非应用分类</div>
              <div className="wa-chip-group">
                {nonAppCategories.map((cat) => (
                  <button
                    key={cat.id}
                    type="button"
                    className={`wa-chip ${treeDetail.nonAppCategory === cat.id ? 'is-active' : ''}`}
                    onClick={() => void onOverridePathNonApp(treeDetail.fullPath, cat.id)}
                  >
                    {cat.shortLabel}
                  </button>
                ))}
              </div>
            </div>

            {treeDetail.candidateApps.length > 0 && (
              <div className="wa-insp-section">
                <div className="wa-insp-heading">手动归属到已有应用</div>
                <div className="wa-chip-group">
                  {treeDetail.candidateApps.map((cand) => (
                    <button
                      key={cand.id}
                      type="button"
                      className={`wa-chip ${treeDetail.linkedAppId === cand.id ? 'is-active' : ''}`}
                      onClick={() => void onOverridePathApp(treeDetail.fullPath, cand.id)}
                    >
                      <AppIcon
                        transport={transport}
                        revision={revision}
                        appId={cand.id}
                        name={cand.name}
                        accentHex={cand.accentHex}
                        size={16}
                      />
                      <span>{cand.name}</span>
                    </button>
                  ))}
                </div>
              </div>
            )}
          </>
        )}
      </aside>
    );
  }

  return null;
};
