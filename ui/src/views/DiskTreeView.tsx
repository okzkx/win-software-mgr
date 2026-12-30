import React, { useCallback, useEffect, useState } from 'react';
import type { WinAtlasTransport } from '../transport/types';
import type {
  DiskTreeNodeDto,
  LocalDriveInfo,
  SelectedTarget,
  VolumeSummaryDto,
} from '../types';
import { formatBytes, formatCount } from '../utils/format';

export interface TreeLocateRequest {
  nonce: number;
  volumeIdx: number;
  nodeId: number;
  ancestorIds: number[];
}

interface DiskTreeViewProps {
  transport: WinAtlasTransport;
  revision: number;
  volumes: VolumeSummaryDto[];
  availableDrives: LocalDriveInfo[];
  selectedTarget: SelectedTarget | null;
  locateRequest: TreeLocateRequest | null;
  onSelectTarget: (target: SelectedTarget) => void;
  onJumpToApp: (appId: string) => void;
  onToggleDriveAndScan: (driveRoot: string) => void;
  onContextMenuTreeNode?: (e: React.MouseEvent, node: DiskTreeNodeDto) => void;
}

interface FlatTreeRow {
  node: DiskTreeNodeDto;
  depth: number;
  expanded: boolean;
}

export const DiskTreeView: React.FC<DiskTreeViewProps> = ({
  transport,
  revision,
  volumes,
  availableDrives,
  selectedTarget,
  locateRequest,
  onSelectTarget,
  onJumpToApp,
  onToggleDriveAndScan,
  onContextMenuTreeNode,
}) => {
  const [selectedVolIdx, setSelectedVolIdx] = useState(0);
  const [rootNode, setRootNode] = useState<DiskTreeNodeDto | null>(null);
  const [childrenMap, setChildrenMap] = useState<Record<number, DiskTreeNodeDto[]>>({});
  const [expandedSet, setExpandedSet] = useState<Set<number>>(() => new Set([0]));
  const [searchQuery, setSearchQuery] = useState('');
  const [searchHits, setSearchHits] = useState<DiskTreeNodeDto[]>([]);
  const [loadingNodeId, setLoadingNodeId] = useState<number | null>(null);

  const safeVolIdx = Math.min(selectedVolIdx, Math.max(0, volumes.length - 1));
  const activeVol = volumes[safeVolIdx] ?? null;

  const loadChildren = useCallback(
    async (volIdx: number, nodeId: number) => {
      setLoadingNodeId(nodeId);
      try {
        const res = await transport.getDiskTreeChildren(volIdx, nodeId, 300);
        if (nodeId === 0 && res.parentNode) {
          setRootNode(res.parentNode);
        }
        setChildrenMap((prev) => ({ ...prev, [nodeId]: res.children }));
      } finally {
        setLoadingNodeId((cur) => (cur === nodeId ? null : cur));
      }
    },
    [transport],
  );

  // 卷切换或重算 revision 时重新拉取根与当前已展开节点
  useEffect(() => {
    if (!activeVol) {
      setRootNode(null);
      setChildrenMap({});
      return;
    }
    setChildrenMap({});
    setExpandedSet(new Set([0]));
    void loadChildren(safeVolIdx, 0);
  }, [activeVol?.rootPath, safeVolIdx, revision, loadChildren]);

  // 响应外部「目录树定位」跳转：切卷并按序展开全部祖先节点
  useEffect(() => {
    if (!locateRequest || volumes.length === 0) return;
    setSelectedVolIdx(locateRequest.volumeIdx);
    setSearchQuery('');
    const chain = Array.from(new Set([0, ...locateRequest.ancestorIds]));
    setExpandedSet(new Set(chain));
    void (async () => {
      const nextMap: Record<number, DiskTreeNodeDto[]> = {};
      for (const ancId of chain) {
        try {
          const res = await transport.getDiskTreeChildren(locateRequest.volumeIdx, ancId, 400);
          if (ancId === 0 && res.parentNode) setRootNode(res.parentNode);
          nextMap[ancId] = res.children;
        } catch {
          // 忽略单个失效节点
        }
      }
      setChildrenMap((prev) => ({ ...prev, ...nextMap }));
    })();
  }, [locateRequest, transport, volumes.length]);

  // 卷内即时搜索
  useEffect(() => {
    const trimmed = searchQuery.trim();
    if (!trimmed || !activeVol) {
      setSearchHits([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void transport.searchDiskTree(safeVolIdx, trimmed, 200).then((res) => {
        if (!cancelled) setSearchHits(res.hits);
      });
    }, 140);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [searchQuery, activeVol, safeVolIdx, transport]);

  const toggleExpand = (node: DiskTreeNodeDto) => {
    if (!node.isDir || !node.hasChildren) return;
    setExpandedSet((prev) => {
      const next = new Set(prev);
      if (next.has(node.nodeId)) {
        next.delete(node.nodeId);
      } else {
        next.add(node.nodeId);
        if (!childrenMap[node.nodeId]) {
          void loadChildren(safeVolIdx, node.nodeId);
        }
      }
      return next;
    });
  };

  if (!activeVol) {
    return (
      <div className="wa-scroll-pane" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <div style={{ maxWidth: 680, textAlign: 'center', display: 'flex', flexDirection: 'column', gap: 12 }}>
          <h2 style={{ margin: 0, fontSize: 17 }}>尚未勾选全盘索引盘符</h2>
          <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)' }}>
            勾选任意本地固定磁盘即可构建百万级紧凑归属目录树（自动跳过目录联接、硬链接去重并保证全盘 0 B 守恒）。
          </div>
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit, minmax(230px, 1fr))',
              gap: 12,
              marginTop: 6,
            }}
          >
            {availableDrives.map((d) => {
              const ratio = d.total_bytes > 0 ? (d.used_bytes / d.total_bytes) * 100 : 0;
              return (
                <div key={d.root_path} className="wa-card" style={{ textAlign: 'left' }}>
                  <div className="wa-card-header">
                    <span style={{ fontWeight: 700, fontSize: 14 }}>
                      {d.root_path} {d.label || '本地磁盘'}
                    </span>
                    <span className="wa-badge is-info">{d.file_system || 'NTFS'}</span>
                  </div>
                  <div className="wa-micro-bar" style={{ width: '100%', height: 6 }}>
                    <div
                      className="wa-micro-bar-fill"
                      style={{
                        width: `${Math.min(100, Math.max(3, ratio))}%`,
                        background: ratio > 85 ? 'var(--st-danger)' : 'var(--accent)',
                      }}
                    />
                  </div>
                  <div className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                    已用 {formatBytes(d.used_bytes)} / {formatBytes(d.total_bytes)}
                  </div>
                  <button
                    type="button"
                    className="wa-btn wa-btn-primary"
                    style={{ justifyContent: 'center' }}
                    onClick={() => onToggleDriveAndScan(d.root_path)}
                  >
                    勾选并索引 {d.root_path}
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    );
  }

  const cons = activeVol.conservation;
  const totalScanned = Math.max(1, cons.scanned_total_bytes);
  const selectedNodeId =
    selectedTarget?.kind === 'tree_node' && selectedTarget.volumeIdx === safeVolIdx
      ? selectedTarget.nodeId
      : null;

  // 展平当前可见树行（按需展开，不遍历未打开的百万级子树）
  const flatRows: FlatTreeRow[] = [];
  if (rootNode) {
    const visit = (node: DiskTreeNodeDto, depth: number) => {
      const expanded = node.isDir && expandedSet.has(node.nodeId);
      flatRows.push({ node, depth, expanded });
      if (expanded) {
        const kids = childrenMap[node.nodeId];
        if (kids) {
          for (const child of kids) {
            visit(child, depth + 1);
          }
        }
      }
    };
    visit(rootNode, 0);
  }

  const isSearchMode = searchQuery.trim().length > 0;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      <div className="wa-pane-header">
        <div className="wa-pane-header-top">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <h2 className="wa-pane-title">全盘归属目录树</h2>
            <span
              className={`wa-badge ${cons.conservation_error_bytes === 0 ? 'is-ok' : 'is-danger'}`}
            >
              {cons.conservation_error_bytes === 0 ? '全盘字节守恒 0 B 误差' : '存在守恒差额'}
            </span>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <input
              className="wa-input"
              style={{ width: 210 }}
              placeholder={`在 ${activeVol.rootPath} 中搜索文件或目录...`}
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
            />
            <div className="wa-chip-group">
              {volumes.map((v) => (
                <button
                  key={v.rootPath}
                  type="button"
                  className={`wa-chip ${v.volumeIdx === safeVolIdx ? 'is-active' : ''}`}
                  onClick={() => setSelectedVolIdx(v.volumeIdx)}
                >
                  {v.rootPath} · {formatBytes(v.conservation.scanned_total_bytes)} (
                  {formatCount(v.totalNodes)})
                </button>
              ))}
            </div>
          </div>
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 14, fontSize: 11.5, color: 'var(--fg-secondary)' }}>
          <span>
            已归属应用 {((cons.attributed_bytes / totalScanned) * 100).toFixed(1)}% (
            <strong className="wa-mono">{formatBytes(cons.attributed_bytes)}</strong>)
          </span>
          <span>
            非应用文件 {((cons.non_app_bytes / totalScanned) * 100).toFixed(1)}% (
            <strong className="wa-mono">{formatBytes(cons.non_app_bytes)}</strong>)
          </span>
          <span>
            系统回收站 {((cons.recycle_bin_bytes / totalScanned) * 100).toFixed(1)}% (
            <strong className="wa-mono">{formatBytes(cons.recycle_bin_bytes)}</strong>)
          </span>
          <span>
            无权限目录 {activeVol.accessDeniedDirs} 处 · 硬链接省{' '}
            <strong className="wa-mono">{formatBytes(activeVol.hardlinkSavedBytes)}</strong> ·
            便携晋升 {cons.promoted_portable_apps} 个
          </span>
        </div>
      </div>

      <div className="wa-list-scroll" style={{ gap: 4 }}>
        {isSearchMode ? (
          searchHits.length === 0 ? (
            <div style={{ padding: 28, textAlign: 'center', color: 'var(--fg-muted)' }}>
              在 {activeVol.rootPath} 中未找到匹配 “{searchQuery.trim()}” 的文件或目录。
            </div>
          ) : (
            searchHits.map((hit) => (
              <div
                key={hit.nodeId}
                role="button"
                tabIndex={0}
                className={`wa-row-card ${selectedNodeId === hit.nodeId ? 'is-selected' : ''}`}
                onClick={() =>
                  onSelectTarget({
                    kind: 'tree_node',
                    volumeIdx: safeVolIdx,
                    nodeId: hit.nodeId,
                  })
                }
                onContextMenu={(e) => onContextMenuTreeNode?.(e, hit)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    onSelectTarget({
                      kind: 'tree_node',
                      volumeIdx: safeVolIdx,
                      nodeId: hit.nodeId,
                    });
                  }
                }}
              >
                <div className="wa-row-main">
                  <div className="wa-row-top">
                    <span className="wa-dot" style={{ background: hit.badgeHex }} />
                    <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                      {hit.name}
                    </span>
                    <span
                      className="wa-badge"
                      style={{
                        color: hit.badgeHex,
                        background: `color-mix(in srgb, ${hit.badgeHex} 12%, transparent)`,
                      }}
                    >
                      {hit.badgeText}
                    </span>
                  </div>
                  <div className="wa-row-sub wa-mono">{hit.fullPath}</div>
                </div>
                <span className="wa-size-num">{formatBytes(hit.sizeBytes)}</span>
              </div>
            ))
          )
        ) : (
          flatRows.map(({ node, depth, expanded }) => {
            const arrow = !node.isDir
              ? '·'
              : !node.hasChildren
                ? '○'
                : loadingNodeId === node.nodeId
                  ? '…'
                  : expanded
                    ? '▾'
                    : '▸';
            return (
              <div
                key={node.nodeId}
                role="button"
                tabIndex={0}
                className={`wa-tree-row ${selectedNodeId === node.nodeId ? 'is-selected' : ''}`}
                onClick={() =>
                  onSelectTarget({
                    kind: 'tree_node',
                    volumeIdx: safeVolIdx,
                    nodeId: node.nodeId,
                  })
                }
                onContextMenu={(e) => onContextMenuTreeNode?.(e, node)}
                onDoubleClick={() => toggleExpand(node)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    toggleExpand(node);
                  }
                }}
              >
                <div className="wa-tree-left" style={{ paddingLeft: Math.min(depth, 12) * 18 }}>
                  <button
                    type="button"
                    className="wa-tree-expander"
                    onClick={(e) => {
                      e.stopPropagation();
                      toggleExpand(node);
                      onSelectTarget({
                        kind: 'tree_node',
                        volumeIdx: safeVolIdx,
                        nodeId: node.nodeId,
                      });
                    }}
                    aria-label={expanded ? '折叠目录' : '展开目录'}
                  >
                    {arrow}
                  </button>
                  <span className="wa-dot" style={{ background: node.badgeHex }} />
                  <span
                    className="wa-row-title"
                    style={{
                      fontSize: 12.5,
                      fontWeight: node.isDir ? 600 : 400,
                      color: node.isAccessDenied ? 'var(--fg-muted)' : undefined,
                    }}
                  >
                    {node.name}
                  </span>
                  {node.boundaryHint && <span className="wa-badge">{node.boundaryHint}</span>}
                </div>

                <div className="wa-tree-right">
                  <button
                    type="button"
                    className="wa-badge"
                    style={{
                      color: node.badgeHex,
                      background: `color-mix(in srgb, ${node.badgeHex} 12%, transparent)`,
                      cursor: node.jumpAppId ? 'pointer' : 'default',
                    }}
                    title={node.jumpAppId ? '点击跳转到所属应用详情' : undefined}
                    onClick={(e) => {
                      if (node.jumpAppId) {
                        e.stopPropagation();
                        onJumpToApp(node.jumpAppId);
                      }
                    }}
                  >
                    {node.badgeText}
                  </button>
                  <div className="wa-micro-bar wa-hide-sm" style={{ width: 58 }}>
                    <div
                      className="wa-micro-bar-fill"
                      style={{
                        width: `${Math.max(node.ratioOfParent > 0 ? 4 : 0, node.ratioOfParent * 100)}%`,
                        background: node.badgeHex,
                      }}
                    />
                  </div>
                  <span className="wa-size-num" style={{ minWidth: 74, textAlign: 'right' }}>
                    {formatBytes(node.sizeBytes)}
                  </span>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
