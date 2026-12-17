//! Everything that differs between Windows and macOS.
use std::path::PathBuf;

/// Where config.json / history.csv / widget.log live.
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let d = PathBuf::from(home).join("Library/Application Support/EcoFlow Widget");
        let _ = std::fs::create_dir_all(&d);
        d
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
    }
}

/// Open a file in the default app.
pub fn open(path: &std::path::Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
}

/// Font files: (regular, bold, symbols, mono, icon font)
pub fn fonts() -> [Option<PathBuf>; 5] {
    let first = |c: &[&str]| c.iter().map(PathBuf::from).find(|p| p.exists());
    #[cfg(windows)]
    {
        [
            first(&[r"C:\Windows\Fonts\segoeui.ttf"]),
            first(&[r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\arialbd.ttf"]),
            first(&[r"C:\Windows\Fonts\seguisym.ttf"]),
            first(&[r"C:\Windows\Fonts\consola.ttf"]),
            first(&[r"C:\Windows\Fonts\SegoeIcons.ttf"]),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        [
            first(&["/System/Library/Fonts/Supplemental/Arial.ttf", "/Library/Fonts/Arial.ttf"]),
            first(&["/System/Library/Fonts/Supplemental/Arial Bold.ttf", "/Library/Fonts/Arial Bold.ttf"]),
            first(&["/System/Library/Fonts/Apple Symbols.ttf"]),
            first(&["/System/Library/Fonts/Supplemental/Courier New.ttf"]),
            None,
        ]
    }
}

/// Glyphs for menu / settings tabs: Segoe Fluent icons on Windows, plain symbols elsewhere.
pub struct Icons { pub widget: &'static str, pub strip: &'static str, pub history: &'static str, pub settings: &'static str,
    pub power: &'static str, pub stations: &'static str, pub link: &'static str, pub look: &'static str, pub update: &'static str }
#[cfg(windows)]
pub const ICONS: Icons = Icons { widget: "\u{ECA5}", strip: "\u{E7F4}", history: "\u{E81C}", settings: "\u{E713}", power: "\u{E7E8}",
    stations: "\u{E80F}", link: "\u{E71B}", look: "\u{E771}", update: "\u{E895}" };
#[cfg(not(windows))]
pub const ICONS: Icons = Icons { widget: "▦", strip: "▭", history: "◷", settings: "⚙", power: "⏻", stations: "⌂", link: "⇄", look: "◐", update: "⟳" };

/// Tray / menu-bar icon size in pixels.
pub fn tray_size() -> u32 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
        let s = GetSystemMetricsForDpi(49, GetDpiForSystem());
        if s > 0 { s as u32 } else { 16 }
    }
    #[cfg(not(windows))]
    { 36 } // macOS menu bar: 18 pt @2x
}

/// Light taskbar / menu bar → icons should use dark colours.
pub fn light_bar() -> bool {
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme")).map(|v| v == 1).unwrap_or(false)
    }
    #[cfg(target_os = "macos")]
    {
        // "Dark" is printed only in dark mode
        std::process::Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).output()
            .map(|o| !String::from_utf8_lossy(&o.stdout).contains("Dark")).unwrap_or(true)
    }
}

/// Usable desktop rect in physical pixels (without taskbar / menu bar). None = ask the window system.
pub fn work_area() -> Option<[f32; 4]> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};
        let mut r = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as _, 0); }
        Some([r.left as f32, r.top as f32, r.right as f32, r.bottom as f32])
    }
    #[cfg(not(windows))]
    { None }
}

/// Tray lives at the top of the screen (macOS menu bar) rather than the bottom.
pub const TRAY_ON_TOP: bool = cfg!(target_os = "macos");

/// Native rounded corners for our borderless window (Windows 11). Returns true when done.
pub fn round_corners(title: &str) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
        use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let h = FindWindowW(std::ptr::null(), t.as_ptr());
            if h.is_null() { return false; }
            let pref = DWMWCP_ROUND;
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as _, 4);
        }
        true
    }
    #[cfg(not(windows))]
    { let _ = title; true }
}

/// Password storage: DPAPI blob on Windows, Keychain on macOS (config keeps only a marker).
pub mod dpapi {
    #[cfg(windows)]
    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
        unsafe {
            let inp = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
            let ok = if protect {
                CryptProtectData(&inp, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
            } else {
                CryptUnprotectData(&inp, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
            };
            if ok == 0 { return None; }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as _);
            Some(v)
        }
    }
    #[cfg(windows)]
    pub fn protect(s: &str) -> String {
        use base64::Engine;
        run(s.as_bytes(), true).map(|v| base64::engine::general_purpose::STANDARD.encode(v)).unwrap_or_default()
    }
    #[cfg(windows)]
    pub fn unprotect(s: &str) -> Option<String> {
        use base64::Engine;
        let raw = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
        String::from_utf8(run(&raw, false)?).ok()
    }

    #[cfg(target_os = "macos")]
    const SERVICE: &str = "EcoFlow Widget";
    #[cfg(target_os = "macos")]
    pub fn protect(s: &str) -> String {
        let ok = std::process::Command::new("security")
            .args(["add-generic-password", "-U", "-s", SERVICE, "-a", "app_password", "-w", s])
            .status().map(|st| st.success()).unwrap_or(false);
        if ok { "keychain".into() } else { String::new() }
    }
    #[cfg(target_os = "macos")]
    pub fn unprotect(_s: &str) -> Option<String> {
        let o = std::process::Command::new("security").args(["find-generic-password", "-s", SERVICE, "-a", "app_password", "-w"]).output().ok()?;
        if !o.status.success() { return None; }
        Some(String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string())
    }
}

pub mod autostart {
    #[cfg(windows)]
    use winreg::{enums::*, RegKey};
    #[cfg(windows)]
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    #[cfg(windows)]
    const NAME: &str = "EcoFlowWidget";
    #[cfg(windows)]
    pub fn enabled() -> bool {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(KEY).and_then(|k| k.get_value::<String, _>(NAME)).is_ok()
    }
    #[cfg(windows)]
    pub fn set(on: bool) {
        if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(KEY, KEY_SET_VALUE) {
            if on {
                if let Ok(exe) = std::env::current_exe() { let _ = k.set_value(NAME, &format!("\"{}\"", exe.display())); }
            } else { let _ = k.delete_value(NAME); }
        }
    }

    #[cfg(target_os = "macos")]
    fn plist() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/LaunchAgents/com.dinoxtech.ecoflowwidget.plist")
    }
    #[cfg(target_os = "macos")]
    pub fn enabled() -> bool { plist().exists() }
    #[cfg(target_os = "macos")]
    pub fn set(on: bool) {
        let p = plist();
        if !on { let _ = std::fs::remove_file(&p); return; }
        let Ok(exe) = std::env::current_exe() else { return };
        let body = format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.dinoxtech.ecoflowwidget</string>
  <key>ProgramArguments</key><array><string>{}</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
"#, exe.display());
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(&p, body);
    }
}
