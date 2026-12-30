//! 纯 Rust Windows 应用图标提取模块（零 `tauri::*` 耦合）：
//! 按优先级从注册表 DisplayIcon、主程序 `.exe`、快捷方式 `.lnk` 与安装目录内工程图标提取紧凑 Base64 PNG/SVG，
//! 通过 RAII 守卫确保所有 Win32 `HICON` / `HBITMAP` / `HDC` 句柄零泄漏，同时兼容旧版 24 位无 Alpha 图标蒙版。

use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;

use crate::model::AppRecord;

const MAX_SVG_BYTES: u64 = 32 * 1024;
const MAX_PNG_BYTES: u64 = 512 * 1024;
const DIRECT_PNG_PASS_THROUGH_BYTES: usize = 16 * 1024;
const TARGET_ICON_SIZE: u32 = 32;

/// 脱离扫描报告锁的轻量图标源描述，便于在后台线程并发提取
#[derive(Debug, Clone)]
pub struct AppIconSource {
    pub icon_path: Option<String>,
    pub icon_index: i32,
    pub executable_path: Option<String>,
    pub install_location: Option<String>,
    pub shortcuts: Vec<String>,
}

impl AppIconSource {
    pub fn from_app(app: &AppRecord) -> Self {
        Self {
            icon_path: app.icon_path.clone(),
            icon_index: app.icon_index,
            executable_path: app.executable_path.clone(),
            install_location: app.install_location.clone(),
            shortcuts: app.shortcuts.clone(),
        }
    }
}

/// 按多源回退链提取应用图标为 `data:image/png;base64,...` 或 `data:image/svg+xml;base64,...`
pub fn extract_app_icon_data_uri(source: &AppIconSource) -> Option<String> {
    // 1. 显式图标源（注册表 DisplayIcon / 商店 MRT Logo / 便携图标）
    if let Some(raw_path) = source.icon_path.as_deref()
        && let Some(uri) = extract_from_path(Path::new(raw_path), source.icon_index)
    {
        return Some(uri);
    }

    // 2. 主程序可执行文件
    if let Some(exe) = source.executable_path.as_deref() {
        let same_as_icon = source
            .icon_path
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(exe) && source.icon_index == 0);
        if !same_as_icon && let Some(uri) = extract_from_path(Path::new(exe), 0) {
            return Some(uri);
        }
    }

    // 3. 关联的快捷方式（.lnk）
    for shortcut in &source.shortcuts {
        if let Some(uri) = extract_from_path(Path::new(shortcut), 0) {
            return Some(uri);
        }
    }

    // 4. 安装目录内常见工程与本地图标文件（兼顾自研/开源应用目录）
    if let Some(install_dir) = source.install_location.as_deref()
        && let Some(candidate) = find_folder_icon_file(Path::new(install_dir))
        && let Some(uri) = extract_from_path(&candidate, 0)
    {
        return Some(uri);
    }

    None
}

/// 从单个路径按扩展名分派提取图标
pub fn extract_from_path(path: &Path, icon_index: i32) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "svg" => load_svg_data_uri(path),
        "png" => load_png_data_uri(path),
        "ico" => win32_extract_ico(path),
        "exe" | "dll" => win32_extract_pe_icon(path, icon_index),
        "lnk" => win32_extract_shell_icon(path),
        _ => None,
    }
}

fn find_folder_icon_file(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    const WELL_KNOWN_RELATIVES: &[&str] = &[
        r"assets\logo.svg",
        r"src-tauri\icons\32x32.png",
        r"src-tauri\icons\icon.ico",
        r"assets\icon.png",
        r"assets\icon.ico",
        r"icon.ico",
        r"app.ico",
        r"logo.ico",
        r"icon.png",
        r"logo.png",
        r"public\favicon.ico",
        r"public\favicon.png",
    ];
    for rel in WELL_KNOWN_RELATIVES {
        let p = dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten().take(40) {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("ico"))
        {
            return Some(p);
        }
    }
    None
}

fn load_svg_data_uri(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_SVG_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    if !text.to_ascii_lowercase().contains("<svg") {
        return None;
    }
    Some(format!(
        "data:image/svg+xml;base64,{}",
        BASE64_STANDARD.encode(&bytes)
    ))
}

fn load_png_data_uri(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() < 8 || meta.len() > MAX_PNG_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    if bytes.len() <= DIRECT_PNG_PASS_THROUGH_BYTES {
        return Some(format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(&bytes)
        ));
    }

    // 大尺寸 PNG（如 300×300 商店图）缩放到 32×32 后重新压缩，避免传输膨胀
    let mut decoder = png::Decoder::new(Cursor::new(&bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut raw = vec![0u8; buf_size];
    let info = reader.next_frame(&mut raw).ok()?;
    let rgba = frame_to_rgba(&raw[..info.buffer_size()], info.color_type)?;
    let (tw, th, scaled) = if info.width > 48 || info.height > 48 {
        (
            TARGET_ICON_SIZE,
            TARGET_ICON_SIZE,
            downsample_rgba(&rgba, info.width, info.height, TARGET_ICON_SIZE, TARGET_ICON_SIZE),
        )
    } else {
        (info.width, info.height, rgba)
    };
    encode_rgba_to_png_data_uri(&scaled, tw, th)
}

fn frame_to_rgba(raw: &[u8], color_type: png::ColorType) -> Option<Vec<u8>> {
    match color_type {
        png::ColorType::Rgba => Some(raw.to_vec()),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((raw.len() / 3) * 4);
            for chunk in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Some(out)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((raw.len() / 2) * 4);
            for chunk in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            Some(out)
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(raw.len() * 4);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            Some(out)
        }
        png::ColorType::Indexed => None,
    }
}

fn downsample_rgba(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dst_w * dst_h * 4) as usize];
    for dy in 0..dst_h {
        let sy0 = (dy * src_h) / dst_h;
        let sy1 = (((dy + 1) * src_h) / dst_h).max(sy0 + 1).min(src_h);
        for dx in 0..dst_w {
            let sx0 = (dx * src_w) / dst_w;
            let sx1 = (((dx + 1) * src_w) / dst_w).max(sx0 + 1).min(src_w);
            let mut acc_r = 0u64;
            let mut acc_g = 0u64;
            let mut acc_b = 0u64;
            let mut acc_a = 0u64;
            let mut count = 0u64;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let idx = ((sy * src_w + sx) * 4) as usize;
                    if let Some(px) = src.get(idx..idx + 4) {
                        let a = u64::from(px[3]);
                        // 使用预乘 Alpha 采样，避免透明边出现黑晕
                        acc_r += u64::from(px[0]) * a;
                        acc_g += u64::from(px[1]) * a;
                        acc_b += u64::from(px[2]) * a;
                        acc_a += a;
                        count += 1;
                    }
                }
            }
            let out_idx = ((dy * dst_w + dx) * 4) as usize;
            if count > 0 && acc_a > 0 {
                let avg_a = (acc_a / count).min(255) as u8;
                dst[out_idx] = (acc_r / acc_a).min(255) as u8;
                dst[out_idx + 1] = (acc_g / acc_a).min(255) as u8;
                dst[out_idx + 2] = (acc_b / acc_a).min(255) as u8;
                dst[out_idx + 3] = avg_a;
            }
        }
    }
    dst
}

fn encode_rgba_to_png_data_uri(rgba: &[u8], width: u32, height: u32) -> Option<String> {
    if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
        return None;
    }
    let mut out = Vec::with_capacity(2048);
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&out)
    ))
}

#[cfg(target_os = "windows")]
mod win32_imp {
    use std::ffi::OsStr;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{
        ExtractIconExW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE,
        LoadImageW,
    };
    use windows::core::PCWSTR;

    use super::{TARGET_ICON_SIZE, downsample_rgba, encode_rgba_to_png_data_uri};

    struct OwnedIcon(HICON);
    impl Drop for OwnedIcon {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(self.0);
                }
            }
        }
    }

    struct OwnedBitmap(HBITMAP);
    impl Drop for OwnedBitmap {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(self.0.0));
                }
            }
        }
    }

    struct OwnedDc(HDC);
    impl Drop for OwnedDc {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
    }

    fn to_wide_null(path: &Path) -> Vec<u16> {
        OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn win32_extract_ico(path: &Path) -> Option<String> {
        let wide = to_wide_null(path);
        let handle = unsafe {
            LoadImageW(
                None,
                PCWSTR(wide.as_ptr()),
                IMAGE_ICON,
                TARGET_ICON_SIZE as i32,
                TARGET_ICON_SIZE as i32,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            )
        };
        if let Ok(h) = handle
            && !h.is_invalid()
        {
            let owned = OwnedIcon(HICON(h.0));
            if let Some(uri) = hicon_to_png_data_uri(owned.0) {
                return Some(uri);
            }
        }
        win32_extract_pe_icon(path, 0)
    }

    pub fn win32_extract_pe_icon(path: &Path, icon_index: i32) -> Option<String> {
        if let Some(uri) = extract_icon_ex_single(path, icon_index) {
            return Some(uri);
        }
        if icon_index != 0 {
            return extract_icon_ex_single(path, 0);
        }
        None
    }

    fn extract_icon_ex_single(path: &Path, icon_index: i32) -> Option<String> {
        let wide = to_wide_null(path);
        let mut large = HICON::default();
        let count = unsafe {
            ExtractIconExW(
                PCWSTR(wide.as_ptr()),
                icon_index,
                Some(&mut large),
                None,
                1,
            )
        };
        if count == 0 || large.is_invalid() {
            return None;
        }
        let owned = OwnedIcon(large);
        hicon_to_png_data_uri(owned.0)
    }

    pub fn win32_extract_shell_icon(path: &Path) -> Option<String> {
        let wide = to_wide_null(path);
        let mut shfi = SHFILEINFOW::default();
        let res = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut shfi),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if res == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        let owned = OwnedIcon(shfi.hIcon);
        hicon_to_png_data_uri(owned.0)
    }

    fn read_dib_bgra(dc: HDC, bmp: HBITMAP, width: i32, height: i32) -> Option<Vec<u8>> {
        if width <= 0 || height <= 0 || width > 512 || height > 512 {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // 负高度表示自顶向下扫描行，避免输出上下颠倒
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = unsafe {
            GetDIBits(
                dc,
                bmp,
                0,
                height as u32,
                Some(buf.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return None;
        }
        Some(buf)
    }

    fn hicon_to_png_data_uri(hicon: HICON) -> Option<String> {
        let mut info = ICONINFO::default();
        unsafe {
            GetIconInfo(hicon, &mut info).ok()?;
        }
        let _color_guard = OwnedBitmap(info.hbmColor);
        let _mask_guard = OwnedBitmap(info.hbmMask);

        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        let _dc_guard = OwnedDc(dc);

        let (width, height, mut rgba) = if !info.hbmColor.is_invalid() {
            let mut bm = BITMAP::default();
            let got = unsafe {
                GetObjectW(
                    HGDIOBJ(info.hbmColor.0),
                    size_of::<BITMAP>() as i32,
                    Some((&mut bm as *mut BITMAP).cast()),
                )
            };
            if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
                return None;
            }
            let bgra = read_dib_bgra(dc, info.hbmColor, bm.bmWidth, bm.bmHeight)?;
            let all_zero_alpha = bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 0);
            let mask_bgra = if all_zero_alpha && !info.hbmMask.is_invalid() {
                read_dib_bgra(dc, info.hbmMask, bm.bmWidth, bm.bmHeight)
            } else {
                None
            };

            let mut out = vec![0u8; bgra.len()];
            for (i, px) in bgra.as_chunks::<4>().0.iter().enumerate() {
                let off = i * 4;
                out[off] = px[2];
                out[off + 1] = px[1];
                out[off + 2] = px[0];
                out[off + 3] = if all_zero_alpha {
                    if let Some(ref m) = mask_bgra {
                        // 旧版 24 位图标通过 AND 蒙版标记透明：蒙版像素为 0 表示不透明
                        if m[off] == 0 && m[off + 1] == 0 && m[off + 2] == 0 {
                            255
                        } else {
                            0
                        }
                    } else {
                        255
                    }
                } else {
                    px[3]
                };
            }
            (bm.bmWidth as u32, bm.bmHeight as u32, out)
        } else if !info.hbmMask.is_invalid() {
            // 单色图标：hbmMask 上半为 AND 蒙版，下半为 XOR 位图
            let mut bm = BITMAP::default();
            let got = unsafe {
                GetObjectW(
                    HGDIOBJ(info.hbmMask.0),
                    size_of::<BITMAP>() as i32,
                    Some((&mut bm as *mut BITMAP).cast()),
                )
            };
            if got == 0 || bm.bmWidth <= 0 || bm.bmHeight < 2 {
                return None;
            }
            let h = bm.bmHeight / 2;
            let full = read_dib_bgra(dc, info.hbmMask, bm.bmWidth, bm.bmHeight)?;
            let half_bytes = (bm.bmWidth as usize) * (h as usize) * 4;
            let and_plane = &full[..half_bytes];
            let xor_plane = &full[half_bytes..half_bytes * 2];
            let mut out = vec![0u8; half_bytes];
            for i in 0..(bm.bmWidth as usize * h as usize) {
                let off = i * 4;
                let transparent = and_plane[off] != 0 && xor_plane[off] == 0;
                if transparent {
                    out[off + 3] = 0;
                } else {
                    let v = xor_plane[off];
                    out[off] = v;
                    out[off + 1] = v;
                    out[off + 2] = v;
                    out[off + 3] = 255;
                }
            }
            (bm.bmWidth as u32, h as u32, out)
        } else {
            return None;
        };

        // 过滤全透明空图，交由前端展示首字母兜底徽章
        if rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
            return None;
        }

        let (final_w, final_h) = if width > 48 || height > 48 {
            rgba = downsample_rgba(&rgba, width, height, TARGET_ICON_SIZE, TARGET_ICON_SIZE);
            (TARGET_ICON_SIZE, TARGET_ICON_SIZE)
        } else {
            (width, height)
        };
        encode_rgba_to_png_data_uri(&rgba, final_w, final_h)
    }
}

#[cfg(not(target_os = "windows"))]
mod win32_imp {
    use std::path::Path;
    pub fn win32_extract_ico(_path: &Path) -> Option<String> {
        None
    }
    pub fn win32_extract_pe_icon(_path: &Path, _icon_index: i32) -> Option<String> {
        None
    }
    pub fn win32_extract_shell_icon(_path: &Path) -> Option<String> {
        None
    }
}

use win32_imp::{win32_extract_ico, win32_extract_pe_icon, win32_extract_shell_icon};

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn extracts_svg_and_png_project_icons_from_install_dir() {
        let tmp = TempDir::new().unwrap();
        let assets = tmp.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(
            assets.join("logo.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" fill="#1b568e"/></svg>"##,
        )
        .unwrap();

        let src = AppIconSource {
            icon_path: None,
            icon_index: 0,
            executable_path: None,
            install_location: Some(tmp.path().to_string_lossy().into_owned()),
            shortcuts: Vec::new(),
        };
        let uri = extract_app_icon_data_uri(&src).expect("应能从目录内提取 SVG 工程图标");
        assert!(uri.starts_with("data:image/svg+xml;base64,"));

        // 构造一个合法的 2×2 RGBA PNG 并测试直接读取
        let png_uri =
            encode_rgba_to_png_data_uri(&[255u8; 16], 2, 2).expect("2x2 PNG 编码应成功");
        let b64 = png_uri.strip_prefix("data:image/png;base64,").unwrap();
        let png_bytes = BASE64_STANDARD.decode(b64).unwrap();
        let png_path = tmp.path().join("icon.png");
        std::fs::write(&png_path, png_bytes).unwrap();

        let src_png = AppIconSource {
            icon_path: Some(png_path.to_string_lossy().into_owned()),
            icon_index: 0,
            executable_path: None,
            install_location: None,
            shortcuts: Vec::new(),
        };
        let loaded = extract_app_icon_data_uri(&src_png).expect("应能直接加载 PNG 图标");
        assert!(loaded.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn nonexistent_icon_source_returns_none_gracefully() {
        let src = AppIconSource {
            icon_path: Some(r"Z:\NonExistent\FakeApp\app.exe".to_string()),
            icon_index: 0,
            executable_path: Some(r"Z:\NonExistent\FakeApp\app.exe".to_string()),
            install_location: Some(r"Z:\NonExistent\FakeApp".to_string()),
            shortcuts: Vec::new(),
        };
        assert!(extract_app_icon_data_uri(&src).is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn extracts_real_icon_from_repo_ico_and_system_exe() {
        let repo_ico = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src-tauri")
            .join("icons")
            .join("icon.ico");
        if repo_ico.is_file() {
            let uri = extract_from_path(&repo_ico, 0).expect("应能从本仓 icon.ico 提取 PNG");
            assert!(uri.starts_with("data:image/png;base64,"));
            let b64 = uri.strip_prefix("data:image/png;base64,").unwrap();
            let decoded = BASE64_STANDARD.decode(b64).unwrap();
            assert!(decoded.starts_with(b"\x89PNG\r\n\x1a\n"));
        }

        let explorer = Path::new(r"C:\Windows\explorer.exe");
        if explorer.is_file() {
            let uri = extract_from_path(explorer, 0).expect("应能从 explorer.exe 提取真实图标");
            assert!(uri.starts_with("data:image/png;base64,"));
        }
    }
}
