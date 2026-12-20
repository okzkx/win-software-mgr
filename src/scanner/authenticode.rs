//! Windows Authenticode 数字签名证书离线提取与软件 DNA 融合模块。
//!
//! 严格使用离线 PKCS#7 签名解析（CryptQueryObject），绝不触发联网吊销检查（CRL/OCSP），
//! 并内置路径级内存缓存，与 PE 版本资源融合为统一的软件身份 DNA。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::format::{normalize_path_key, normalize_path_ref};
use crate::fs_tree::default_cache_dir;
use crate::scanner::shortcut_pe::read_pe_version_info;

/// 融合 Authenticode 数字签名与 PE 版本资源的统一软件身份 DNA
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftwareDna {
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub signer_org: Option<String>,
    pub file_description: Option<String>,
    pub file_version: Option<String>,
}

impl SoftwareDna {
    /// 优先采用数字签名签发组织，缺失时回退 PE CompanyName
    pub fn effective_publisher(&self) -> Option<&str> {
        self.signer_org
            .as_deref()
            .or(self.company_name.as_deref())
    }

    /// 优先采用 PE ProductName，缺失时回退 FileDescription
    pub fn effective_product(&self) -> Option<&str> {
        self.product_name
            .as_deref()
            .or(self.file_description.as_deref())
    }

    pub fn is_empty(&self) -> bool {
        self.product_name.is_none()
            && self.company_name.is_none()
            && self.signer_org.is_none()
            && self.file_description.is_none()
    }
}

static SIGNER_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn signer_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    SIGNER_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 离线读取 PE 可执行文件/DLL 的 Authenticode 签名主体组织名（带路径缓存，绝不联网）
pub fn read_authenticode_signer(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let key = normalize_path_ref(path);
    if let Ok(cache) = signer_cache().lock()
        && let Some(cached) = cache.get(&key)
    {
        return cached.clone();
    }

    let signer = read_authenticode_signer_uncached(path);
    if let Ok(mut cache) = signer_cache().lock() {
        if cache.len() > 8192 {
            cache.clear();
        }
        cache.insert(key, signer.clone());
    }
    signer
}

/// 融合数字签名与 PE 版本资源，提取单个可执行文件的完整软件身份 DNA
pub fn extract_software_dna(path: &Path) -> SoftwareDna {
    let pe = read_pe_version_info(path);
    let signer_org = read_authenticode_signer(path);

    match pe {
        Some(info) => SoftwareDna {
            product_name: info.product_name,
            company_name: info.company_name,
            signer_org,
            file_description: info.file_description,
            file_version: info.file_version,
        },
        None => SoftwareDna {
            signer_org,
            ..SoftwareDna::default()
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedDnaEntry {
    modified_secs: i64,
    file_size: u64,
    dna: SoftwareDna,
}

#[derive(Debug, Default)]
struct DnaCacheState {
    loaded_from_disk: bool,
    entries: HashMap<String, CachedDnaEntry>,
}

static DNA_CACHE: OnceLock<Mutex<DnaCacheState>> = OnceLock::new();

fn dna_cache() -> &'static Mutex<DnaCacheState> {
    DNA_CACHE.get_or_init(|| Mutex::new(DnaCacheState::default()))
}

fn dna_cache_file_path() -> PathBuf {
    default_cache_dir().join("software_dna_v1.json")
}

fn ensure_dna_cache_loaded(state: &mut DnaCacheState) {
    if state.loaded_from_disk {
        return;
    }
    state.loaded_from_disk = true;
    let path = dna_cache_file_path();
    if let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(parsed) = serde_json::from_str::<HashMap<String, CachedDnaEntry>>(&raw)
    {
        state.entries = parsed;
    }
}

fn save_dna_cache_to_disk(entries: &HashMap<String, CachedDnaEntry>) {
    let path = dna_cache_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string(entries) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json.as_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, &path).or_else(|_| {
            let _ = std::fs::remove_file(&path);
            std::fs::rename(&tmp, &path)
        });
    }
}

/// 批量并发去重提取软件身份 DNA，并复用本地路径级 `(mtime, size)` 缓存（命中时零读盘 IO）
pub fn extract_software_dna_batch(
    requests: &[(String, PathBuf, i64, u64)],
) -> HashMap<String, SoftwareDna> {
    if requests.is_empty() {
        return HashMap::new();
    }

    // 1. 按规范化路径去重
    let mut unique: HashMap<String, (PathBuf, i64, u64)> = HashMap::with_capacity(requests.len());
    for (raw_key, path, mtime, size) in requests {
        let key = normalize_path_key(raw_key);
        if !key.is_empty() {
            unique
                .entry(key)
                .or_insert_with(|| (path.clone(), *mtime, *size));
        }
    }

    let mut results: HashMap<String, SoftwareDna> = HashMap::with_capacity(unique.len());
    let mut misses: Vec<(String, PathBuf, i64, u64)> = Vec::new();

    // 2. 查询内存 + 本地磁盘缓存
    if let Ok(mut cache) = dna_cache().lock() {
        ensure_dna_cache_loaded(&mut cache);
        for (key, (path, mtime, size)) in unique {
            if let Some(entry) = cache.entries.get(&key)
                && entry.modified_secs == mtime
                && entry.file_size == size
                && (mtime != 0 || size != 0)
            {
                results.insert(key, entry.dna.clone());
                continue;
            }
            misses.push((key, path, mtime, size));
        }
    } else {
        for (key, (path, mtime, size)) in unique {
            misses.push((key, path, mtime, size));
        }
    }

    if misses.is_empty() {
        return results;
    }

    // 3. 并发提取未命中的真实文件 DNA（过滤掉模拟树中的虚拟路径，避免无效磁盘 IO）
    let computed: Vec<(String, i64, u64, SoftwareDna, bool)> = misses
        .into_par_iter()
        .map(|(key, path, mtime, size)| {
            if path.is_file() {
                let dna = extract_software_dna(&path);
                (key, mtime, size, dna, true)
            } else {
                (key, mtime, size, SoftwareDna::default(), false)
            }
        })
        .collect();

    // 4. 写回缓存并按需落盘
    let mut dirty = false;
    let mut snapshot_for_disk: Option<HashMap<String, CachedDnaEntry>> = None;
    if let Ok(mut cache) = dna_cache().lock() {
        if cache.entries.len() > 16_384 {
            cache.entries.clear();
        }
        for (key, mtime, size, dna, is_real_file) in computed {
            if is_real_file && (mtime != 0 || size != 0) {
                cache.entries.insert(
                    key.clone(),
                    CachedDnaEntry {
                        modified_secs: mtime,
                        file_size: size,
                        dna: dna.clone(),
                    },
                );
                dirty = true;
            }
            results.insert(key, dna);
        }
        if dirty {
            snapshot_for_disk = Some(cache.entries.clone());
        }
    } else {
        for (key, _, _, dna, _) in computed {
            results.insert(key, dna);
        }
    }

    if let Some(entries) = snapshot_for_disk {
        save_dna_cache_to_disk(&entries);
    }

    results
}

#[cfg(target_os = "windows")]
fn read_authenticode_signer_uncached(path: &Path) -> Option<String> {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Security::Cryptography::{
        CERT_FIND_SUBJECT_CERT, CERT_INFO, CERT_NAME_SIMPLE_DISPLAY_TYPE,
        CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
        CERT_QUERY_OBJECT_FILE, CMSG_SIGNER_INFO, CMSG_SIGNER_INFO_PARAM, CertCloseStore,
        CertFindCertificateInStore, CertFreeCertificateContext, CertGetNameStringW,
        CryptMsgClose, CryptMsgGetParam, CryptQueryObject, HCERTSTORE, PKCS_7_ASN_ENCODING,
        X509_ASN_ENCODING,
    };

    struct StoreGuard(HCERTSTORE);
    impl Drop for StoreGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CertCloseStore(Some(self.0), 0);
                }
            }
        }
    }

    struct MsgGuard(*mut c_void);
    impl Drop for MsgGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = CryptMsgClose(Some(self.0));
                }
            }
        }
    }

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut store = HCERTSTORE::default();
    let mut msg: *mut c_void = std::ptr::null_mut();

    let ok = unsafe {
        CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            wide.as_ptr().cast::<c_void>(),
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
            CERT_QUERY_FORMAT_FLAG_BINARY,
            0,
            None,
            None,
            None,
            Some(&mut store),
            Some(&mut msg),
            None,
        )
        .is_ok()
    };
    if !ok || store.is_invalid() || msg.is_null() {
        return None;
    }

    let _store_guard = StoreGuard(store);
    let _msg_guard = MsgGuard(msg);

    // 1. 获取 CMSG_SIGNER_INFO 大小与内容
    let mut signer_info_size: u32 = 0;
    let size_ok = unsafe {
        CryptMsgGetParam(
            msg,
            CMSG_SIGNER_INFO_PARAM,
            0,
            None,
            &mut signer_info_size,
        )
        .is_ok()
    };
    if !size_ok || signer_info_size == 0 || signer_info_size > 1024 * 1024 {
        return None;
    }

    let mut signer_buf = vec![0u8; signer_info_size as usize];
    let data_ok = unsafe {
        CryptMsgGetParam(
            msg,
            CMSG_SIGNER_INFO_PARAM,
            0,
            Some(signer_buf.as_mut_ptr().cast::<c_void>()),
            &mut signer_info_size,
        )
        .is_ok()
    };
    if !data_ok {
        return None;
    }

    let signer_info = unsafe { &*(signer_buf.as_ptr().cast::<CMSG_SIGNER_INFO>()) };
    let cert_info = CERT_INFO {
        Issuer: signer_info.Issuer,
        SerialNumber: signer_info.SerialNumber,
        ..Default::default()
    };

    let cert_ctx = unsafe {
        CertFindCertificateInStore(
            store,
            X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
            0,
            CERT_FIND_SUBJECT_CERT,
            Some((&cert_info as *const CERT_INFO).cast::<c_void>()),
            None,
        )
    };
    if cert_ctx.is_null() {
        return None;
    }

    let mut name_buf = [0u16; 256];
    let written = unsafe {
        CertGetNameStringW(
            cert_ctx,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            None,
            Some(&mut name_buf),
        )
    };
    unsafe {
        let _ = CertFreeCertificateContext(Some(cert_ctx));
    }

    if written <= 1 {
        return None;
    }
    let len = (written as usize)
        .saturating_sub(1)
        .min(name_buf.len());
    let signer = OsString::from_wide(&name_buf[..len])
        .to_string_lossy()
        .trim()
        .to_string();
    if signer.is_empty() {
        None
    } else {
        Some(signer)
    }
}

#[cfg(not(target_os = "windows"))]
fn read_authenticode_signer_uncached(_path: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn unsigned_file_returns_none_gracefully_and_signed_system_exe_works() {
        let tmp = TempDir::new().unwrap();
        let fake_exe = tmp.path().join("unsigned.exe");
        std::fs::write(&fake_exe, b"not a signed pe").unwrap();
        assert_eq!(read_authenticode_signer(&fake_exe), None);
        assert!(extract_software_dna(&fake_exe).is_empty());

        #[cfg(target_os = "windows")]
        {
            // 尝试常见的本机带内嵌签名的可执行文件（如 powershell / explorer / git 等）
            let candidates = [
                r"C:\Program Files\Git\cmd\git.exe",
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                r"C:\Windows\explorer.exe",
            ];
            let mut found_signed = false;
            for c in candidates {
                let p = Path::new(c);
                if p.is_file() {
                    let dna = extract_software_dna(p);
                    if dna.signer_org.is_some() || dna.company_name.is_some() {
                        found_signed = true;
                        break;
                    }
                }
            }
            assert!(found_signed, "应能从本机系统或常见软件中提取出数字签名或 PE 厂商信息");
        }
    }
}
