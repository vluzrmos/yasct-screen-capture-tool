use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, SYSTEMTIME};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::{
    CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DI_NORMAL, DrawIconEx, GetSystemMetrics, HICON, ICONINFO, IDYES,
    IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
    MB_YESNO, MessageBoxW, SM_CXICON, SM_CXSMICON, SW_SHOWNORMAL,
};

use crate::registry::{RegKey, Root};

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn open_url(url: &str) {
    let op = to_wide("open");
    let target = to_wide(url);
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Modern COM `IFileSaveDialog` (Vista+/Win10/Win11) — fully compatible with OneDrive,
/// Google Drive, and other cloud-synced folders where legacy `GetSaveFileNameW` fails.
pub fn modern_save_file_dialog(
    owner: HWND,
    title: &str,
    default_name: &str,
    default_ext: &str,
    filters: &[(&str, &str)],
) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND as WinHwnd;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NOTESTFILECREATE,
        FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, PCWSTR};

    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;

        if let Ok(mut opts) = dialog.GetOptions() {
            // FOS_NOTESTFILECREATE: evita erros genéricos prematuros no diálogo em pastas do
            // OneDrive (Files On-Demand) ou sob Acesso Controlado a Pastas, permitindo que o
            // YASCT capture falhas reais de gravação e exiba o diagnóstico adequado ao usuário.
            opts |=
                FOS_OVERWRITEPROMPT | FOS_NOCHANGEDIR | FOS_FORCEFILESYSTEM | FOS_NOTESTFILECREATE;
            opts.0 &= !(FOS_FILEMUSTEXIST.0 | FOS_PATHMUSTEXIST.0);
            let _ = dialog.SetOptions(opts);
        }

        let _ = dialog.SetTitle(&HSTRING::from(title));
        let _ = dialog.SetFileName(&HSTRING::from(default_name));
        let _ = dialog.SetDefaultExtension(&HSTRING::from(default_ext));

        // Keep wide strings alive across SetFileTypes + Show
        let wide_pairs: Vec<(Vec<u16>, Vec<u16>)> = filters
            .iter()
            .map(|(name, spec)| (to_wide(name), to_wide(spec)))
            .collect();
        let specs: Vec<COMDLG_FILTERSPEC> = wide_pairs
            .iter()
            .map(|(n, s)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(n.as_ptr()),
                pszSpec: PCWSTR(s.as_ptr()),
            })
            .collect();
        if !specs.is_empty() {
            let _ = dialog.SetFileTypes(&specs);
            let _ = dialog.SetFileTypeIndex(1);
        }

        dialog.Show(WinHwnd(owner)).ok()?;

        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));

        path_str.map(PathBuf::from)
    }
}

pub fn save_text_file_dialog(owner: HWND, default_name: &str) -> Option<PathBuf> {
    modern_save_file_dialog(
        owner,
        "Salvar conteúdo como...",
        default_name,
        "txt",
        &[
            ("Arquivo de texto (*.txt)", "*.txt"),
            ("Todos os arquivos (*.*)", "*.*"),
        ],
    )
}

const CFA_REG_KEY: RegKey = RegKey::new(
    Root::LocalMachine,
    r"SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access",
);
const CFA_SETTINGS_URI: &str = "windowsdefender://ransomwareprotection";

/// Queries Windows Defender Controlled Folder Access (`EnableControlledFolderAccess`) from HKLM.
pub fn is_controlled_folder_access_enabled() -> Option<bool> {
    CFA_REG_KEY
        .read_dword("EnableControlledFolderAccess")
        .map(|v| v == 1)
}

fn classify_controlled_folder_access(
    parent_exists: bool,
    err: &std::io::Error,
    cfa_enabled: Option<bool>,
) -> bool {
    if !parent_exists {
        return false;
    }
    if err.kind() == std::io::ErrorKind::NotFound || err.raw_os_error() == Some(2) {
        return cfa_enabled != Some(false);
    }
    if err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(5) {
        return cfa_enabled == Some(true);
    }
    false
}

/// Returns `true` when saving to `path` failed in a pattern characteristic of Windows Defender
/// Controlled Folder Access (the target directory exists, yet file creation returned NotFound/PermissionDenied).
pub fn is_likely_controlled_folder_access_error(path: &Path, err: &std::io::Error) -> bool {
    let parent_exists = path.parent().is_some_and(|p| p.is_dir());
    let cfa_enabled = is_controlled_folder_access_enabled();
    classify_controlled_folder_access(parent_exists, err, cfa_enabled)
}

pub struct SaveErrorOutcome {
    pub opened_defender_settings: bool,
    pub toast_message: String,
}

/// Formats `(title, body)` for the save-error dialog depending on whether Controlled Folder Access
/// likely blocked the write.
pub fn format_save_error_message(
    path: &Path,
    err: &std::io::Error,
    is_cfa: bool,
    exe_path: Option<&Path>,
) -> (String, String) {
    if is_cfa {
        let exe_display = exe_path
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "yasct.exe".to_string());
        let title = "YASCT — Salvamento bloqueado pelo Windows".to_string();
        let body = format!(
            "Não foi possível salvar o arquivo em:\n{}\n\n\
            O recurso \"Acesso Controlado a Pastas\" do Windows Defender (proteção contra ransomware) \
            impediu que o YASCT gravasse nessa pasta protegida (como Documentos, Imagens, Área de Trabalho ou OneDrive).\n\n\
            Para permitir o salvamento:\n\
            1. Clique em \"Sim\" abaixo para abrir a Proteção contra ransomware do Windows.\n\
            2. Acesse \"Permitir um app por meio de Acesso a pastas controladas\" → \"+ Adicionar um aplicativo permitido\" → \"Aplicativos bloqueados recentemente\" (ou selecione:\n{exe_display}).\n\n\
            Deseja abrir as configurações de Proteção contra ransomware do Windows agora?",
            path.display()
        );
        (title, body)
    } else {
        let title = "YASCT — Erro ao salvar arquivo".to_string();
        let body = format!(
            "Não foi possível salvar o arquivo em:\n{}\n\nDetalhes: {err}",
            path.display()
        );
        (title, body)
    }
}

/// Shows a native Windows dialog explaining why saving failed, offering a one-click shortcut
/// to Windows Security Ransomware Protection when Controlled Folder Access is detected.
pub fn show_save_error_dialog(owner: HWND, path: &Path, err: &std::io::Error) -> SaveErrorOutcome {
    let is_cfa = is_likely_controlled_folder_access_error(path, err);
    let exe = std::env::current_exe().ok();
    let (title, body) = format_save_error_message(path, err, is_cfa, exe.as_deref());
    let title_w = to_wide(&title);
    let body_w = to_wide(&body);

    let flags = if is_cfa {
        MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND
    } else {
        MB_OK | MB_ICONERROR | MB_SETFOREGROUND
    };

    let res = unsafe { MessageBoxW(owner, body_w.as_ptr(), title_w.as_ptr(), flags) };
    let opened_defender_settings = if is_cfa && res == IDYES {
        open_url(CFA_SETTINGS_URI);
        true
    } else {
        false
    };

    let toast_message = if is_cfa {
        "Bloqueado pelo Acesso Controlado a Pastas do Windows".to_string()
    } else {
        format!("Falha ao salvar arquivo: {err}")
    };

    SaveErrorOutcome {
        opened_defender_settings,
        toast_message,
    }
}

/// Opens the native Windows color picker dialog (`ChooseColorW`).
/// Input and output are `(r, g, b)`.
pub fn pick_color_dialog(owner: HWND, initial: (u8, u8, u8)) -> Option<(u8, u8, u8)> {
    let mut custom_colors = [0x00FF_FFFFu32; 16];
    let init_ref = (initial.0 as u32) | ((initial.1 as u32) << 8) | ((initial.2 as u32) << 16);

    let mut cc: CHOOSECOLORW = unsafe { std::mem::zeroed() };
    cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = owner;
    cc.rgbResult = init_ref;
    cc.lpCustColors = custom_colors.as_mut_ptr();
    cc.Flags = CC_FULLOPEN | CC_RGBINIT;

    let ok = unsafe { ChooseColorW(&mut cc) };
    if ok != 0 {
        let r = (cc.rgbResult & 0xFF) as u8;
        let g = ((cc.rgbResult >> 8) & 0xFF) as u8;
        let b = ((cc.rgbResult >> 16) & 0xFF) as u8;
        Some((r, g, b))
    } else {
        None
    }
}

/// `MAKEINTRESOURCE(1)`: must match the id given to `set_icon_with_id` in `build.rs`.
///
/// This is an integer id disguised as a pointer, NOT a dangling pointer: replacing it with
/// `ptr::dangling()` (which is 2 for `u16`) makes Windows look for an icon that does not exist.
const APP_ICON_RESOURCE: *const u16 = std::ptr::without_provenance(1);

/// Loads the icon embedded in the executable, or null if it is missing.
pub fn load_app_icon(width: i32, height: i32) -> HICON {
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            APP_ICON_RESOURCE,
            IMAGE_ICON,
            width,
            height,
            LR_DEFAULTCOLOR,
        ) as HICON
    }
}

/// Icons for a window class, as `(hIcon, hIconSm)`.
///
/// They belong to the class for the whole process lifetime, so they must not be destroyed when a
/// window closes: the next window of the same class would show a generic icon.
pub fn window_class_icons() -> (HICON, HICON) {
    let (big, small) = unsafe {
        (
            GetSystemMetrics(SM_CXICON).max(32),
            GetSystemMetrics(SM_CXSMICON).max(16),
        )
    };
    (load_app_icon(big, big), load_app_icon(small, small))
}

/// Fallback 32x32 viewfinder icon generated in memory if the embedded resource isn't found.
pub fn create_fallback_icon() -> HICON {
    const SIZE: i32 = 32;

    #[rustfmt::skip]
    const PATTERN: [&str; 16] = [
        "................",
        ".####......####.",
        ".#............#.",
        ".#............#.",
        ".#............#.",
        "................",
        ".......##.......",
        "......####......",
        "......####......",
        ".......##.......",
        "................",
        ".#............#.",
        ".#............#.",
        ".#............#.",
        ".####......####.",
        "................",
    ];

    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = SIZE;
        bmi.bmiHeader.biHeight = -SIZE;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = null_mut();
        let hbm_color =
            CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbm_color.is_null() || bits.is_null() {
            return null_mut();
        }

        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let px = (x / 2) as usize;
                let py = (y / 2) as usize;
                let is_fg = PATTERN[py].as_bytes()[px] == b'#';
                let corner = (x == 0 || x == SIZE - 1) && (y == 0 || y == SIZE - 1);
                let color: u32 = if corner {
                    0x0000_0000
                } else if is_fg {
                    0xFF38_BDF8 // sky-400
                } else {
                    0xFF0F_172A // deep slate
                };
                pixels[(y * SIZE + x) as usize] = color;
            }
        }

        let mask_bits = [0u8; ((SIZE * SIZE) / 8) as usize];
        let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, mask_bits.as_ptr() as *const _);
        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let hicon = CreateIconIndirect(&icon_info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        hicon
    }
}

/// Renders a copy of `base_icon` with an orange notification dot (`#F97316`) in the top-right corner.
pub fn create_badged_tray_icon(base_icon: HICON) -> HICON {
    const SIZE: i32 = 32;

    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = SIZE;
        bmi.bmiHeader.biHeight = -SIZE;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = null_mut();
        let hbm_color =
            CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbm_color.is_null() || bits.is_null() {
            return null_mut();
        }

        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize);
        pixels.fill(0);

        let mem_dc = CreateCompatibleDC(null_mut());
        if !mem_dc.is_null() {
            let old = SelectObject(mem_dc, hbm_color);
            if !base_icon.is_null() {
                DrawIconEx(
                    mem_dc,
                    0,
                    0,
                    base_icon,
                    SIZE,
                    SIZE,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            }
            SelectObject(mem_dc, old);
            DeleteDC(mem_dc);
        }

        let cx = 24.5_f32;
        let cy = 7.5_f32;
        let r_inner = 5.3_f32;
        let r_outer = 7.0_f32;

        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = (x as f32 + 0.5) - cx;
                let dy = (y as f32 + 0.5) - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= r_inner {
                    pixels[(y * SIZE + x) as usize] = 0xFFF9_7316;
                } else if dist <= r_outer {
                    pixels[(y * SIZE + x) as usize] = 0xFF0F_172A;
                }
            }
        }

        let mask_bits = [0u8; ((SIZE * SIZE) / 8) as usize];
        let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, mask_bits.as_ptr() as *const _);
        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let hicon = CreateIconIndirect(&icon_info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        hicon
    }
}

/// Local date and time formatted for file names, e.g. `2026-12-28_14-30-05`.
pub fn file_timestamp() -> String {
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format_file_timestamp(&now)
}

fn format_file_timestamp(t: &SYSTEMTIME) -> String {
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;

    #[test]
    fn loads_embedded_app_icon_instead_of_fallback() {
        assert_eq!(APP_ICON_RESOURCE.addr(), 1);
        let icon = load_app_icon(32, 32);
        assert!(!icon.is_null(), "embedded icon not found");
        unsafe { DestroyIcon(icon) };
    }

    #[test]
    fn formats_file_timestamp_with_zero_padding() {
        let t = SYSTEMTIME {
            wYear: 2026,
            wMonth: 3,
            wDayOfWeek: 0,
            wDay: 7,
            wHour: 9,
            wMinute: 5,
            wSecond: 1,
            wMilliseconds: 0,
        };
        assert_eq!(format_file_timestamp(&t), "2026-03-07_09-05-01");
    }

    #[test]
    fn classifies_controlled_folder_access_errors() {
        let not_found_kind = Error::from(ErrorKind::NotFound);
        let not_found_raw = Error::from_raw_os_error(2);
        let perm_denied_kind = Error::from(ErrorKind::PermissionDenied);
        let perm_denied_raw = Error::from_raw_os_error(5);
        let other = Error::from(ErrorKind::Other);

        assert!(!classify_controlled_folder_access(
            false,
            &not_found_kind,
            Some(true)
        ));
        assert!(classify_controlled_folder_access(
            true,
            &not_found_kind,
            Some(true)
        ));
        assert!(classify_controlled_folder_access(
            true,
            &not_found_raw,
            None
        ));
        assert!(!classify_controlled_folder_access(
            true,
            &not_found_kind,
            Some(false)
        ));

        assert!(classify_controlled_folder_access(
            true,
            &perm_denied_kind,
            Some(true)
        ));
        assert!(classify_controlled_folder_access(
            true,
            &perm_denied_raw,
            Some(true)
        ));
        assert!(!classify_controlled_folder_access(
            true,
            &perm_denied_kind,
            Some(false)
        ));
        assert!(!classify_controlled_folder_access(
            true,
            &perm_denied_kind,
            None
        ));

        assert!(!classify_controlled_folder_access(true, &other, Some(true)));
    }

    #[test]
    fn formats_cfa_and_generic_save_error_messages() {
        let target = Path::new(r"C:\Users\alice\OneDrive\Documentos\YASCT_1.png");
        let exe = Path::new(r"C:\Users\alice\AppData\Local\Programs\YASCT\yasct.exe");
        let err = Error::from_raw_os_error(2);

        let (cfa_title, cfa_body) = format_save_error_message(target, &err, true, Some(exe));
        assert!(cfa_title.contains("bloqueado"));
        assert!(cfa_body.contains("Acesso Controlado a Pastas"));
        assert!(cfa_body.contains(&target.display().to_string()));
        assert!(cfa_body.contains(&exe.display().to_string()));

        let (gen_title, gen_body) = format_save_error_message(target, &err, false, Some(exe));
        assert!(gen_title.contains("Erro ao salvar"));
        assert!(gen_body.contains(&target.display().to_string()));
        assert!(gen_body.contains(&err.to_string()));
        assert!(!gen_body.contains("Acesso Controlado a Pastas"));
    }
}
