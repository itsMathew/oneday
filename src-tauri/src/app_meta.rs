// app_meta.rs — Extract human-readable app display name and icon from Windows .exe paths

#[derive(Debug, Clone)]
pub struct ExeMetadata {
    pub display_name: String,
    pub icon_data_url: Option<String>,
}
//

#[cfg(target_os = "windows")]
pub fn extract_exe_metadata(exe_path: &str, fallback_exe: &str) -> ExeMetadata {
    let display_name =
        get_file_description(exe_path).unwrap_or_else(|| prettify_exe_name(fallback_exe));
    let icon_data_url = get_exe_icon_data_url(exe_path);
    ExeMetadata {
        display_name,
        icon_data_url,
    }
}

#[cfg(not(target_os = "windows"))]
pub fn extract_exe_metadata(_exe_path: &str, fallback_exe: &str) -> ExeMetadata {
    ExeMetadata {
        display_name: prettify_exe_name(fallback_exe),
        icon_data_url: None,
    }
}

pub fn prettify_exe_name(exe: &str) -> String {
    let stem = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".EXE"))
        .unwrap_or(exe);
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => exe.to_string(),
    }
}

#[cfg(target_os = "windows")]
fn get_file_description(exe_path: &str) -> Option<String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    let wide_path: Vec<u16> = exe_path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), Some(&mut handle));
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            handle,
            size,
            buf.as_mut_ptr() as *mut c_void,
        )
        .is_err()
        {
            return None;
        }

        // Query translation table
        let trans_query: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut trans_ptr: *mut c_void = std::ptr::null_mut();
        let mut trans_len: u32 = 0;
        if !VerQueryValueW(
            buf.as_ptr() as *const c_void,
            PCWSTR(trans_query.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            || trans_len < 4
        {
            return None;
        }

        let lang_cp = *(trans_ptr as *const u32);
        let lang = lang_cp & 0xFFFF;
        let cp = (lang_cp >> 16) & 0xFFFF;

        for field in ["FileDescription", "ProductName"] {
            let sub = format!("\\StringFileInfo\\{:04x}{:04x}\\{}", lang, cp, field);
            let sub_wide: Vec<u16> = sub.encode_utf16().chain(Some(0)).collect();
            let mut val_ptr: *mut c_void = std::ptr::null_mut();
            let mut val_len: u32 = 0;
            if VerQueryValueW(
                buf.as_ptr() as *const c_void,
                PCWSTR(sub_wide.as_ptr()),
                &mut val_ptr,
                &mut val_len,
            )
            .as_bool()
                && val_len > 1
                && !val_ptr.is_null()
            {
                let slice = std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
                let s = String::from_utf16_lossy(slice)
                    .trim_matches('\0')
                    .trim()
                    .to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn get_exe_icon_data_url(exe_path: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    let wide_path: Vec<u16> = exe_path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide_path.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if res == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        let hicon = shfi.hIcon;

        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            let _ = DestroyIcon(hicon);
            return None;
        }

        let size: i32 = 16;
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: size, // bottom-up BMP
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: (size * size * 4) as u32,
            ..Default::default()
        };

        let hdc = CreateCompatibleDC(None);
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let lines = GetDIBits(
            hdc,
            icon_info.hbmColor,
            0,
            size as u32,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let _ = DeleteDC(hdc);
        if !icon_info.hbmColor.is_invalid() {
            let _ = DeleteObject(icon_info.hbmColor);
        }
        if !icon_info.hbmMask.is_invalid() {
            let _ = DeleteObject(icon_info.hbmMask);
        }
        let _ = DestroyIcon(hicon);

        if lines == 0 {
            return None;
        }

        // Build a 14-byte BITMAPFILEHEADER + 40-byte BITMAPINFOHEADER + 32-bit BGRA pixels
        let pixel_bytes = pixels.len() as u32;
        let file_size = 14 + 40 + pixel_bytes;
        let mut bmp = Vec::with_capacity(file_size as usize);

        // BITMAPFILEHEADER
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&file_size.to_le_bytes());
        bmp.extend_from_slice(&0u16.to_le_bytes());
        bmp.extend_from_slice(&0u16.to_le_bytes());
        bmp.extend_from_slice(&54u32.to_le_bytes());

        // BITMAPINFOHEADER
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&size.to_le_bytes());
        bmp.extend_from_slice(&size.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        bmp.extend_from_slice(&pixel_bytes.to_le_bytes());
        bmp.extend_from_slice(&0i32.to_le_bytes());
        bmp.extend_from_slice(&0i32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());

        bmp.extend_from_slice(&pixels);
        Some(format!("data:image/bmp;base64,{}", STANDARD.encode(&bmp)))
    }
}
