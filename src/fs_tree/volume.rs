//! 磁盘卷容量探测与全盘空间守恒核对：对比紧凑树实测字节数与卷总已用空间，单列无权限受保护区域与硬链接节省体积。

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::fs_tree::tree::FsTree;

/// 本机固定逻辑磁盘卷信息
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDriveInfo {
    /// 规范卷根路径（如 `C:\`、`D:\`）
    pub root_path: String,
    /// 卷标（如 `系统`、`数据盘`，空则留空）
    pub label: String,
    /// 文件系统名称（如 `NTFS`、`exFAT`）
    pub file_system: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
}

/// 卷级空间守恒核对摘要
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeAccountingSummary {
    pub root_path: String,
    pub is_volume_root: bool,
    pub volume_total_bytes: u64,
    pub volume_used_bytes: u64,
    pub volume_free_bytes: u64,
    pub scanned_bytes: u64,
    /// 仅在整卷扫描时有意义：卷已用空间 - 实测已扫描字节（对应 System Volume Information、MFT、休眠/分页或无权限受保护目录）
    pub protected_or_metadata_bytes: u64,
    /// 当磁盘含大量稀疏文件或 NTFS 透明压缩文件导致逻辑大小超过物理占用时的超出部分
    pub sparse_or_compressed_excess_bytes: u64,
    pub hardlink_dedup_count: u64,
    pub hardlink_saved_bytes: u64,
    pub access_denied_dirs: u64,
    pub reparse_skipped_count: u64,
    pub total_nodes: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub memory_footprint_bytes: usize,
    pub scan_duration_ms: u64,
    pub backend_name: String,
}

/// 判断路径是否为磁盘卷根（例如 `C:\`、`D:\`）
pub fn is_volume_root_path(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed.len() == 3
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
        && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/')
}

/// 枚举本机所有本地固定磁盘（跳过 U 盘、光驱与网络映射盘以防阻塞）
#[cfg(target_os = "windows")]
pub fn list_local_fixed_drives() -> Vec<LocalDriveInfo> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
    };
    use windows::core::PCWSTR;

    const DRIVE_FIXED: u32 = 3;

    let mut buf = vec![0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return Vec::new();
    }

    let mut drives = Vec::new();
    for slice in buf[..len].split(|&c| c == 0) {
        if slice.is_empty() {
            continue;
        }
        let root_str = OsString::from_wide(slice).to_string_lossy().into_owned();
        let wide: Vec<u16> = OsString::from(&root_str)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let drive_type = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
        if drive_type != DRIVE_FIXED {
            continue;
        }

        let (total_bytes, used_bytes, free_bytes) =
            query_volume_space(Path::new(&root_str)).unwrap_or((0, 0, 0));

        let mut label_buf = [0u16; 128];
        let mut fs_buf = [0u16; 64];
        let mut label = String::new();
        let mut file_system = String::new();
        let ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(wide.as_ptr()),
                Some(&mut label_buf),
                None,
                None,
                None,
                Some(&mut fs_buf),
            )
            .is_ok()
        };
        if ok {
            let l_len = label_buf.iter().position(|&c| c == 0).unwrap_or(0);
            label = OsString::from_wide(&label_buf[..l_len])
                .to_string_lossy()
                .trim()
                .to_string();
            let f_len = fs_buf.iter().position(|&c| c == 0).unwrap_or(0);
            file_system = OsString::from_wide(&fs_buf[..f_len])
                .to_string_lossy()
                .trim()
                .to_string();
        }

        drives.push(LocalDriveInfo {
            root_path: root_str,
            label,
            file_system,
            total_bytes,
            used_bytes,
            free_bytes,
        });
    }

    drives
}

#[cfg(not(target_os = "windows"))]
pub fn list_local_fixed_drives() -> Vec<LocalDriveInfo> {
    Vec::new()
}

/// 查询路径所在磁盘卷的 `(总容量, 已用空间, 可用空间)`（单位：字节）
#[cfg(target_os = "windows")]
pub fn query_volume_space(path: &Path) -> Option<(u64, u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_caller = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;

    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_caller),
            Some(&mut total),
            Some(&mut total_free),
        )
        .ok()?;
    }

    let used = total.saturating_sub(total_free);
    Some((total, used, total_free))
}

#[cfg(not(target_os = "windows"))]
pub fn query_volume_space(_path: &Path) -> Option<(u64, u64, u64)> {
    None
}

/// 基于已构建好的紧凑节点树计算卷空间守恒核对摘要
pub fn compute_volume_accounting(tree: &FsTree) -> VolumeAccountingSummary {
    let is_vol_root = is_volume_root_path(&tree.root_path);
    let (volume_total_bytes, volume_used_bytes, volume_free_bytes) =
        query_volume_space(Path::new(&tree.root_path)).unwrap_or((0, 0, 0));

    let scanned_bytes = tree.stats.total_bytes;
    let (protected_or_metadata_bytes, sparse_or_compressed_excess_bytes) = if is_vol_root {
        if volume_used_bytes >= scanned_bytes {
            (volume_used_bytes - scanned_bytes, 0)
        } else {
            (0, scanned_bytes - volume_used_bytes)
        }
    } else {
        (0, 0)
    };

    VolumeAccountingSummary {
        root_path: tree.root_path.clone(),
        is_volume_root: is_vol_root,
        volume_total_bytes,
        volume_used_bytes,
        volume_free_bytes,
        scanned_bytes,
        protected_or_metadata_bytes,
        sparse_or_compressed_excess_bytes,
        hardlink_dedup_count: tree.stats.hardlink_dedup_count,
        hardlink_saved_bytes: tree.stats.hardlink_saved_bytes,
        access_denied_dirs: tree.stats.access_denied_dirs,
        reparse_skipped_count: tree.stats.reparse_skipped_count,
        total_nodes: tree.stats.total_nodes,
        total_files: tree.stats.total_files,
        total_dirs: tree.stats.total_dirs,
        memory_footprint_bytes: tree.memory_footprint_bytes(),
        scan_duration_ms: tree.stats.scan_duration_ms,
        backend_name: tree.stats.backend_name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_tree::{WalkOptions, walk_directory_to_tree};
    use tempfile::TempDir;

    #[test]
    fn volume_accounting_and_drive_listing_work() {
        assert!(is_volume_root_path(r"C:\"));
        assert!(is_volume_root_path(r"D:\"));
        assert!(!is_volume_root_path(r"D:\Games"));

        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("a.bin"), vec![0u8; 4096]).unwrap();
        let tree = walk_directory_to_tree(tmp.path(), &WalkOptions::default());
        let summary = compute_volume_accounting(&tree);

        assert_eq!(summary.scanned_bytes, 4096);
        assert!(!summary.is_volume_root);
        assert!(summary.volume_total_bytes > 0);
        assert_eq!(summary.total_files, 1);

        #[cfg(target_os = "windows")]
        {
            let drives = list_local_fixed_drives();
            assert!(!drives.is_empty(), "本机应至少探测到一个固定磁盘卷");
            assert!(drives.iter().all(|d| d.total_bytes > 0));
        }
    }
}
