use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, HICON,
    IDI_APPLICATION, IMAGE_ICON, KillTimer, LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_CHECKED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow,
    SetTimer, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
    WM_APP, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSEXW, WS_OVERLAPPED,
};

use crate::capture::{self, CaptureMode};
use crate::dialog::{DialogKind, DialogResult, show_manual_update_dialog, show_modern_dialog};
use crate::editor;
use crate::export;
use crate::hotkeys::{self, HOTKEY_ID_AREA, HOTKEY_ID_FULL, HotkeyConfig, HotkeySpec};
use crate::ocr;
use crate::updater::{self, CURRENT_VERSION, CheckOutcome, REPO_URL, UpdateInfo};
use crate::win_util::{create_badged_tray_icon, create_fallback_icon, open_url, to_wide};

pub const TRAY_CLASS_NAME: &str = "YasctTrayWindowClass";
pub const WM_TRIGGER_CAPTURE: u32 = WM_APP + 2;

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_UPDATE_RESULT: u32 = WM_APP + 3;
const TRAY_UID: u32 = 1;

const TIMER_UPDATE_CHECK: usize = 1;
const TIMER_INITIAL_CHECK: usize = 2;
const UPDATE_POLL_WAKEUP_MS: u32 = 60 * 60 * 1000;

fn initial_check_delay_ms() -> u32 {
    45_000 + (std::process::id() % 60) * 1000
}

const IDM_CAPTURE_AREA: usize = 1001;
const IDM_CAPTURE_FULL: usize = 1002;
const IDM_EXIT: usize = 1003;
const IDM_CHECK_UPDATE_NOW: usize = 1004;
const IDM_TOGGLE_AUTO_UPDATE: usize = 1005;
const IDM_APPLY_UPDATE: usize = 1006;
const IDM_ABOUT: usize = 1007;
const IDM_HOTKEYS: usize = 1008;
const IDM_TOGGLE_STARTUP: usize = 1009;
const IDM_PRIMARY_CLICK_AREA: usize = 1010;
const IDM_PRIMARY_CLICK_FULL: usize = 1011;

static BUSY: AtomicBool = AtomicBool::new(false);
static AUTO_UPDATE_ENABLED: AtomicBool = AtomicBool::new(false);
static START_WITH_WINDOWS: AtomicBool = AtomicBool::new(true);
static PRIMARY_CLICK_FULLSCREEN: AtomicBool = AtomicBool::new(false);
static UPDATE_CHECK_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

static HOTKEY_CONFIG: Mutex<HotkeyConfig> = Mutex::new(HotkeyConfig {
    area: None,
    full: None,
});

static UPDATE_AVAILABLE: Mutex<Option<UpdateInfo>> = Mutex::new(None);
static PENDING_CHECK_OUTCOME: Mutex<Option<CheckOutcome>> = Mutex::new(None);

static mut TASKBAR_CREATED_MSG: u32 = 0;
static mut TRAY_ICON_NORMAL: HICON = null_mut();
static mut TRAY_ICON_BADGED: HICON = null_mut();

pub fn run_tray_app() {
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class_name = to_wide(TRAY_CLASS_NAME);

        let cx = GetSystemMetrics(SM_CXSMICON).max(16);
        let cy = GetSystemMetrics(SM_CYSMICON).max(16);
        let mut hicon = LoadImageW(
            hinstance,
            std::ptr::dangling::<u16>(),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        ) as HICON;
        if hicon.is_null() {
            hicon = create_fallback_icon();
        }
        if hicon.is_null() {
            hicon = LoadIconW(null_mut(), IDI_APPLICATION);
        }

        let badged = create_badged_tray_icon(hicon);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: hicon,
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: hicon,
        };

        if RegisterClassExW(&wc) == 0 {
            if !badged.is_null() {
                DestroyIcon(badged);
            }
            return;
        }

        let taskbar_msg_name = to_wide("TaskbarCreated");
        TASKBAR_CREATED_MSG = RegisterWindowMessageW(taskbar_msg_name.as_ptr());

        let title = to_wide("YASCT — Yet Another Screen Capture Tool");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );

        if hwnd.is_null() {
            if !badged.is_null() {
                DestroyIcon(badged);
            }
            return;
        }

        TRAY_ICON_NORMAL = hicon;
        TRAY_ICON_BADGED = if badged.is_null() { hicon } else { badged };

        if !add_tray_icon(hwnd) {
            DestroyWindow(hwnd);
            cleanup_icons();
            return;
        }

        let auto_enabled = updater::is_auto_update_enabled();
        AUTO_UPDATE_ENABLED.store(auto_enabled, Ordering::SeqCst);
        if auto_enabled {
            SetTimer(hwnd, TIMER_UPDATE_CHECK, UPDATE_POLL_WAKEUP_MS, None);
            SetTimer(hwnd, TIMER_INITIAL_CHECK, initial_check_delay_ms(), None);
        }

        // Start with Windows (checked by default on first run)
        let startup_enabled = updater::init_start_with_windows();
        START_WITH_WINDOWS.store(startup_enabled, Ordering::SeqCst);

        // Primary click behavior (Area Selection by default)
        let primary_full = updater::is_primary_click_fullscreen();
        PRIMARY_CLICK_FULLSCREEN.store(primary_full, Ordering::SeqCst);
        refresh_tray_icon(hwnd);

        // Load user-configured global hotkeys (none pre-registered by default)
        let hk_cfg = hotkeys::load_config();
        if let Ok(mut guard) = HOTKEY_CONFIG.lock() {
            *guard = hk_cfg;
        }
        warn_about_inactive_hotkeys(hwnd, &hotkeys::apply_hotkeys(hwnd, hk_cfg));

        // Pre-warm hidden HUD + Direct2D GPU context (1x1 px idle) on UI thread
        editor::prewarm_hud();

        // Pre-warm system font cache & Windows.Media.Ocr availability in background
        std::thread::spawn(|| {
            let _ = editor::renderer::enumerate_system_fonts();
            let _ = ocr::is_available();
            export::cleanup_shared_files();
        });

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        editor::cleanup_hud();
        hotkeys::unregister_all(hwnd);
        KillTimer(hwnd, TIMER_UPDATE_CHECK);
        KillTimer(hwnd, TIMER_INITIAL_CHECK);
        remove_tray_icon(hwnd);
        cleanup_icons();
    }
}

unsafe fn cleanup_icons() {
    unsafe {
        if !TRAY_ICON_BADGED.is_null() && TRAY_ICON_BADGED != TRAY_ICON_NORMAL {
            DestroyIcon(TRAY_ICON_BADGED);
        }
        TRAY_ICON_BADGED = null_mut();
        if !TRAY_ICON_NORMAL.is_null() {
            DestroyIcon(TRAY_ICON_NORMAL);
            TRAY_ICON_NORMAL = null_mut();
        }
    }
}

fn current_tray_icon_and_tip() -> (HICON, String) {
    let update_ver = UPDATE_AVAILABLE
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|u| u.version.clone()));

    unsafe {
        if let Some(ver) = update_ver {
            (
                TRAY_ICON_BADGED,
                format!("YASCT — Atualização v{ver} disponível!\nClique direito para atualizar"),
            )
        } else {
            let click_desc = if PRIMARY_CLICK_FULLSCREEN.load(Ordering::SeqCst) {
                "Clique esquerdo: tela inteira"
            } else {
                "Clique esquerdo: selecionar área"
            };
            (
                TRAY_ICON_NORMAL,
                format!("YASCT — Screen Capture\n{click_desc}\nBotão direito: menu"),
            )
        }
    }
}

unsafe fn add_tray_icon(hwnd: HWND) -> bool {
    let (hicon, tip_str) = current_tray_icon_and_tip();
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = hicon;

    let tip = to_wide(&tip_str);
    let max_len = nid.szTip.len().saturating_sub(1).min(tip.len());
    nid.szTip[..max_len].copy_from_slice(&tip[..max_len]);

    for attempt in 0..5 {
        if unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } != 0 {
            return true;
        }
        if attempt < 4 {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    false
}

unsafe fn refresh_tray_icon(hwnd: HWND) {
    let (hicon, tip_str) = current_tray_icon_and_tip();
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_ICON | NIF_TIP;
    nid.hIcon = hicon;

    let tip = to_wide(&tip_str);
    let max_len = nid.szTip.len().saturating_sub(1).min(tip.len());
    nid.szTip[..max_len].copy_from_slice(&tip[..max_len]);

    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

pub fn show_balloon(hwnd: HWND, title: &str, message: &str) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;

        let title_w = to_wide(title);
        let tlen = nid.szInfoTitle.len().saturating_sub(1).min(title_w.len());
        nid.szInfoTitle[..tlen].copy_from_slice(&title_w[..tlen]);

        let msg_w = to_wide(message);
        let mlen = nid.szInfo.len().saturating_sub(1).min(msg_w.len());
        nid.szInfo[..mlen].copy_from_slice(&msg_w[..mlen]);

        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    unsafe {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return;
        }

        let update_ver = UPDATE_AVAILABLE
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|u| u.version.clone()));

        if let Some(ver) = update_ver {
            let item_update = to_wide(&format!("Atualização disponível (v{ver})..."));
            AppendMenuW(hmenu, MF_STRING, IDM_APPLY_UPDATE, item_update.as_ptr());
            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
        }

        let item_area = to_wide("Selecionar Área");
        let item_full = to_wide("Capturar Tela Inteira");
        let item_primary_sub = to_wide("Clique principal");
        let item_primary_area = to_wide("Selecionar Área");
        let item_primary_full = to_wide("Tela Inteira");
        let item_hotkeys = to_wide("Atalhos...");
        let item_startup = to_wide("Iniciar com o Windows");
        let item_updates_sub = to_wide("Atualizações");
        let item_check_now = to_wide("Verificar atualizações agora");
        let item_auto = to_wide("Verificar atualizações automaticamente");
        let item_about = to_wide("Sobre o YASCT");
        let item_exit = to_wide("Fechar App");

        AppendMenuW(hmenu, MF_STRING, IDM_CAPTURE_AREA, item_area.as_ptr());
        AppendMenuW(hmenu, MF_STRING, IDM_CAPTURE_FULL, item_full.as_ptr());
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        // Submenu "Clique principal"
        let hprimary = CreatePopupMenu();
        if !hprimary.is_null() {
            let is_full = PRIMARY_CLICK_FULLSCREEN.load(Ordering::SeqCst);
            AppendMenuW(
                hprimary,
                MF_STRING | if !is_full { MF_CHECKED } else { MF_UNCHECKED },
                IDM_PRIMARY_CLICK_AREA,
                item_primary_area.as_ptr(),
            );
            AppendMenuW(
                hprimary,
                MF_STRING | if is_full { MF_CHECKED } else { MF_UNCHECKED },
                IDM_PRIMARY_CLICK_FULL,
                item_primary_full.as_ptr(),
            );
            AppendMenuW(
                hmenu,
                MF_POPUP,
                hprimary as usize,
                item_primary_sub.as_ptr(),
            );
        }

        AppendMenuW(hmenu, MF_STRING, IDM_HOTKEYS, item_hotkeys.as_ptr());
        let startup_flags = MF_STRING
            | if START_WITH_WINDOWS.load(Ordering::SeqCst) {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        AppendMenuW(
            hmenu,
            startup_flags,
            IDM_TOGGLE_STARTUP,
            item_startup.as_ptr(),
        );
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        // Submenu "Atualizações"
        let hsub = CreatePopupMenu();
        if !hsub.is_null() {
            AppendMenuW(
                hsub,
                MF_STRING,
                IDM_CHECK_UPDATE_NOW,
                item_check_now.as_ptr(),
            );
            let auto_flags = MF_STRING
                | if AUTO_UPDATE_ENABLED.load(Ordering::SeqCst) {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            AppendMenuW(hsub, auto_flags, IDM_TOGGLE_AUTO_UPDATE, item_auto.as_ptr());
            AppendMenuW(hmenu, MF_POPUP, hsub as usize, item_updates_sub.as_ptr());
        } else {
            AppendMenuW(
                hmenu,
                MF_STRING,
                IDM_CHECK_UPDATE_NOW,
                item_check_now.as_ptr(),
            );
        }

        AppendMenuW(hmenu, MF_STRING, IDM_ABOUT, item_about.as_ptr());
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
        AppendMenuW(hmenu, MF_STRING, IDM_EXIT, item_exit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);

        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(hmenu);
    }
}

fn spawn_background_update_check(hwnd: HWND, force: bool) {
    if !force && !updater::should_run_background_check() {
        return;
    }
    if UPDATE_CHECK_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let hwnd_raw = hwnd as isize;

    std::thread::spawn(move || {
        let outcome = updater::check_for_update(force);
        if let Ok(mut pending) = PENDING_CHECK_OUTCOME.lock() {
            *pending = Some(outcome);
        }
        UPDATE_CHECK_IN_FLIGHT.store(false, Ordering::SeqCst);
        unsafe {
            PostMessageW(hwnd_raw as HWND, WM_UPDATE_RESULT, 0, 0);
        }
    });
}

fn handle_background_update_result(hwnd: HWND) {
    let Some(outcome) = PENDING_CHECK_OUTCOME.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };

    match outcome {
        CheckOutcome::UpdateAvailable { info } => {
            let is_new = UPDATE_AVAILABLE
                .lock()
                .ok()
                .map(|g| g.as_ref().map(|u| u.version.as_str()) != Some(info.version.as_str()))
                .unwrap_or(true);

            let ver = info.version.clone();
            if let Ok(mut guard) = UPDATE_AVAILABLE.lock() {
                *guard = Some(info);
            }

            unsafe {
                refresh_tray_icon(hwnd);
            }

            if is_new {
                show_balloon(
                    hwnd,
                    "YASCT — Atualização disponível",
                    &format!(
                        "Nova versão v{ver} disponível. Clique com o botão direito no ícone para atualizar."
                    ),
                );
            }
        }
        CheckOutcome::UpToDate | CheckOutcome::NotModified | CheckOutcome::Error(_) => {}
    }
}

fn handle_update_dialog(hwnd: HWND, prefound: Option<UpdateInfo>) {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let outcome = show_manual_update_dialog(prefound);

    if let Some(info) = outcome.found_update {
        if let Ok(mut guard) = UPDATE_AVAILABLE.lock() {
            *guard = Some(info);
        }
        unsafe {
            refresh_tray_icon(hwnd);
        }
    }

    BUSY.store(false, Ordering::SeqCst);

    if outcome.should_exit_for_update {
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}

fn handle_about_dialog() {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let mode = if updater::is_installed_mode() {
        "Instalado"
    } else {
        "Portátil"
    };
    let auto_status = if AUTO_UPDATE_ENABLED.load(Ordering::SeqCst) {
        "Ativada (a cada 12 horas)"
    } else {
        "Desativada (100% offline)"
    };
    let ocr_langs: Vec<&str> = ocr::available_languages()
        .iter()
        .map(|l| l.short_label.as_str())
        .collect();
    let ocr_status = if ocr_langs.is_empty() {
        "Indisponível neste Windows".to_string()
    } else {
        format!("Ativo ({})", ocr_langs.join(", "))
    };

    let body = format!(
        "Nome: YASCT — Yet Another Screen Capture Tool (Rust)\nMantenedor: Vagner Luz do Carmo (@vluzrmos)\nGitHub: {REPO_URL}\nVersão: v{CURRENT_VERSION}\nBuild: {} ({}, {})\nModo: {mode}\nOCR Nativo (Windows.Media.Ocr): {ocr_status}\nAtualização automática: {auto_status}",
        env!("BUILD_GIT_HASH"),
        env!("BUILD_PROFILE"),
        env!("BUILD_TARGET"),
    );

    let res = show_modern_dialog(
        DialogKind::About,
        "Sobre — YASCT",
        "YASCT — Yet Another Screen Capture Tool",
        &body,
        Some(&body),
        Some("Abrir repositório no GitHub"),
    );

    if res == DialogResult::PrimaryAction {
        open_url(REPO_URL);
    }

    BUSY.store(false, Ordering::SeqCst);
}

fn handle_toggle_startup(hwnd: HWND) {
    let next = !START_WITH_WINDOWS.load(Ordering::SeqCst);
    START_WITH_WINDOWS.store(next, Ordering::SeqCst);
    updater::set_start_with_windows(next);
    if next {
        show_balloon(
            hwnd,
            "Iniciar com o Windows ativado",
            "O YASCT será iniciado automaticamente junto com o Windows.",
        );
    } else {
        show_balloon(
            hwnd,
            "Iniciar com o Windows desativado",
            "O YASCT não será mais iniciado automaticamente.",
        );
    }
}

fn handle_toggle_auto_update(hwnd: HWND) {
    let next = !AUTO_UPDATE_ENABLED.load(Ordering::SeqCst);
    AUTO_UPDATE_ENABLED.store(next, Ordering::SeqCst);
    updater::set_auto_update_enabled(next);

    unsafe {
        if next {
            SetTimer(hwnd, TIMER_UPDATE_CHECK, UPDATE_POLL_WAKEUP_MS, None);
            show_balloon(
                hwnd,
                "Atualizações automáticas ativadas",
                "O YASCT verificará novas versões no GitHub a cada 12 horas.",
            );
            spawn_background_update_check(hwnd, false);
        } else {
            KillTimer(hwnd, TIMER_UPDATE_CHECK);
            KillTimer(hwnd, TIMER_INITIAL_CHECK);
            show_balloon(
                hwnd,
                "Atualizações automáticas desativadas",
                "O YASCT permanecerá 100% offline até você verificar manualmente.",
            );
        }
    }
}

fn warn_about_inactive_hotkeys(hwnd: HWND, failed: &[HotkeySpec]) {
    if let Some(reason) = hotkeys::describe_failed_hotkeys(failed) {
        show_balloon(
            hwnd,
            "YASCT — Atalho indisponível",
            &format!("{reason} Escolha outra combinação em Atalhos... no menu do ícone."),
        );
    }
}

fn handle_hotkeys_dialog(hwnd: HWND) {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let current = HOTKEY_CONFIG.lock().map(|g| *g).unwrap_or_default();
    // The dialog applies every change (and reports conflicts) by itself
    let updated = hotkeys::show_hotkeys_dialog(hwnd, current);
    if let Ok(mut guard) = HOTKEY_CONFIG.lock() {
        *guard = updated;
    }

    BUSY.store(false, Ordering::SeqCst);
}

fn primary_click_mode() -> CaptureMode {
    if PRIMARY_CLICK_FULLSCREEN.load(Ordering::SeqCst) {
        CaptureMode::FullScreen
    } else {
        CaptureMode::AreaSelection
    }
}

fn handle_set_primary_click(hwnd: HWND, fullscreen: bool) {
    PRIMARY_CLICK_FULLSCREEN.store(fullscreen, Ordering::SeqCst);
    updater::set_primary_click_fullscreen(fullscreen);
    unsafe {
        refresh_tray_icon(hwnd);
    }
}

fn handle_capture_action(hwnd: HWND, mode: CaptureMode, from_menu: bool) {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    // Only pause briefly when launched from context menu so the popup menu disappears before BitBlt
    if from_menu {
        std::thread::sleep(std::time::Duration::from_millis(80));
    }

    if let Some(screen) = capture::capture_virtual_screen() {
        editor::run_capture_session(hwnd, &screen, mode);
    }

    BUSY.store(false, Ordering::SeqCst);
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if TASKBAR_CREATED_MSG != 0 && msg == TASKBAR_CREATED_MSG {
            add_tray_icon(hwnd);
            return 0;
        }

        match msg {
            WM_TRAYICON => {
                let event = (lparam & 0xFFFF) as u32;
                match event {
                    WM_LBUTTONUP => {
                        // Instant capture on primary click (no double-click timer delay!)
                        handle_capture_action(hwnd, primary_click_mode(), false);
                    }
                    WM_RBUTTONUP => {
                        show_context_menu(hwnd);
                    }
                    _ => {}
                }
                0
            }
            WM_TRIGGER_CAPTURE => {
                handle_capture_action(hwnd, primary_click_mode(), false);
                0
            }
            WM_TIMER => {
                if wparam == TIMER_INITIAL_CHECK {
                    KillTimer(hwnd, TIMER_INITIAL_CHECK);
                    if AUTO_UPDATE_ENABLED.load(Ordering::SeqCst) {
                        spawn_background_update_check(hwnd, false);
                    }
                } else if wparam == TIMER_UPDATE_CHECK && AUTO_UPDATE_ENABLED.load(Ordering::SeqCst)
                {
                    spawn_background_update_check(hwnd, false);
                }
                0
            }
            WM_UPDATE_RESULT => {
                handle_background_update_result(hwnd);
                0
            }
            WM_HOTKEY => {
                let id = wparam as i32;
                if id == HOTKEY_ID_AREA {
                    handle_capture_action(hwnd, CaptureMode::AreaSelection, false);
                } else if id == HOTKEY_ID_FULL {
                    handle_capture_action(hwnd, CaptureMode::FullScreen, false);
                }
                0
            }
            WM_COMMAND => {
                let cmd = wparam & 0xFFFF;
                match cmd {
                    IDM_CAPTURE_AREA => {
                        handle_capture_action(hwnd, CaptureMode::AreaSelection, true)
                    }
                    IDM_CAPTURE_FULL => handle_capture_action(hwnd, CaptureMode::FullScreen, true),
                    IDM_PRIMARY_CLICK_AREA => handle_set_primary_click(hwnd, false),
                    IDM_PRIMARY_CLICK_FULL => handle_set_primary_click(hwnd, true),
                    IDM_HOTKEYS => handle_hotkeys_dialog(hwnd),
                    IDM_TOGGLE_STARTUP => handle_toggle_startup(hwnd),
                    IDM_APPLY_UPDATE => {
                        let prefound = UPDATE_AVAILABLE.lock().ok().and_then(|g| g.clone());
                        handle_update_dialog(hwnd, prefound);
                    }
                    IDM_CHECK_UPDATE_NOW => handle_update_dialog(hwnd, None),
                    IDM_TOGGLE_AUTO_UPDATE => handle_toggle_auto_update(hwnd),
                    IDM_ABOUT => handle_about_dialog(),
                    IDM_EXIT => {
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
