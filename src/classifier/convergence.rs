//! 双向交汇归属引擎：把步骤 2 的全盘紧凑目录树、步骤 3 的自上而下权威锚点库
//! 与 4.1 的自下而上数字签名/结构指纹/目录边界在中间层正式交汇，产出全盘守恒的归属图。

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::{
    KNOWN_APP_DATA_ALIASES, KNOWN_CREDENTIAL_DOT_DIRS, KNOWN_MICROSOFT_SUBSYSTEM_DIRS,
    KNOWN_SYSTEM_DIR_NAMES, KNOWN_TEMP_AND_CACHE_DIR_NAMES, KNOWN_USER_CONFIG_DOT_DIRS,
    is_edr_ransomware_decoy_name,
};
use crate::classifier::boundary::{
    DirectoryBoundaryKind, TreeBoundaryMap, analyze_tree_boundaries, is_regenerable_cache_dir_name,
};
use crate::classifier::fingerprint::StructureFingerprint;
use crate::classifier::function_classifier::classify_app_function;
use crate::classifier::non_app::{VIRTUAL_DISK_EXTENSIONS, is_split_archive_filename};
use crate::format::{contains_ascii_word_boundary, normalize_path_key, slugify_id};
use crate::fs_tree::{FsTree, NO_NODE, NodeId, VolumeAccountingSummary, compute_volume_accounting};
use crate::model::{
    AppRecord, AttributionRole, AttributionSource, FunctionCategory, InstallSource, NonAppCategory,
    UserRules,
};
use crate::scanner::anchors::{
    AuthorityAnchorSet, AuthorityAnchorSource, is_forbidden_system_anchor_path,
};
use crate::scanner::authenticode::extract_software_dna_batch;
use crate::scanner::portable_git::looks_like_installer_filename;

/// 归属图中的去重决策条目标识（每节点只存 4 字节 u32 索引，百万节点仅占 ~4 MB 内存）
pub type DecisionId = u32;

/// 节点在双向交汇归属图中的最终判定结论与完整证据链
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttributionDecision {
    Attributed {
        app_id: String,
        app_name: String,
        function_category: FunctionCategory,
        role: AttributionRole,
        confidence: u8,
        source: AttributionSource,
        evidence: String,
    },
    NonApp {
        category: NonAppCategory,
        confidence: u8,
        reason: String,
        /// 关联默认打开软件（仅作为辅助标注，绝不把个人作品体积计入该软件本体）
        #[serde(default)]
        associated_app: Option<String>,
    },
    AccessDenied {
        reason: String,
    },
    /// Windows 系统回收站（`$Recycle.Bin`）独立状态：不污染应用归属，也不混入普通清理候选
    RecycleBin {
        reason: String,
    },
}

impl AttributionDecision {
    pub fn is_attributed(&self) -> bool {
        matches!(self, Self::Attributed { .. })
    }

    pub fn is_recycle_bin(&self) -> bool {
        matches!(self, Self::RecycleBin { .. })
    }

    pub fn app_id(&self) -> Option<&str> {
        match self {
            Self::Attributed { app_id, .. } => Some(app_id.as_str()),
            _ => None,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Attributed { app_name, .. } => app_name.as_str(),
            Self::NonApp { category, .. } => category.label(),
            Self::AccessDenied { .. } => "系统无权限保护区",
            Self::RecycleBin { .. } => "系统回收站",
        }
    }

    pub fn accent_hex(&self) -> u32 {
        match self {
            Self::Attributed {
                function_category, ..
            } => function_category.accent_hex(),
            Self::NonApp { category, .. } => category.accent_hex(),
            Self::AccessDenied { .. } => 0x78716C,
            Self::RecycleBin { .. } => 0xD97706,
        }
    }
}

/// 卷级字节守恒校验摘要（验证 应用归属 + 非应用分类 + 无权限区 + 系统回收站 == 扫描总量，误差严格为 0 B）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeConservationSummary {
    pub root_path: String,
    pub scanned_total_bytes: u64,
    pub attributed_bytes: u64,
    pub non_app_bytes: u64,
    pub access_denied_bytes: u64,
    #[serde(default)]
    pub recycle_bin_bytes: u64,
    pub conservation_error_bytes: i64,
    pub promoted_portable_apps: usize,
    pub total_decisions: usize,
}

impl VolumeConservationSummary {
    pub fn is_exact(&self) -> bool {
        self.conservation_error_bytes == 0
    }
}

/// 单卷完整双向交汇归属图（面向步骤 5 目录树视图与单文件反查的核心数据结构）
#[derive(Debug, Clone)]
pub struct VolumeAttributionGraph {
    pub tree: FsTree,
    pub accounting: VolumeAccountingSummary,
    pub boundaries: TreeBoundaryMap,
    /// 去重后的决策池
    pub decisions: Vec<AttributionDecision>,
    /// 与 `tree.nodes` 一一对应的决策下标（O(1) 查询任意文件/目录归属）
    pub node_decisions: Vec<DecisionId>,
    /// 守恒核对指标
    pub conservation: VolumeConservationSummary,
}

impl VolumeAttributionGraph {
    pub fn decision_of(&self, id: NodeId) -> Option<&AttributionDecision> {
        let did = *self.node_decisions.get(id as usize)?;
        self.decisions.get(did as usize)
    }

    pub fn boundary_of(&self, id: NodeId) -> Option<DirectoryBoundaryKind> {
        self.boundaries.kind_of(id)
    }

    pub fn fingerprint_of(&self, id: NodeId) -> Option<StructureFingerprint> {
        self.boundaries.fingerprint_of(id)
    }

    /// 针对任意单个节点，构造面向用户检视栏的完整可解释归属证据链
    pub fn explain_node_chain(&self, id: NodeId) -> Vec<String> {
        let mut chain = Vec::new();
        let full_path = self.tree.full_path(id);
        chain.push(format!("磁盘路径：{full_path}"));

        // 向上查找最近的目录边界与结构指纹上下文
        let mut cur = id;
        while cur != NO_NODE {
            if let Some(fp) = self.fingerprint_of(cur) {
                chain.push(format!(
                    "结构指纹：{}（位置 {}）",
                    fp.label(),
                    self.tree.node_name(cur)
                ));
                break;
            }
            cur = self.tree.node(cur).map(|n| n.parent).unwrap_or(NO_NODE);
        }

        let mut b_cur = id;
        while b_cur != NO_NODE {
            if let Some(kind) = self.boundary_of(b_cur)
                && !matches!(kind, DirectoryBoundaryKind::NeutralFolder)
            {
                chain.push(format!(
                    "目录边界：{}（{}）",
                    kind.label(),
                    self.tree.node_name(b_cur)
                ));
                break;
            }
            b_cur = self.tree.node(b_cur).map(|n| n.parent).unwrap_or(NO_NODE);
        }

        if let Some(dec) = self.decision_of(id) {
            match dec {
                AttributionDecision::Attributed {
                    app_name,
                    function_category,
                    role,
                    confidence,
                    source,
                    evidence,
                    ..
                } => {
                    chain.push(format!(
                        "归属结论：{} · {}（{}，置信度 {}%）",
                        app_name,
                        function_category.label(),
                        role.label(),
                        confidence
                    ));
                    chain.push(format!("判定来源：{} — {}", source.label(), evidence));
                }
                AttributionDecision::NonApp {
                    category,
                    confidence,
                    reason,
                    associated_app,
                } => {
                    chain.push(format!(
                        "归属结论：非应用 · {}（置信度 {}%）",
                        category.label(),
                        confidence
                    ));
                    chain.push(format!("判定依据：{reason}"));
                    if let Some(open_with) = associated_app {
                        chain.push(format!(
                            "常用打开软件：{open_with}（仅标注，不计入该软件本体占用）"
                        ));
                    }
                }
                AttributionDecision::AccessDenied { reason } => {
                    chain.push(format!("归属结论：系统无权限保护区（{reason}）"));
                }
                AttributionDecision::RecycleBin { reason } => {
                    chain.push(format!("归属结论：系统回收站（{reason}）"));
                }
            }
        }
        chain
    }

    /// 在百万级紧凑树中按文件名、扩展名、路径片段或归属标签即时检索单文件/目录（支持空格多词 AND 匹配），按相关度与体积降序返回前 `limit` 条
    pub fn search_nodes(&self, query: &str, limit: usize) -> Vec<NodeId> {
        let raw = query.trim().to_ascii_lowercase();
        if raw.is_empty() || limit == 0 {
            return Vec::new();
        }
        let opts = VolumeSearchOptions {
            include_recycle_bin: raw.contains("recycle") || raw.contains("回收站"),
            ..VolumeSearchOptions::default()
        };
        self.search_nodes_filtered(query, &opts, limit)
    }

    /// 先按 `only_files`/`only_dirs`/`min_size_bytes`/回收站排除进行全树过滤，再用有界小顶堆保留全局 Top `limit` 项（绝不先截断后过滤漏掉大户）；
    /// 当 `query` 为空时直接按体积降序返回全卷 Top `limit` 最大文件或目录。
    pub fn search_nodes_filtered(
        &self,
        query: &str,
        opts: &VolumeSearchOptions,
        limit: usize,
    ) -> Vec<NodeId> {
        if limit == 0 || self.tree.len() <= 1 {
            return Vec::new();
        }
        if opts.only_files && opts.only_dirs {
            return Vec::new();
        }

        let raw = query.trim().to_ascii_lowercase();
        let tokens: Vec<String> = raw
            .split_whitespace()
            .filter(|s| !s.is_empty())
            .map(|s| s.replace('/', "\\"))
            .collect();
        let include_recycle =
            opts.include_recycle_bin || raw.contains("recycle") || raw.contains("回收站");
        let any_path_token = tokens.iter().any(|t| t.contains('\\'));
        let single_token = if tokens.len() == 1 {
            Some(tokens[0].as_str())
        } else {
            None
        };

        // 有界小顶堆：堆顶是当前保留集中优先级最低的一条（(exact_rank, size, Reverse(id))），
        // 扫描全树 O(N log limit) 即可保证全局最大项绝不被提前截断漏掉
        let mut heap: BinaryHeap<Reverse<(u8, u64, Reverse<NodeId>)>> =
            BinaryHeap::with_capacity(limit.saturating_add(1));

        for idx in 1..self.tree.len() {
            let id = idx as NodeId;
            let Some(node) = self.tree.node(id) else {
                continue;
            };
            // 先执行低开销前置过滤（类型/体积/回收站）
            if opts.only_files && node.is_dir() {
                continue;
            }
            if opts.only_dirs && !node.is_dir() {
                continue;
            }
            let sz = node.subtree_size;
            if sz < opts.min_size_bytes {
                continue;
            }
            if !include_recycle
                && self
                    .decision_of(id)
                    .is_some_and(AttributionDecision::is_recycle_bin)
            {
                continue;
            }

            // 无关键词模式：直接按体积排行（跳过硬链接已去重 0 字节副本）
            let (matched, exact_rank) = if tokens.is_empty() {
                if !node.is_dir() && node.is_hardlink_deduped() {
                    continue;
                }
                (true, 1u8)
            } else {
                let name_low = self.tree.node_name(id).to_ascii_lowercase();
                if let Some(tok) = single_token
                    && !any_path_token
                {
                    if name_low == tok {
                        (true, 3u8)
                    } else if name_low.contains(tok) {
                        (true, 2u8)
                    } else {
                        let owner_hit = self
                            .decision_of(id)
                            .is_some_and(|dec| decision_matches_token(dec, tok));
                        (owner_hit, 1u8)
                    }
                } else {
                    let mut all_ok = true;
                    let mut full_low: Option<String> = None;
                    let dec = self.decision_of(id);
                    for tok in &tokens {
                        let hit_fast = !tok.contains('\\')
                            && (name_low.contains(tok.as_str())
                                || dec.is_some_and(|d| decision_matches_token(d, tok.as_str())));
                        if hit_fast {
                            continue;
                        }
                        let path_ref = full_low.get_or_insert_with(|| {
                            self.tree.full_path(id).to_ascii_lowercase()
                        });
                        if !path_ref.contains(tok.as_str()) {
                            all_ok = false;
                            break;
                        }
                    }
                    let rank = if all_ok && name_low == raw {
                        3u8
                    } else if all_ok && tokens.iter().all(|t| name_low.contains(t.as_str())) {
                        2u8
                    } else {
                        1u8
                    };
                    (all_ok, rank)
                }
            };

            if matched {
                let key = (exact_rank, sz, Reverse(id));
                if heap.len() < limit {
                    heap.push(Reverse(key));
                } else if let Some(min_top) = heap.peek()
                    && key > min_top.0
                {
                    heap.pop();
                    heap.push(Reverse(key));
                }
            }
        }

        let mut hits: Vec<(u8, u64, Reverse<NodeId>)> =
            heap.into_iter().map(|Reverse(k)| k).collect();
        hits.sort_by(|a, b| b.cmp(a));
        hits.into_iter().map(|(_, _, Reverse(id))| id).collect()
    }
}

fn decision_matches_token(dec: &AttributionDecision, token: &str) -> bool {
    match dec {
        AttributionDecision::Attributed {
            app_name,
            function_category,
            ..
        } => {
            app_name.to_ascii_lowercase().contains(token)
                || function_category.label().to_ascii_lowercase().contains(token)
        }
        AttributionDecision::NonApp {
            category,
            associated_app,
            ..
        } => {
            category.label().to_ascii_lowercase().contains(token)
                || associated_app
                    .as_deref()
                    .is_some_and(|a| a.to_ascii_lowercase().contains(token))
        }
        AttributionDecision::AccessDenied { .. } => "无权限".contains(token),
        AttributionDecision::RecycleBin { .. } => "回收站".contains(token) || "recycle".contains(token),
    }
}

/// 跨盘符百万级单文件检索过滤选项（下沉至截断前执行，支持无关键词 Top 大文件排行）
#[derive(Debug, Clone, Default)]
pub struct VolumeSearchOptions {
    pub only_files: bool,
    pub only_dirs: bool,
    pub min_size_bytes: u64,
    /// 可选盘符前缀过滤（规范化小写如 `d:\`）
    pub drive_prefix: Option<String>,
    pub include_recycle_bin: bool,
}

/// 跨盘符百万级单文件即时反查结果条目
#[derive(Debug, Clone)]
pub struct SingleFileSearchHit {
    pub volume_idx: usize,
    pub node_id: NodeId,
    pub volume_root: String,
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub owner_label: String,
    pub accent_hex: u32,
    pub confidence: u8,
}

/// 在全部已勾选索引的盘符中跨卷检索单个文件或目录，按相关度与体积降序返回前 `limit` 条
pub fn search_all_volumes(
    graphs: &[VolumeAttributionGraph],
    query: &str,
    limit: usize,
) -> Vec<SingleFileSearchHit> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    search_all_volumes_filtered(graphs, query, &VolumeSearchOptions::default(), limit)
}

/// 支持前置过滤（文件/目录/最小体积/盘符/排除回收站）与空关键词 Top N 大文件排行的跨卷检索
pub fn search_all_volumes_filtered(
    graphs: &[VolumeAttributionGraph],
    query: &str,
    opts: &VolumeSearchOptions,
    limit: usize,
) -> Vec<SingleFileSearchHit> {
    if limit == 0 || graphs.is_empty() {
        return Vec::new();
    }
    let q = query.trim();
    let q_low = q.to_ascii_lowercase();
    let per_vol_limit = limit.max(40);
    let mut results: Vec<(u8, SingleFileSearchHit)> = Vec::new();

    for (volume_idx, vg) in graphs.iter().enumerate() {
        if let Some(ref drv) = opts.drive_prefix {
            let vol_norm = normalize_path_key(&vg.tree.root_path);
            if !vol_norm.starts_with(drv) {
                continue;
            }
        }
        for node_id in vg.search_nodes_filtered(q, opts, per_vol_limit) {
            let Some(node) = vg.tree.node(node_id) else {
                continue;
            };
            let name = vg.tree.node_name(node_id).to_string();
            let full_path = vg.tree.full_path(node_id);
            let exact_rank = if q_low.is_empty() {
                1u8
            } else if name.to_ascii_lowercase() == q_low {
                2u8
            } else if name.to_ascii_lowercase().contains(&q_low) {
                1u8
            } else {
                0u8
            };
            let (owner_label, accent_hex, confidence) = match vg.decision_of(node_id) {
                Some(AttributionDecision::Attributed {
                    app_name,
                    function_category,
                    role,
                    confidence,
                    ..
                }) => (
                    format!("{app_name} · {}", role.label()),
                    function_category.accent_hex(),
                    *confidence,
                ),
                Some(AttributionDecision::NonApp {
                    category,
                    confidence,
                    associated_app,
                    ..
                }) => {
                    let lbl = match associated_app {
                        Some(app) => format!("非应用 · {}（{app}）", category.label()),
                        None => format!("非应用 · {}", category.label()),
                    };
                    (lbl, category.accent_hex(), *confidence)
                }
                Some(AttributionDecision::AccessDenied { .. }) => {
                    ("系统无权限保护区".to_string(), 0x64748B, 100)
                }
                Some(AttributionDecision::RecycleBin { .. }) => {
                    ("系统回收站".to_string(), 0xD97706, 100)
                }
                None => ("未归类".to_string(), 0x64748B, 0),
            };
            results.push((
                exact_rank,
                SingleFileSearchHit {
                    volume_idx,
                    node_id,
                    volume_root: vg.tree.root_path.clone(),
                    name,
                    full_path,
                    is_dir: node.is_dir(),
                    size_bytes: node.subtree_size,
                    owner_label,
                    accent_hex,
                    confidence,
                },
            ));
        }
    }

    results.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.size_bytes.cmp(&a.1.size_bytes))
            .then_with(|| a.1.full_path.cmp(&b.1.full_path))
    });
    results.into_iter().take(limit).map(|(_, h)| h).collect()
}

/// 执行三步双向交汇归属：
/// 1. 自上而下权威锚点与用户子树规则认领（用户规则 > 嵌套最深权威锚点 > 安装目录）；
/// 2. 跨目录别名与令牌关联（针对 AppData/ProgramData/缓存原子等未认领数据目录）；
/// 3. 自下而上将未登记的独立软件根反向晋升为受管便携应用；
/// 4. 其余节点归入非应用语义分类（附加默认打开软件标注且绝不混入软件本体占用），最后校验全盘字节守恒。
pub fn converge_volume_tree(
    tree: FsTree,
    apps: &mut Vec<AppRecord>,
    anchors: &AuthorityAnchorSet,
    rules: &UserRules,
) -> VolumeAttributionGraph {
    let accounting = compute_volume_accounting(&tree);
    let boundaries = analyze_tree_boundaries(&tree, rules);

    // 规范化索引表：app_id -> apps 下标；install_location -> apps 下标
    let mut app_idx_by_id: HashMap<String, usize> = apps
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    let mut app_idx_by_install_dir: HashMap<String, usize> = HashMap::new();
    for (i, app) in apps.iter().enumerate() {
        if let Some(loc) = app.install_location.as_deref() {
            let key = normalize_path_key(loc);
            if !is_forbidden_system_anchor_path(&key) {
                app_idx_by_install_dir.entry(key).or_insert(i);
            }
        }
    }

    let mut pool = DecisionPool::default();

    let unassigned = u32::MAX;
    let mut node_decisions: Vec<DecisionId> = vec![unassigned; tree.len()];
    // 记录节点是否已被用户规则锁定（锁定的节点只能被更深层子路径的用户规则覆盖）
    let mut user_override_depth: Vec<u16> = vec![0; tree.len()];
    // 记录强锚点深度（更深层的嵌套游戏锚点如 WeGame\WeGameApps\DeltaForce 优先于父启动器 WeGame）
    let mut anchor_depth: Vec<u16> = vec![0; tree.len()];

    let mut promoted_portable_apps = 0usize;
    let mut promoted_paths: HashSet<String> = HashSet::new();

    // 预批量并发提取所有合法便携应用候选目录的主 exe 软件 DNA（去重 + 本地缓存，避免主循环串行 IO）
    let root_norm_for_rel = normalize_path_key(&tree.root_path);
    let mut dna_requests: Vec<(String, PathBuf, i64, u64)> = Vec::new();
    for root_id in boundaries.single_app_roots() {
        let dir_norm = normalize_path_key(&tree.full_path(root_id));
        if is_disallowed_portable_promotion_path(&dir_norm, &root_norm_for_rel)
            || anchors.by_path.contains_key(&dir_norm)
            || app_idx_by_install_dir.contains_key(&dir_norm)
        {
            continue;
        }
        if let Some((exe_path, mtime, size)) = find_exe_child_info(&tree, root_id) {
            let exe_norm = normalize_path_key(&exe_path);
            dna_requests.push((exe_norm, PathBuf::from(exe_path), mtime, size));
        }
    }
    let prefetched_dna = extract_software_dna_batch(&dna_requests);

    // 预构造：检查根目录本身是否被更高层用户规则（祖先路径）覆盖
    let root_norm = normalize_path_key(&tree.root_path);
    if let Some((rule_dec, depth)) = match_ancestor_user_rule(&root_norm, rules, apps, &app_idx_by_id)
        && !tree.is_empty()
    {
        node_decisions[0] = pool.intern(rule_dec);
        user_override_depth[0] = depth;
    }

    // 自顶向下遍历（parent < child 保证了任意节点被访问时，父节点已决策完毕）
    for idx in 0..tree.len() {
        let node_id = idx as NodeId;
        let Some(node) = tree.node(node_id) else {
            continue;
        };

        // 无权限受保护目录单独归入 AccessDenied
        if node.is_access_denied() {
            node_decisions[idx] = pool.intern(AttributionDecision::AccessDenied {
                reason: "Windows 系统受保护目录（无权限进入，不报错）".to_string(),
            });
            continue;
        }

        let parent_id = node.parent;
        let parent_dec = if parent_id != NO_NODE {
            node_decisions[parent_id as usize]
        } else {
            unassigned
        };

        // 各盘符 `$Recycle.Bin` 整体独立归入「系统回收站」状态，绝不参与应用归属、便携晋升或普通清理候选
        if (parent_dec != unassigned && pool.decisions[parent_dec as usize].is_recycle_bin())
            || (node.is_dir() && tree.node_name(node_id).eq_ignore_ascii_case("$recycle.bin"))
        {
            node_decisions[idx] = pool.intern(AttributionDecision::RecycleBin {
                reason: "位于 Windows 系统回收站（$Recycle.Bin），如需释放空间请在系统回收站手动核对清空"
                    .to_string(),
            });
            continue;
        }
        let parent_user_depth = if parent_id != NO_NODE {
            user_override_depth[parent_id as usize]
        } else {
            0
        };
        let parent_anchor_depth = if parent_id != NO_NODE {
            anchor_depth[parent_id as usize]
        } else {
            0
        };

        // 仅在需要路径匹配时才按需拼接路径（文件节点若父级已锁定且无精确文件覆盖则快速继承）
        let need_exact_path_check = node.is_dir()
            || !rules.path_app_overrides.is_empty()
            || !rules.path_non_app_overrides.is_empty()
            || !anchors.by_path.is_empty();

        let full_path_opt = if need_exact_path_check {
            Some(tree.full_path(node_id))
        } else {
            None
        };
        let norm_path_opt = full_path_opt.as_deref().map(normalize_path_key);

        // === 第 1 步：用户手动规则（精确命中优先于父级继承） ===
        if let Some(ref norm) = norm_path_opt {
            if let Some(&non_app_cat) = rules.path_non_app_overrides.get(norm) {
                let d = path_depth_u16(norm);
                node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                    category: non_app_cat,
                    confidence: 100,
                    reason: "由用户手动规则指定（支持目录子树继承）".to_string(),
                    associated_app: lookup_file_assoc_for_node(&tree, node_id, anchors),
                });
                user_override_depth[idx] = d;
                continue;
            }
            if let Some(target_app_id) = rules.path_app_overrides.get(norm)
                && let Some(&app_idx) = app_idx_by_id.get(target_app_id)
            {
                let app = &apps[app_idx];
                let d = path_depth_u16(norm);
                node_decisions[idx] = pool.intern(AttributionDecision::Attributed {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    function_category: app.function_category,
                    role: infer_role_from_path(norm),
                    confidence: 100,
                    source: AttributionSource::UserOverride,
                    evidence: "由用户手动归属规则指定（支持目录子树继承）".to_string(),
                });
                user_override_depth[idx] = d;
                continue;
            }
        }

        // 若父节点已有用户手动规则锁定，则自动向整棵子树继承
        if parent_user_depth > 0 && parent_dec != unassigned {
            node_decisions[idx] = parent_dec;
            user_override_depth[idx] = parent_user_depth;
            continue;
        }

        // === 第 1B 步：自上而下权威锚点 & 应用安装路径直连（更深层锚点自动覆写外层启动器锚点，防嵌套双计） ===
        // 禁止任何软件安装锚点认领 C:\Windows、C:\Program Files 等系统根目录本身
        if node.is_dir()
            && let Some(ref norm) = norm_path_opt
            && !is_forbidden_system_anchor_path(norm)
        {
            let cur_depth = path_depth_u16(norm);
            if let Some(anchor) = anchors.by_path.get(norm)
                && cur_depth >= parent_anchor_depth
            {
                let func_cat = app_idx_by_id
                    .get(&anchor.app_id_hint)
                    .map(|&i| apps[i].function_category)
                    .unwrap_or_else(|| match anchor.source {
                        AuthorityAnchorSource::GameLauncherManifest => FunctionCategory::Gaming,
                        AuthorityAnchorSource::PackageManagerTool => FunctionCategory::Development,
                        _ => FunctionCategory::OtherApps,
                    });
                node_decisions[idx] = pool.intern(AttributionDecision::Attributed {
                    app_id: anchor.app_id_hint.clone(),
                    app_name: anchor.app_name.clone(),
                    function_category: func_cat,
                    role: anchor.role,
                    confidence: anchor.confidence,
                    source: AttributionSource::DirectInstallPath,
                    evidence: format!("{}：{}", anchor.source.label(), anchor.detail),
                });
                anchor_depth[idx] = cur_depth;
                continue;
            }

            if let Some(&app_idx) = app_idx_by_install_dir.get(norm)
                && cur_depth >= parent_anchor_depth
            {
                let app = &apps[app_idx];
                node_decisions[idx] = pool.intern(AttributionDecision::Attributed {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    function_category: app.function_category,
                    role: AttributionRole::InstallFiles,
                    confidence: 99,
                    source: AttributionSource::DirectInstallPath,
                    evidence: format!("命中 {} 的权威安装目录", app.name),
                });
                anchor_depth[idx] = cur_depth;
                continue;
            }
        }

        // 若父节点已被某个软件锚点或晋升应用认领，子节点继承归属；
        // 但当父角色为「用户数据/配置」而当前目录是标准可再生缓存/日志目录（如 DXCache/cache/ShaderCache/Logs）时，
        // 自动将角色细化降级为「缓存与日志（低风险可再生）」，避免清理预览误拦。
        if parent_dec != unassigned && pool.decisions[parent_dec as usize].is_attributed() {
            let parent_ref = &pool.decisions[parent_dec as usize];
            if node.is_dir()
                && let AttributionDecision::Attributed {
                    app_id,
                    app_name,
                    function_category,
                    role,
                    confidence,
                    source,
                    evidence,
                } = parent_ref
                && matches!(role, AttributionRole::UserData | AttributionRole::Config)
            {
                let cur_name = tree.node_name(node_id);
                let cur_name_low = cur_name.to_ascii_lowercase();
                if is_regenerable_cache_dir_name(&cur_name_low) {
                    let downgraded = AttributionDecision::Attributed {
                        app_id: app_id.clone(),
                        app_name: app_name.clone(),
                        function_category: *function_category,
                        role: AttributionRole::CacheAndLogs,
                        confidence: *confidence,
                        source: *source,
                        evidence: format!(
                            "{evidence}（子目录「{cur_name}」自动识别为可再生缓存/日志）"
                        ),
                    };
                    node_decisions[idx] = pool.intern(downgraded);
                    anchor_depth[idx] = parent_anchor_depth;
                    continue;
                }
            }
            node_decisions[idx] = parent_dec;
            anchor_depth[idx] = parent_anchor_depth;
            continue;
        }

        // === 第 2 步：跨目录别名与令牌关联（AppData/ProgramData/用户点目录等数据原子） ===
        // 多应用厂商容器目录（如 AppData\Local\Microsoft / ProgramData\NVIDIA Corporation）保持中立，交由内部子项独立归属
        if node.is_dir()
            && boundaries.kind_of(node_id) != Some(DirectoryBoundaryKind::MultiAppContainer)
            && let Some(ref norm) = norm_path_opt
            && is_app_data_or_config_path(norm)
        {
            let name_low = tree.node_name(node_id).to_ascii_lowercase();
            if let Some(app_idx) = match_known_alias_or_token(norm, &name_low, apps) {
                let app = &apps[app_idx];
                node_decisions[idx] = pool.intern(AttributionDecision::Attributed {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    function_category: app.function_category,
                    role: infer_role_from_path(norm),
                    confidence: 90,
                    source: AttributionSource::KnownAliasRule,
                    evidence: format!("跨目录数据匹配到已安装应用 {}", app.name),
                });
                anchor_depth[idx] = path_depth_u16(norm);
                continue;
            }
        }

        // === 第 3 步：自下而上将未登记的独立软件根反向晋升为受管便携应用 ===
        if node.is_dir()
            && boundaries.kind_of(node_id) == Some(DirectoryBoundaryKind::SingleAppRoot)
            && let (Some(full_path), Some(norm)) = (full_path_opt.as_deref(), norm_path_opt.as_deref())
            && !is_disallowed_portable_promotion_path(norm, &root_norm)
            && !promoted_paths.contains(norm)
        {
            promoted_paths.insert(norm.to_string());
            let dir_name = tree.node_name(node_id).to_string();
            let fp_opt = boundaries.fingerprint_of(node_id);

            // 从并发预取缓存中 O(1) 读取主 .exe 的数字签名与 PE 元数据
            let primary_exe = find_exe_child_info(&tree, node_id).map(|(p, _, _)| p);
            let dna = primary_exe
                .as_deref()
                .and_then(|p| prefetched_dna.get(&normalize_path_key(p)).cloned())
                .unwrap_or_default();

            let display_name = dna
                .effective_product()
                .filter(|s| s.len() >= 2 && !s.eq_ignore_ascii_case("application"))
                .map(ToString::to_string)
                .unwrap_or_else(|| dir_name.clone());
            let publisher = dna.effective_publisher().map(ToString::to_string);

            let mut new_app = AppRecord {
                id: format!("portable-{}", slugify_id(&format!("{dir_name}-{idx}"))),
                name: display_name.clone(),
                version: dna.file_version,
                publisher,
                install_source: InstallSource::Portable,
                function_category: FunctionCategory::OtherApps,
                function_overridden: false,
                function_reason: String::new(),
                install_location: Some(full_path.to_string()),
                executable_path: primary_exe.clone(),
                icon_path: primary_exe,
                icon_index: 0,
                uninstall_command: None,
                install_date: None,
                estimated_registry_bytes: Some(node.subtree_size),
                attributed_bytes: node.subtree_size,
                attributed_file_count: node.subtree_files as u64,
                attributed_unit_ids: Vec::new(),
                role_bytes: Default::default(),
                shortcuts: Vec::new(),
                identity_tokens: Vec::new(),
                git_info: None,
            };
            let (cat, overridden, reason) = classify_app_function(&new_app, rules);
            new_app.function_category = cat;
            new_app.function_overridden = overridden;
            new_app.function_reason = reason;

            let new_idx = apps.len();
            let new_id = new_app.id.clone();
            let new_cat = new_app.function_category;
            apps.push(new_app);
            app_idx_by_id.insert(new_id.clone(), new_idx);
            app_idx_by_install_dir.insert(norm.to_string(), new_idx);
            promoted_portable_apps += 1;

            let dna_note = match (dna.signer_org.as_deref(), fp_opt) {
                (Some(sig), Some(fp)) => format!("数字签名「{sig}」+ {}指纹", fp.label()),
                (Some(sig), None) => format!("数字签名「{sig}」+ 目录边界收敛"),
                (None, Some(fp)) => format!("{}指纹 + 目录边界收敛", fp.label()),
                (None, None) => "可执行程序目录边界自下而上收敛".to_string(),
            };

            node_decisions[idx] = pool.intern(AttributionDecision::Attributed {
                app_id: new_id,
                app_name: display_name,
                function_category: new_cat,
                role: AttributionRole::InstallFiles,
                confidence: 88,
                source: AttributionSource::PeMetadataMatch,
                evidence: format!("自下而上反向晋升为便携应用（{dna_note}）"),
            });
            anchor_depth[idx] = path_depth_u16(norm);
            continue;
        }

        // === 第 4 步：非应用语义分类（个人作品保持独立，仅附加默认打开软件标注） ===
        if node.is_dir() {
            if norm_path_opt
                .as_deref()
                .is_some_and(is_windows_system_core_dir)
            {
                node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                    category: NonAppCategory::SystemAndRuntimes,
                    confidence: 98,
                    reason: "Windows 操作系统核心目录（禁止归属给第三方应用或直接清理）".to_string(),
                    associated_app: None,
                });
            } else if let Some(DirectoryBoundaryKind::PersonalSemanticCluster(cat)) =
                boundaries.kind_of(node_id)
            {
                let reason = match boundaries.fingerprint_of(node_id) {
                    Some(fp) => format!("结构指纹识别为{}", fp.label()),
                    None => format!("目录内文件特征收敛为{}", cat.label()),
                };
                node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                    category: cat,
                    confidence: 90,
                    reason,
                    associated_app: None,
                });
            } else if boundaries.kind_of(node_id)
                == Some(DirectoryBoundaryKind::SoftwareDataOrCacheAtom)
            {
                node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                    category: NonAppCategory::TempAndCache,
                    confidence: 88,
                    reason: "目录结构指纹识别为软件缓存或本地临时数据库".to_string(),
                    associated_app: None,
                });
            } else if boundaries.kind_of(node_id)
                == Some(DirectoryBoundaryKind::MultiAppContainer)
            {
                node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                    category: NonAppCategory::Uncategorized,
                    confidence: 70,
                    reason: "多应用共享容器目录，交由内部各子应用分别归属（不可整体当作孤立残留清理）".to_string(),
                    associated_app: None,
                });
            } else if norm_path_opt
                .as_deref()
                .is_some_and(is_app_data_or_config_path)
            {
                let raw_name = tree.node_name(node_id);
                let name_low = raw_name.to_ascii_lowercase();
                let trimmed_dot = name_low.trim_start_matches('.');
                let norm_str = norm_path_opt.as_deref().unwrap_or("");
                let is_ms_subsystem = norm_str.contains(r"\programdata\microsoft\")
                    || norm_str.contains(r"\programdata\asus\")
                    || ((norm_str.contains(r"\appdata\local\microsoft\")
                        || norm_str.contains(r"\appdata\roaming\microsoft\")
                        || norm_str.contains(r"\appdata\locallow\microsoft\"))
                        && (KNOWN_MICROSOFT_SUBSYSTEM_DIRS.contains(&name_low.as_str())
                            || name_low.starts_with("clr_v")
                            || name_low.starts_with("pad.console.host.exe_strongname_")));
                if is_edr_ransomware_decoy_name(raw_name) {
                    node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                        category: NonAppCategory::SystemAndRuntimes,
                        confidence: 99,
                        reason: "终端安全防护软件反勒索诱饵目录（严禁修改或清理）".to_string(),
                        associated_app: None,
                    });
                } else if KNOWN_SYSTEM_DIR_NAMES.contains(&name_low.as_str()) || is_ms_subsystem {
                    node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                        category: NonAppCategory::SystemAndRuntimes,
                        confidence: 92,
                        reason: "系统组件、共享运行时或受保护自身数据目录（不可当作孤立残留清理）".to_string(),
                        associated_app: None,
                    });
                } else if KNOWN_CREDENTIAL_DOT_DIRS.contains(&name_low.as_str())
                    || KNOWN_USER_CONFIG_DOT_DIRS.contains(&name_low.as_str())
                    || name_low == "xdg.config"
                {
                    node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                        category: NonAppCategory::ScriptsAndConfigs,
                        confidence: 95,
                        reason: "个人密钥、凭证或跨工具配置目录（严禁当作孤立残留清理）".to_string(),
                        associated_app: None,
                    });
                } else if KNOWN_TEMP_AND_CACHE_DIR_NAMES.contains(&name_low.as_str())
                    || KNOWN_TEMP_AND_CACHE_DIR_NAMES.contains(&trimmed_dot)
                {
                    node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                        category: NonAppCategory::TempAndCache,
                        confidence: 88,
                        reason: "系统或软件临时缓存/缩略图目录".to_string(),
                        associated_app: None,
                    });
                } else {
                    node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                        category: NonAppCategory::OrphanedAppResidue,
                        confidence: 80,
                        reason: "位于应用数据目录但未匹配到当前已安装软件".to_string(),
                        associated_app: None,
                    });
                }
            } else if parent_dec != unassigned {
                node_decisions[idx] = parent_dec;
            } else {
                node_decisions[idx] = pool.intern(AttributionDecision::NonApp {
                    category: NonAppCategory::Uncategorized,
                    confidence: 60,
                    reason: "顶层或中性结构目录，按内部各子项独立归属".to_string(),
                    associated_app: None,
                });
            }
        } else {
            // 文件节点：优先按扩展名给出精确非应用分类并附加「常用打开软件」标注
            let dec = classify_unclaimed_file_node(
                &tree,
                node_id,
                parent_dec,
                &pool.decisions,
                anchors,
                rules,
            );
            node_decisions[idx] = pool.intern(dec);
        }
    }

    let decisions = pool.decisions;

    // === 第 5 步：全盘字节守恒校验（逐个物理文件节点加总，误差严格为 0 B） ===
    let mut attributed_bytes = 0u64;
    let mut non_app_bytes = 0u64;
    let mut access_denied_bytes = 0u64;
    let mut recycle_bin_bytes = 0u64;

    for (idx, node) in tree.nodes.iter().enumerate() {
        if node.is_dir() {
            continue;
        }
        let dec = node_decisions
            .get(idx)
            .and_then(|&did| decisions.get(did as usize));
        match dec {
            Some(AttributionDecision::Attributed { .. }) => {
                attributed_bytes = attributed_bytes.saturating_add(node.own_size);
            }
            Some(AttributionDecision::NonApp { .. }) => {
                non_app_bytes = non_app_bytes.saturating_add(node.own_size);
            }
            Some(AttributionDecision::AccessDenied { .. }) => {
                access_denied_bytes = access_denied_bytes.saturating_add(node.own_size);
            }
            Some(AttributionDecision::RecycleBin { .. }) => {
                recycle_bin_bytes = recycle_bin_bytes.saturating_add(node.own_size);
            }
            None => {
                non_app_bytes = non_app_bytes.saturating_add(node.own_size);
            }
        }
    }

    let summed = attributed_bytes
        .saturating_add(non_app_bytes)
        .saturating_add(access_denied_bytes)
        .saturating_add(recycle_bin_bytes);
    let scanned_total_bytes = tree.stats.total_bytes;
    let conservation_error_bytes = summed as i64 - scanned_total_bytes as i64;

    let conservation = VolumeConservationSummary {
        root_path: tree.root_path.clone(),
        scanned_total_bytes,
        attributed_bytes,
        non_app_bytes,
        access_denied_bytes,
        recycle_bin_bytes,
        conservation_error_bytes,
        promoted_portable_apps,
        total_decisions: decisions.len(),
    };

    VolumeAttributionGraph {
        tree,
        accounting,
        boundaries,
        decisions,
        node_decisions,
        conservation,
    }
}

fn match_ancestor_user_rule(
    norm_path: &str,
    rules: &UserRules,
    apps: &[AppRecord],
    app_idx_by_id: &HashMap<String, usize>,
) -> Option<(AttributionDecision, u16)> {
    let mut best_len = 0usize;
    let mut best: Option<(AttributionDecision, u16)> = None;

    for (rule_path, &cat) in &rules.path_non_app_overrides {
        let rk = normalize_path_key(rule_path);
        if is_same_or_ancestor(&rk, norm_path) && rk.len() >= best_len {
            best_len = rk.len();
            best = Some((
                AttributionDecision::NonApp {
                    category: cat,
                    confidence: 100,
                    reason: "继承父目录用户手动分类规则".to_string(),
                    associated_app: None,
                },
                path_depth_u16(&rk),
            ));
        }
    }

    for (rule_path, app_id) in &rules.path_app_overrides {
        let rk = normalize_path_key(rule_path);
        if is_same_or_ancestor(&rk, norm_path)
            && rk.len() >= best_len
            && let Some(&app_idx) = app_idx_by_id.get(app_id)
        {
            let app = &apps[app_idx];
            best_len = rk.len();
            best = Some((
                AttributionDecision::Attributed {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    function_category: app.function_category,
                    role: infer_role_from_path(norm_path),
                    confidence: 100,
                    source: AttributionSource::UserOverride,
                    evidence: "继承父目录用户手动归属规则".to_string(),
                },
                path_depth_u16(&rk),
            ));
        }
    }

    best
}

fn is_same_or_ancestor(ancestor: &str, path: &str) -> bool {
    if ancestor == path {
        return true;
    }
    if ancestor.ends_with('\\') {
        path.starts_with(ancestor)
    } else {
        path.starts_with(ancestor) && path.as_bytes().get(ancestor.len()) == Some(&b'\\')
    }
}

fn path_depth_u16(norm: &str) -> u16 {
    (norm.bytes().filter(|&b| b == b'\\').count() + 1).min(u16::MAX as usize) as u16
}

fn infer_role_from_path(norm: &str) -> AttributionRole {
    // 优先识别路径尾部或中间的明确可再生缓存/日志目录段
    if norm
        .split('\\')
        .any(|seg| !seg.is_empty() && is_regenerable_cache_dir_name(seg))
    {
        return AttributionRole::CacheAndLogs;
    }
    if norm.contains(r"\appdata\roaming\") || norm.contains(r"\.") {
        AttributionRole::Config
    } else if norm.contains(r"\appdata\") || norm.contains(r"\programdata\") {
        AttributionRole::UserData
    } else if norm.contains(r"\start menu\") {
        AttributionRole::Shortcut
    } else {
        AttributionRole::InstallFiles
    }
}

fn is_app_data_or_config_path(norm: &str) -> bool {
    norm.contains(r"\appdata\local\")
        || norm.contains(r"\appdata\roaming\")
        || norm.contains(r"\appdata\locallow\")
        || norm.contains(r"\programdata\")
}

fn is_windows_system_core_dir(norm: &str) -> bool {
    let Some(rest) = norm.get(3..) else {
        return false;
    };
    rest == "windows"
        || rest.starts_with(r"windows\")
        || rest == "system volume information"
        || rest.starts_with(r"system volume information\")
        || rest == "recovery"
        || rest.starts_with(r"recovery\")
        || rest == "boot"
        || rest.starts_with(r"boot\")
        || rest == "efi"
        || rest.starts_with(r"efi\")
}

fn match_known_alias_or_token(
    norm_path: &str,
    dir_name_low: &str,
    apps: &[AppRecord],
) -> Option<usize> {
    if dir_name_low.len() < 2 {
        return None;
    }
    let parent_child_low = Path::new(norm_path)
        .parent()
        .and_then(|p| p.file_name())
        .map(|p| format!("{}\\{}", p.to_string_lossy().to_ascii_lowercase(), dir_name_low));

    for (alias, keywords, _) in KNOWN_APP_DATA_ALIASES {
        let matched = if alias.contains('\\') {
            parent_child_low.as_deref() == Some(*alias)
        } else {
            dir_name_low == *alias
        };
        if matched
            && let Some(idx) = apps.iter().position(|app| {
                let pub_str = app.publisher.as_deref().unwrap_or("");
                keywords.iter().any(|kw| {
                    contains_ascii_word_boundary(&app.name, kw)
                        || contains_ascii_word_boundary(pub_str, kw)
                })
            })
        {
            return Some(idx);
        }
    }
    let trimmed_low = dir_name_low.trim_start_matches('.');
    if trimmed_low.len() < 3 {
        return None;
    }
    apps.iter().position(|app| {
        app.identity_tokens.iter().any(|tok| {
            (tok.len() >= 3 && tok == trimmed_low)
                || (tok.len() >= 4
                    && trimmed_low.contains('.')
                    && trimmed_low.ends_with(&format!(".{tok}")))
        })
    })
}

fn is_disallowed_portable_promotion_path(norm: &str, tree_root_norm: &str) -> bool {
    let rel = if tree_root_norm.len() > 3 {
        norm.strip_prefix(tree_root_norm).unwrap_or(norm)
    } else {
        norm
    };
    let wrapped = format!(r"{rel}\");
    wrapped.contains(r"\$recycle.bin\")
        || wrapped.contains(r"\windows\")
        || wrapped.contains(r"\appdata\")
        || wrapped.contains(r"\programdata\")
        || wrapped.contains(r"\temp\")
        || wrapped.contains(r"\tmp\")
        || wrapped.contains(r"\target\")
        || wrapped.contains(r"\node_modules\")
        || wrapped.contains(r"\.venv\")
        || wrapped.contains(r"\venv\")
        || wrapped.contains(r"\__pycache__\")
        || wrapped.contains(r"\.git\")
        || wrapped.contains(r"\deps\")
        || wrapped.contains(r"\obj\")
}

fn find_exe_child_info(tree: &FsTree, dir_id: NodeId) -> Option<(String, i64, u64)> {
    // 优先直接子节点中的非安装器 .exe，其次查一层 bin/x64 子目录
    for child in tree.children(dir_id) {
        let Some(cn) = tree.node(child) else {
            continue;
        };
        let cname = tree.node_name(child);
        if !cn.is_dir()
            && cname.to_ascii_lowercase().ends_with(".exe")
            && !looks_like_installer_filename(cname)
        {
            return Some((tree.full_path(child), cn.modified_unix, cn.own_size));
        }
    }
    for child in tree.children(dir_id) {
        let Some(cn) = tree.node(child) else {
            continue;
        };
        if cn.is_dir() {
            for grand in tree.children(child) {
                let Some(gn) = tree.node(grand) else {
                    continue;
                };
                let gname = tree.node_name(grand);
                if !gn.is_dir()
                    && gname.to_ascii_lowercase().ends_with(".exe")
                    && !looks_like_installer_filename(gname)
                {
                    return Some((tree.full_path(grand), gn.modified_unix, gn.own_size));
                }
            }
        }
    }
    None
}

fn lookup_file_assoc_for_node(
    tree: &FsTree,
    node_id: NodeId,
    anchors: &AuthorityAnchorSet,
) -> Option<String> {
    let node = tree.node(node_id)?;
    if node.is_dir() {
        return None;
    }
    let name = tree.node_name(node_id);
    let (_, ext) = name.rsplit_once('.')?;
    anchors
        .lookup_association(ext)
        .map(|info| info.app_name.clone())
}

fn classify_unclaimed_file_node(
    tree: &FsTree,
    node_id: NodeId,
    parent_dec: DecisionId,
    decisions: &[AttributionDecision],
    anchors: &AuthorityAnchorSet,
    rules: &UserRules,
) -> AttributionDecision {
    let name = tree.node_name(node_id);
    if is_edr_ransomware_decoy_name(name) {
        return AttributionDecision::NonApp {
            category: NonAppCategory::SystemAndRuntimes,
            confidence: 99,
            reason: "终端安全防护软件反勒索诱饵文件（严禁修改或清理）".to_string(),
            associated_app: None,
        };
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let associated_app = if ext.is_empty() {
        None
    } else {
        anchors
            .lookup_association(&ext)
            .map(|info| info.app_name.clone())
    };

    // 用户扩展名覆盖规则
    if !ext.is_empty()
        && let Some(&cat) = rules.extension_non_app_overrides.get(&ext)
    {
        return AttributionDecision::NonApp {
            category: cat,
            confidence: 96,
            reason: format!("命中用户自定义扩展名规则（.{ext}）"),
            associated_app,
        };
    }

    if VIRTUAL_DISK_EXTENSIONS.contains(&ext.as_str()) {
        return AttributionDecision::NonApp {
            category: NonAppCategory::SystemAndRuntimes,
            confidence: 95,
            reason: format!(
                "虚拟磁盘镜像（.{ext}），通常承载 WSL2、Docker 或虚拟机数据卷，受高风险保护"
            ),
            associated_app,
        };
    }

    if looks_like_installer_filename(name)
        || matches!(
            ext.as_str(),
            "msi" | "msix" | "msixbundle" | "appx" | "iso" | "img"
        )
    {
        return AttributionDecision::NonApp {
            category: NonAppCategory::InstallersAndImages,
            confidence: 92,
            reason: "独立软件安装包或系统镜像文件".to_string(),
            associated_app,
        };
    }

    if is_split_archive_filename(name) {
        return AttributionDecision::NonApp {
            category: NonAppCategory::Archives,
            confidence: 92,
            reason: "分卷压缩归档文件（建议成套核对）".to_string(),
            associated_app,
        };
    }

    let by_ext = match ext.as_str() {
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "md" | "txt" | "epub"
        | "csv" | "rtf" => Some((NonAppCategory::PersonalDocuments, "个人文档与资料文件")),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "psd" | "ai" | "mp4" | "mkv"
        | "mov" | "avi" | "mp3" | "flac" | "wav" | "blend" | "fbx" | "obj" | "glb" | "gltf" => {
            Some((NonAppCategory::MediaAssets, "个人影音、图片或 3D 设计素材"))
        }
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" => {
            Some((NonAppCategory::Archives, "压缩包与归档文件"))
        }
        "rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "cs" | "cpp" | "c" | "h" | "go" | "java"
        | "html" | "css" => Some((NonAppCategory::SourceAndGitRepos, "源代码与开发工程文件")),
        "tmp" | "temp" | "log" | "dmp" | "mdmp" | "hprof" | "snap" | "bak" | "crdownload"
        | "part" | "cache" => {
            Some((NonAppCategory::TempAndCache, "临时、日志、崩溃转储或缓存文件"))
        }
        "sav" | "save" | "pak" | "vpk" | "unitypackage" | "uasset" => {
            Some((NonAppCategory::GameDataAndSaves, "独立游戏存档或资源包"))
        }
        "dll" | "sys" | "drv" | "ttf" | "otf" | "cat" | "inf" | "mui" => {
            Some((NonAppCategory::SystemAndRuntimes, "系统组件、字体或运行库文件"))
        }
        "ps1" | "bat" | "cmd" | "sh" | "ini" | "cfg" | "toml" | "yaml" | "yml" | "json" | "xml"
        | "lnk" | "reg" => Some((NonAppCategory::ScriptsAndConfigs, "脚本、配置或快捷方式文件")),
        _ => None,
    };

    if let Some((cat, reason)) = by_ext {
        return AttributionDecision::NonApp {
            category: cat,
            confidence: 86,
            reason: format!("{reason}（.{ext}）"),
            associated_app,
        };
    }

    // 否则继承父目录的非应用语义分类
    if let Some(AttributionDecision::NonApp {
        category,
        confidence,
        reason,
        ..
    }) = decisions.get(parent_dec as usize)
    {
        return AttributionDecision::NonApp {
            category: *category,
            confidence: *confidence,
            reason: reason.clone(),
            associated_app,
        };
    }

    AttributionDecision::NonApp {
        category: NonAppCategory::Uncategorized,
        confidence: 55,
        reason: "暂未命中内置归属或后缀规则，可在右侧手动指定".to_string(),
        associated_app,
    }
}

#[derive(Default)]
struct DecisionPool {
    decisions: Vec<AttributionDecision>,
    index: HashMap<String, DecisionId>,
}

impl DecisionPool {
    fn intern(&mut self, dec: AttributionDecision) -> DecisionId {
        let key = decision_dedup_key(&dec);
        if let Some(&existing) = self.index.get(&key) {
            return existing;
        }
        let id = self.decisions.len() as DecisionId;
        self.decisions.push(dec);
        self.index.insert(key, id);
        id
    }
}

fn decision_dedup_key(dec: &AttributionDecision) -> String {
    match dec {
        AttributionDecision::Attributed {
            app_id,
            role,
            confidence,
            source,
            evidence,
            ..
        } => format!("A|{app_id}|{role:?}|{confidence}|{source:?}|{evidence}"),
        AttributionDecision::NonApp {
            category,
            confidence,
            reason,
            associated_app,
        } => format!(
            "N|{category:?}|{confidence}|{reason}|{}",
            associated_app.as_deref().unwrap_or("")
        ),
        AttributionDecision::AccessDenied { reason } => format!("D|{reason}"),
        AttributionDecision::RecycleBin { reason } => format!("R|{reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_tree::node_flags;
    use crate::scanner::anchors::{AuthorityAnchor, FileAssociationInfo};

    #[test]
    fn three_step_convergence_handles_nested_games_portable_promotion_personal_files_and_conservation() {
        let mut tree = FsTree::new(r"D:\", 0);
        let root = tree.root_id().unwrap();

        // 1. 嵌套游戏：D:\WeGame (1000 B) 内嵌 D:\WeGame\WeGameApps\DeltaForce (8000 B)
        let wegame = tree.add_child(root, "WeGame", 0, 0, node_flags::IS_DIR);
        let wg_exe = tree.add_child(wegame, "wegame.exe", 1000, 0, 0);
        let wg_apps = tree.add_child(wegame, "WeGameApps", 0, 0, node_flags::IS_DIR);
        let delta = tree.add_child(wg_apps, "DeltaForce", 0, 0, node_flags::IS_DIR);
        let delta_pak = tree.add_child(delta, "delta.pak", 8000, 0, 0);

        // 2. 未知绿色便携软件：D:\Softwares\GreenTool\bin\greentool.exe (3000 B)
        let softwares = tree.add_child(root, "Softwares", 0, 0, node_flags::IS_DIR);
        let green = tree.add_child(softwares, "GreenTool", 0, 0, node_flags::IS_DIR);
        let green_bin = tree.add_child(green, "bin", 0, 0, node_flags::IS_DIR);
        let green_exe = tree.add_child(green_bin, "greentool.exe", 3000, 0, 0);

        // 3. 个人 3D 作品：D:\Projects\scene.blend (5000 B)，默认打开软件为 Blender
        let projects = tree.add_child(root, "Projects", 0, 0, node_flags::IS_DIR);
        let blend_file = tree.add_child(projects, "scene.blend", 5000, 0, 0);

        // 4. 手动规则子树继承 + 子文件例外覆盖
        let vault = tree.add_child(root, "ManualVault", 0, 0, node_flags::IS_DIR);
        let sub = tree.add_child(vault, "Sub", 0, 0, node_flags::IS_DIR);
        let inherited_file = tree.add_child(sub, "inherited.dat", 2000, 0, 0);
        let child_override_file = tree.add_child(sub, "override.zip", 1500, 0, 0);

        tree.recompute_aggregates();

        let mut apps = vec![
            AppRecord {
                id: "wegame".to_string(),
                name: "WeGame".to_string(),
                version: None,
                publisher: Some("Tencent".to_string()),
                install_source: InstallSource::RegistrySystem,
                function_category: FunctionCategory::Gaming,
                function_overridden: false,
                function_reason: String::new(),
                install_location: Some(r"D:\WeGame".to_string()),
                executable_path: None,
                icon_path: None,
                icon_index: 0,
                uninstall_command: None,
                install_date: None,
                estimated_registry_bytes: None,
                attributed_bytes: 0,
                attributed_file_count: 0,
                attributed_unit_ids: Vec::new(),
                role_bytes: Default::default(),
                shortcuts: Vec::new(),
                identity_tokens: Vec::new(),
                git_info: None,
            },
            AppRecord {
                id: "blender".to_string(),
                name: "Blender".to_string(),
                version: None,
                publisher: Some("Blender Foundation".to_string()),
                install_source: InstallSource::RegistrySystem,
                function_category: FunctionCategory::CreativeAndDesign,
                function_overridden: false,
                function_reason: String::new(),
                install_location: Some(r"C:\Program Files\Blender Foundation\Blender".to_string()),
                executable_path: None,
                icon_path: None,
                icon_index: 0,
                uninstall_command: None,
                install_date: None,
                estimated_registry_bytes: None,
                attributed_bytes: 0,
                attributed_file_count: 0,
                attributed_unit_ids: Vec::new(),
                role_bytes: Default::default(),
                shortcuts: Vec::new(),
                identity_tokens: Vec::new(),
                git_info: None,
            },
        ];

        let mut anchors = AuthorityAnchorSet::default();
        anchors.insert_anchor(AuthorityAnchor {
            path_key: r"D:\WeGame\WeGameApps\DeltaForce".to_string(),
            app_id_hint: "wegame-deltaforce".to_string(),
            app_name: "DeltaForce".to_string(),
            source: AuthorityAnchorSource::GameLauncherManifest,
            role: AttributionRole::InstallFiles,
            confidence: 97,
            detail: "WeGame 清单锚点".to_string(),
        });
        anchors.file_associations.insert(
            "blend".to_string(),
            FileAssociationInfo {
                extension: "blend".to_string(),
                prog_id: "blendfile".to_string(),
                app_name: "Blender".to_string(),
                executable_path: Some(r"C:\Program Files\Blender Foundation\Blender\blender.exe".to_string()),
            },
        );

        let mut rules = UserRules::default();
        rules
            .path_app_overrides
            .insert(normalize_path_key(r"D:\ManualVault"), "blender".to_string());
        rules.path_non_app_overrides.insert(
            normalize_path_key(r"D:\ManualVault\Sub\override.zip"),
            NonAppCategory::Archives,
        );

        let graph = converge_volume_tree(tree, &mut apps, &anchors, &rules);

        // 1. 嵌套游戏各自独立归属且互不双计
        assert_eq!(graph.decision_of(wg_exe).and_then(|d| d.app_id()), Some("wegame"));
        assert_eq!(
            graph.decision_of(delta_pak).and_then(|d| d.app_id()),
            Some("wegame-deltaforce")
        );

        // 2. 绿色软件自动晋升为受管便携应用
        assert_eq!(graph.conservation.promoted_portable_apps, 1);
        assert!(graph.decision_of(green_exe).unwrap().is_attributed());

        // 3. 个人 .blend 作品保持 NonApp(MediaAssets) 并附带「Blender」打开标注，不计入 Blender 本体
        match graph.decision_of(blend_file).unwrap() {
            AttributionDecision::NonApp {
                category,
                associated_app,
                ..
            } => {
                assert_eq!(*category, NonAppCategory::MediaAssets);
                assert_eq!(associated_app.as_deref(), Some("Blender"));
            }
            other => panic!("个人作品不应被归入软件本体: {other:?}"),
        }

        // 4. 手动规则子树继承与子文件覆盖优先
        assert_eq!(
            graph.decision_of(inherited_file).and_then(|d| d.app_id()),
            Some("blender")
        );
        assert!(matches!(
            graph.decision_of(child_override_file),
            Some(AttributionDecision::NonApp {
                category: NonAppCategory::Archives,
                ..
            })
        ));

        // 5. 全盘守恒严格 0 B 误差
        assert!(graph.conservation.is_exact());
        assert_eq!(graph.conservation.scanned_total_bytes, 20_500);
        assert_eq!(
            graph.conservation.attributed_bytes,
            1000 + 8000 + 3000 + 2000
        );
        assert_eq!(graph.conservation.non_app_bytes, 5000 + 1500);

        // 6. 单文件反查检索与证据链（单卷 + 跨卷 + 多词 AND + 扩展名）
        let hits = graph.search_nodes("scene.blend", 10);
        assert_eq!(hits, vec![blend_file]);
        let chain = graph.explain_node_chain(blend_file);
        assert!(chain.iter().any(|l| l.contains("常用打开软件：Blender")));

        let multi_hits =
            search_all_volumes(std::slice::from_ref(&graph), "DeltaForce .pak", 10);
        assert_eq!(multi_hits.len(), 1);
        assert_eq!(multi_hits[0].name, "delta.pak");
        assert!(multi_hits[0].owner_label.contains("DeltaForce"));

        let pak_chain = graph.explain_node_chain(delta_pak);
        assert!(pak_chain.iter().any(|l| l.contains("DeltaForce")));
        assert!(pak_chain.iter().any(|l| l.contains("判定来源")));
    }
}
