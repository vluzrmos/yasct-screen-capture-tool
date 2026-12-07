use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Networking::WinHttp::{
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD,
    WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CUSTOM, WINHTTP_QUERY_ETAG,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_RETRY_AFTER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect,
    WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

use crate::win_util::to_wide;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/vluzrmos/yasct-screen-capture-tool";
const GITHUB_WEB_LATEST_URL: &str =
    "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/latest";
const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/vluzrmos/yasct-screen-capture-tool/releases/latest";
pub const UPDATE_CHECK_INTERVAL_SECS: u64 = 12 * 60 * 60;

const PORTABLE_ASSET_NAME: &str = "yasct-portable-x64.exe";
const INSTALLER_ASSET_NAME: &str = "yasct-setup-x64.exe";
const CHECKSUMS_ASSET_NAME: &str = "SHA256SUMS.txt";

const REG_SUBKEY: &str = "Software\\YASCT";
const REG_VALUE_AUTO_UPDATE: &str = "AutoUpdateCheck";
const REG_VALUE_LAST_UPDATE_CHECK: &str = "LastUpdateCheck";
const REG_VALUE_UPDATE_BACKOFF_UNTIL: &str = "UpdateBackoffUntil";
const REG_VALUE_LAST_UPDATE_ETAG: &str = "LastUpdateEtag";
const REG_VALUE_START_WITH_WINDOWS: &str = "StartWithWindows";
const REG_VALUE_PRIMARY_CLICK_FULL: &str = "PrimaryClickFullScreen";
const REG_RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const REG_RUN_VALUE_NAME: &str = "YASCT";
const INTERNET_SCHEME_HTTPS: i32 = 2;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub release_notes: String,
    pub portable_url: Option<String>,
    pub installer_url: Option<String>,
    pub checksums_url: Option<String>,
}

#[derive(Debug)]
pub enum CheckOutcome {
    UpdateAvailable { info: UpdateInfo },
    UpToDate,
    NotModified,
    Error(String),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

struct HttpResponse {
    status: u32,
    body: Vec<u8>,
    etag: Option<String>,
    location: Option<String>,
    retry_after: Option<String>,
    ratelimit_reset: Option<String>,
}

pub fn is_auto_update_enabled() -> bool {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }

        let val_name = to_wide(REG_VALUE_AUTO_UPDATE);
        let mut val_type: u32 = 0;
        let mut data: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut val_type,
            &mut data as *mut u32 as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);

        rc == 0 && val_type == REG_DWORD && data != 0
    }
}

pub fn set_auto_update_enabled(enabled: bool) {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        );
        if rc != 0 {
            return;
        }

        let val_name = to_wide(REG_VALUE_AUTO_UPDATE);
        let data: u32 = if enabled { 1 } else { 0 };
        RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_DWORD,
            &data as *const u32 as *const u8,
            std::mem::size_of::<u32>() as u32,
        );
        RegCloseKey(hkey);
    }
}

fn read_reg_string(value_name: &str) -> Option<String> {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let val_w = to_wide(value_name);
        let mut val_type: u32 = 0;
        let mut buf = vec![0u16; 256];
        let mut byte_len: u32 = (buf.len() * std::mem::size_of::<u16>()) as u32;
        let rc = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            &mut val_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        );
        RegCloseKey(hkey);
        if rc != 0 || val_type != REG_SZ {
            return None;
        }
        let units = (byte_len as usize) / std::mem::size_of::<u16>();
        let slice = &buf[..units.min(buf.len())];
        let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let s = String::from_utf16_lossy(&slice[..len]).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

fn write_reg_string(value_name: &str, value: &str) {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        ) != 0
        {
            return;
        }
        let val_w = to_wide(value_name);
        let data_w = to_wide(value);
        let byte_len = (data_w.len() * std::mem::size_of::<u16>()) as u32;
        RegSetValueExW(
            hkey,
            val_w.as_ptr(),
            0,
            REG_SZ,
            data_w.as_ptr() as *const u8,
            byte_len,
        );
        RegCloseKey(hkey);
    }
}

fn read_reg_u64(value_name: &str) -> u64 {
    read_reg_string(value_name)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

fn write_reg_u64(value_name: &str, value: u64) {
    write_reg_string(value_name, &value.to_string());
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Reads whether primary left-click on the tray icon triggers Full Screen (`true`)
/// or Area Selection (`false`, default).
pub fn is_primary_click_fullscreen() -> bool {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let val_name = to_wide(REG_VALUE_PRIMARY_CLICK_FULL);
        let mut val_type: u32 = 0;
        let mut data: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut val_type,
            &mut data as *mut u32 as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);
        rc == 0 && val_type == REG_DWORD && data != 0
    }
}

/// Persists primary left-click behavior (`false` = Area Selection, `true` = Full Screen).
pub fn set_primary_click_fullscreen(fullscreen: bool) {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        ) != 0
        {
            return;
        }
        let val_name = to_wide(REG_VALUE_PRIMARY_CLICK_FULL);
        let data: u32 = if fullscreen { 1 } else { 0 };
        RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_DWORD,
            &data as *const u32 as *const u8,
            std::mem::size_of::<u32>() as u32,
        );
        RegCloseKey(hkey);
    }
}

/// Initializes and returns the "Start with Windows" state.
/// Defaults to `true` (checked) on first run, and syncs `HKCU\...\Run\YASCT`.
pub fn init_start_with_windows() -> bool {
    let pref = read_start_with_windows_pref();
    let enabled = pref.unwrap_or(true);
    set_start_with_windows(enabled);
    enabled
}

fn read_start_with_windows_pref() -> Option<bool> {
    unsafe {
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let val_name = to_wide(REG_VALUE_START_WITH_WINDOWS);
        let mut val_type: u32 = 0;
        let mut data: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut val_type,
            &mut data as *mut u32 as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);
        if rc == 0 && val_type == REG_DWORD {
            Some(data != 0)
        } else {
            None
        }
    }
}

/// Persists the "Start with Windows" preference and updates `HKCU\...\Run\YASCT`.
pub fn set_start_with_windows(enabled: bool) {
    unsafe {
        // 1. Persist preference in HKCU\Software\YASCT\StartWithWindows
        let subkey = to_wide(REG_SUBKEY);
        let mut hkey: HKEY = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        ) == 0
        {
            let val_name = to_wide(REG_VALUE_START_WITH_WINDOWS);
            let data: u32 = if enabled { 1 } else { 0 };
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_DWORD,
                &data as *const u32 as *const u8,
                std::mem::size_of::<u32>() as u32,
            );
            RegCloseKey(hkey);
        }

        // 2. Register or remove HKCU\Software\Microsoft\Windows\CurrentVersion\Run\YASCT
        let run_subkey = to_wide(REG_RUN_SUBKEY);
        let mut run_key: HKEY = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            run_subkey.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut run_key,
            null_mut(),
        ) == 0
        {
            let run_val = to_wide(REG_RUN_VALUE_NAME);
            if enabled {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe.display());
                    let cmd_w = to_wide(&cmd);
                    let byte_len = (cmd_w.len() * std::mem::size_of::<u16>()) as u32;
                    RegSetValueExW(
                        run_key,
                        run_val.as_ptr(),
                        0,
                        REG_SZ,
                        cmd_w.as_ptr() as *const u8,
                        byte_len,
                    );
                }
            } else {
                RegDeleteValueW(run_key, run_val.as_ptr());
            }
            RegCloseKey(run_key);
        }
    }
}

pub fn cleanup_old_portable_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = append_ext(&exe, "old");
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
}

pub fn is_installed_mode() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("unins000.exe").exists()))
        .unwrap_or(false)
}

pub fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let cleaned = tag.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(remote_tag: &str, current: &str) -> bool {
    match (parse_semver(remote_tag), parse_semver(current)) {
        (Some(remote), Some(curr)) => remote > curr,
        _ => false,
    }
}

fn parse_release_json(json_bytes: &[u8]) -> Result<UpdateInfo, String> {
    let rel: GhRelease = serde_json::from_slice(json_bytes)
        .map_err(|e| format!("Resposta inválida da API do GitHub: {e}"))?;

    let version = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let portable_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(PORTABLE_ASSET_NAME))
        .map(|a| a.browser_download_url.clone());
    let installer_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(INSTALLER_ASSET_NAME))
        .map(|a| a.browser_download_url.clone());
    let checksums_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(CHECKSUMS_ASSET_NAME))
        .map(|a| a.browser_download_url.clone());

    Ok(UpdateInfo {
        version,
        tag_name: rel.tag_name,
        html_url: rel.html_url,
        release_notes: rel.body.trim().to_string(),
        portable_url,
        installer_url,
        checksums_url,
    })
}

fn should_run_background_check_at(
    now_secs: u64,
    last_check_secs: u64,
    backoff_until_secs: u64,
    interval_secs: u64,
) -> bool {
    if now_secs < backoff_until_secs {
        return false;
    }
    last_check_secs == 0 || now_secs.saturating_sub(last_check_secs) >= interval_secs
}

pub fn should_run_background_check() -> bool {
    should_run_background_check_at(
        unix_now_secs(),
        read_reg_u64(REG_VALUE_LAST_UPDATE_CHECK),
        read_reg_u64(REG_VALUE_UPDATE_BACKOFF_UNTIL),
        UPDATE_CHECK_INTERVAL_SECS,
    )
}

fn compute_backoff_until(
    now_secs: u64,
    status: u32,
    retry_after: Option<&str>,
    ratelimit_reset: Option<&str>,
) -> Option<u64> {
    if status != 403 && status != 429 {
        return None;
    }
    if let Some(secs) = retry_after.and_then(|s| s.trim().parse::<u64>().ok()) {
        return Some(now_secs.saturating_add(secs.clamp(60, 24 * 3600)));
    }
    if let Some(reset_ts) = ratelimit_reset.and_then(|s| s.trim().parse::<u64>().ok()) {
        if reset_ts > now_secs {
            return Some(
                reset_ts
                    .saturating_add(5)
                    .min(now_secs.saturating_add(24 * 3600)),
            );
        }
    }
    Some(now_secs.saturating_add(3600))
}

pub fn extract_tag_from_redirect_location(location: &str) -> Option<String> {
    let base = location.split(['?', '#']).next()?.trim().trim_end_matches('/');
    let (_, tag) = base.rsplit_once("/releases/tag/")?;
    if tag.is_empty() || tag.contains('/') {
        None
    } else {
        Some(tag.to_string())
    }
}

fn build_update_info_from_tag(tag: &str) -> UpdateInfo {
    let tag_name = tag.trim().to_string();
    let version = tag_name.trim_start_matches(['v', 'V']).to_string();
    UpdateInfo {
        version,
        html_url: format!("{REPO_URL}/releases/tag/{tag_name}"),
        release_notes: String::new(),
        portable_url: Some(format!(
            "{REPO_URL}/releases/download/{tag_name}/{PORTABLE_ASSET_NAME}"
        )),
        installer_url: Some(format!(
            "{REPO_URL}/releases/download/{tag_name}/{INSTALLER_ASSET_NAME}"
        )),
        checksums_url: Some(format!(
            "{REPO_URL}/releases/download/{tag_name}/{CHECKSUMS_ASSET_NAME}"
        )),
        tag_name,
    }
}

pub fn check_for_update(manual: bool) -> CheckOutcome {
    let now = unix_now_secs();
    if !manual {
        let last_check = read_reg_u64(REG_VALUE_LAST_UPDATE_CHECK);
        let backoff_until = read_reg_u64(REG_VALUE_UPDATE_BACKOFF_UNTIL);
        if !should_run_background_check_at(
            now,
            last_check,
            backoff_until,
            UPDATE_CHECK_INTERVAL_SECS,
        ) {
            return CheckOutcome::NotModified;
        }
    }

    write_reg_u64(REG_VALUE_LAST_UPDATE_CHECK, now);

    // Primary check via github.com/releases/latest HEAD redirect (avoids api.github.com 60 req/hr quota)
    let resp = match winhttp_request("HEAD", GITHUB_WEB_LATEST_URL, None, false, false) {
        Ok(r) => r,
        Err(e) => return CheckOutcome::Error(e),
    };

    if let Some(until) = compute_backoff_until(
        now,
        resp.status,
        resp.retry_after.as_deref(),
        resp.ratelimit_reset.as_deref(),
    ) {
        write_reg_u64(REG_VALUE_UPDATE_BACKOFF_UNTIL, until);
        return CheckOutcome::Error(
            "Limite temporário de requisições do GitHub atingido. Tente novamente mais tarde."
                .into(),
        );
    }

    if resp.status == 404 || resp.status == 200 {
        return CheckOutcome::UpToDate;
    }

    if !(300..400).contains(&resp.status) {
        return CheckOutcome::Error(format!(
            "GitHub retornou HTTP {} ao verificar atualizações.",
            resp.status
        ));
    }

    let Some(tag) = resp
        .location
        .as_deref()
        .and_then(extract_tag_from_redirect_location)
    else {
        return CheckOutcome::UpToDate;
    };

    if !is_newer_version(&tag, CURRENT_VERSION) {
        return CheckOutcome::UpToDate;
    }

    // Only call api.github.com when a newer version is actually available (to fetch release notes)
    let mut info = build_update_info_from_tag(&tag);
    if now >= read_reg_u64(REG_VALUE_UPDATE_BACKOFF_UNTIL) {
        let cached_etag = read_reg_string(REG_VALUE_LAST_UPDATE_ETAG);
        if let Ok(api_resp) = winhttp_get(GITHUB_LATEST_RELEASE_URL, cached_etag.as_deref(), true)
        {
            if api_resp.status == 200 {
                if let Some(etag) = api_resp.etag {
                    write_reg_string(REG_VALUE_LAST_UPDATE_ETAG, &etag);
                }
                if let Ok(parsed) = parse_release_json(&api_resp.body) {
                    if is_newer_version(&parsed.tag_name, CURRENT_VERSION) {
                        info = parsed;
                    }
                }
            } else if let Some(until) = compute_backoff_until(
                now,
                api_resp.status,
                api_resp.retry_after.as_deref(),
                api_resp.ratelimit_reset.as_deref(),
            ) {
                write_reg_u64(REG_VALUE_UPDATE_BACKOFF_UNTIL, until);
            }
        }
    }

    CheckOutcome::UpdateAvailable { info }
}

pub fn find_checksum_for_file(sums_text: &str, filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(filename) && hash.len() == 64 {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn verify_sha256(data: &[u8], expected_hex: &str) -> bool {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let actual: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    actual.eq_ignore_ascii_case(expected_hex.trim())
}

pub fn apply_update(info: &UpdateInfo) -> Result<bool, String> {
    let installed = is_installed_mode();
    let (asset_name, download_url) = if installed {
        let url = info
            .installer_url
            .as_deref()
            .ok_or_else(|| "A release não contém o instalador (.exe).".to_string())?;
        (INSTALLER_ASSET_NAME, url)
    } else {
        let url = info
            .portable_url
            .as_deref()
            .ok_or_else(|| "A release não contém o executável portátil (.exe).".to_string())?;
        (PORTABLE_ASSET_NAME, url)
    };

    let bin_resp = winhttp_get(download_url, None, false)?;
    if bin_resp.status != 200 || bin_resp.body.is_empty() {
        return Err(format!(
            "Falha ao baixar a atualização (HTTP {}).",
            bin_resp.status
        ));
    }

    if let Some(ref sums_url) = info.checksums_url {
        let sums_resp = winhttp_get(sums_url, None, false)?;
        if sums_resp.status == 200 {
            let sums_text = String::from_utf8_lossy(&sums_resp.body);
            if let Some(expected_hash) = find_checksum_for_file(&sums_text, asset_name) {
                if !verify_sha256(&bin_resp.body, &expected_hash) {
                    return Err(
                        "Falha na verificação de integridade (SHA-256) do arquivo baixado."
                            .to_string(),
                    );
                }
            }
        }
    }

    if installed {
        let temp_setup = std::env::temp_dir().join(format!("yasct-setup-{}.exe", info.version));
        std::fs::write(&temp_setup, &bin_resp.body)
            .map_err(|e| format!("Falha ao salvar instalador temporário: {e}"))?;

        Command::new(&temp_setup)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
            ])
            .spawn()
            .map_err(|e| format!("Falha ao iniciar o instalador: {e}"))?;

        Ok(true)
    } else {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Não foi possível localizar o executável atual: {e}"))?;
        let new_exe = append_ext(&current_exe, "new");
        let old_exe = append_ext(&current_exe, "old");

        std::fs::write(&new_exe, &bin_resp.body)
            .map_err(|e| format!("Falha ao gravar nova versão ao lado do executável: {e}"))?;

        if old_exe.exists() {
            let _ = std::fs::remove_file(&old_exe);
        }

        if let Err(e) = std::fs::rename(&current_exe, &old_exe) {
            let _ = std::fs::remove_file(&new_exe);
            return Err(format!("Não foi possível substituir o executável atual: {e}"));
        }

        if let Err(e) = std::fs::rename(&new_exe, &current_exe) {
            let _ = std::fs::rename(&old_exe, &current_exe);
            return Err(format!("Falha ao mover nova versão: {e}"));
        }

        Command::new(&current_exe)
            .spawn()
            .map_err(|e| format!("Falha ao reiniciar o aplicativo atualizado: {e}"))?;

        Ok(true)
    }
}

fn append_ext(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".");
    os.push(suffix);
    PathBuf::from(os)
}

unsafe fn query_winhttp_header(
    h_request: *mut std::ffi::c_void,
    info_level: u32,
    custom_name: Option<&str>,
) -> Option<String> {
    unsafe {
        let custom_w = custom_name.map(to_wide);
        let name_ptr = custom_w.as_ref().map_or(null(), |w| w.as_ptr());
        let mut buf = vec![0u16; 1024];
        let mut bytes = (buf.len() * std::mem::size_of::<u16>()) as u32;
        if WinHttpQueryHeaders(
            h_request,
            info_level,
            name_ptr,
            buf.as_mut_ptr() as *mut _,
            &mut bytes,
            null_mut(),
        ) != 0
        {
            let chars = (bytes as usize) / std::mem::size_of::<u16>();
            let s = String::from_utf16_lossy(&buf[..chars.min(buf.len())]);
            let trimmed = s.trim_matches('\0').trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            None
        }
    }
}

fn winhttp_get(
    url: &str,
    if_none_match: Option<&str>,
    github_api_headers: bool,
) -> Result<HttpResponse, String> {
    winhttp_request("GET", url, if_none_match, github_api_headers, true)
}

fn winhttp_request(
    method_str: &str,
    url: &str,
    if_none_match: Option<&str>,
    github_api_headers: bool,
    follow_redirects: bool,
) -> Result<HttpResponse, String> {
    unsafe {
        let url_w = to_wide(url);
        let mut host_buf = vec![0u16; 256];
        let mut path_buf = vec![0u16; 2048];
        let mut extra_buf = vec![0u16; 1024];

        let mut comps: URL_COMPONENTS = std::mem::zeroed();
        comps.dwStructSize = std::mem::size_of::<URL_COMPONENTS>() as u32;
        comps.lpszHostName = host_buf.as_mut_ptr();
        comps.dwHostNameLength = host_buf.len() as u32;
        comps.lpszUrlPath = path_buf.as_mut_ptr();
        comps.dwUrlPathLength = path_buf.len() as u32;
        comps.lpszExtraInfo = extra_buf.as_mut_ptr();
        comps.dwExtraInfoLength = extra_buf.len() as u32;

        if WinHttpCrackUrl(url_w.as_ptr(), 0, 0, &mut comps) == 0 {
            return Err("URL inválida para verificação de atualização.".into());
        }

        let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
        let mut full_path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
        if comps.dwExtraInfoLength > 0 {
            full_path.push_str(&String::from_utf16_lossy(
                &extra_buf[..comps.dwExtraInfoLength as usize],
            ));
        }

        let ua = to_wide(&format!("yasct/{CURRENT_VERSION}"));
        let h_session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if h_session.is_null() {
            return Err("Não foi possível iniciar sessão WinHTTP.".into());
        }

        WinHttpSetTimeouts(h_session, 10_000, 10_000, 15_000, 30_000);

        let host_w = to_wide(&host);
        let h_connect = WinHttpConnect(h_session, host_w.as_ptr(), comps.nPort, 0);
        if h_connect.is_null() {
            WinHttpCloseHandle(h_session);
            return Err("Falha ao conectar ao servidor de atualizações.".into());
        }

        let method = to_wide(method_str);
        let path_w = to_wide(&full_path);
        let flags = if comps.nScheme == INTERNET_SCHEME_HTTPS {
            WINHTTP_FLAG_SECURE
        } else {
            0
        };
        let h_request = WinHttpOpenRequest(
            h_connect,
            method.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        );
        if h_request.is_null() {
            WinHttpCloseHandle(h_connect);
            WinHttpCloseHandle(h_session);
            return Err("Falha ao criar requisição HTTP.".into());
        }

        if !follow_redirects {
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(
                h_request,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &policy as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
        }

        if github_api_headers {
            let hdr = to_wide(
                "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
            );
            WinHttpAddRequestHeaders(
                h_request,
                hdr.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }

        if let Some(etag) = if_none_match {
            let hdr = to_wide(&format!("If-None-Match: {etag}\r\n"));
            WinHttpAddRequestHeaders(
                h_request,
                hdr.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }

        if WinHttpSendRequest(h_request, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(h_request, null_mut()) == 0
        {
            WinHttpCloseHandle(h_request);
            WinHttpCloseHandle(h_connect);
            WinHttpCloseHandle(h_session);
            return Err("Sem conexão ou tempo esgotado ao contatar o GitHub.".into());
        }

        let mut status: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            h_request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as *mut _,
            &mut status_len,
            null_mut(),
        );

        let etag = query_winhttp_header(h_request, WINHTTP_QUERY_ETAG, None);
        let location = query_winhttp_header(h_request, WINHTTP_QUERY_LOCATION, None);
        let retry_after = query_winhttp_header(h_request, WINHTTP_QUERY_RETRY_AFTER, None);
        let ratelimit_reset =
            query_winhttp_header(h_request, WINHTTP_QUERY_CUSTOM, Some("X-RateLimit-Reset"));

        let mut body = Vec::new();
        if status == 200 && method_str != "HEAD" {
            const MAX_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail) == 0 || avail == 0 {
                    break;
                }
                if body.len().saturating_add(avail as usize) > MAX_DOWNLOAD_BYTES {
                    WinHttpCloseHandle(h_request);
                    WinHttpCloseHandle(h_connect);
                    WinHttpCloseHandle(h_session);
                    return Err("Arquivo de atualização excedeu o limite permitido.".into());
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    h_request,
                    chunk.as_mut_ptr() as *mut _,
                    avail,
                    &mut read,
                ) == 0
                    || read == 0
                {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
            }
        }

        WinHttpCloseHandle(h_request);
        WinHttpCloseHandle(h_connect);
        WinHttpCloseHandle(h_session);

        Ok(HttpResponse {
            status,
            body,
            etag,
            location,
            retry_after,
            ratelimit_reset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions() {
        assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("1.4.2-beta.1"), Some((1, 4, 2)));
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("v0.0.9", "0.1.0"));
    }

    #[test]
    fn parses_github_release_json_and_assets() {
        let sample = br###"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/tag/v0.2.0",
            "body": "## Novidades\n- OCR nativo",
            "assets": [
                {
                    "name": "yasct-portable-x64.exe",
                    "browser_download_url": "https://example.com/portable.exe"
                },
                {
                    "name": "yasct-setup-x64.exe",
                    "browser_download_url": "https://example.com/setup.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://example.com/SHA256SUMS.txt"
                }
            ]
        }"###;

        let info = parse_release_json(sample).expect("should parse release JSON");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.portable_url.as_deref(), Some("https://example.com/portable.exe"));
        assert_eq!(info.installer_url.as_deref(), Some("https://example.com/setup.exe"));
        assert_eq!(info.checksums_url.as_deref(), Some("https://example.com/SHA256SUMS.txt"));
    }

    #[test]
    fn verifies_sha256_and_checksums_file() {
        let data = b"hello yasct";
        let mut hasher = Sha256::new();
        hasher.update(data);
        let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert!(verify_sha256(data, &actual));
        let sums = format!("{actual}  yasct-portable-x64.exe\n");
        assert_eq!(
            find_checksum_for_file(&sums, PORTABLE_ASSET_NAME).as_deref(),
            Some(actual.as_str())
        );
    }

    #[test]
    fn extracts_tag_from_github_latest_redirect() {
        assert_eq!(
            extract_tag_from_redirect_location(
                "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/tag/v0.1.5"
            )
            .as_deref(),
            Some("v0.1.5")
        );
        assert_eq!(
            extract_tag_from_redirect_location(
                "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/tag/v0.2.0/?foo=1#bar"
            )
            .as_deref(),
            Some("v0.2.0")
        );
        assert_eq!(
            extract_tag_from_redirect_location(
                "https://github.com/vluzrmos/yasct-screen-capture-tool/releases"
            ),
            None
        );
    }

    #[test]
    fn builds_fallback_update_info_from_tag() {
        let info = build_update_info_from_tag("v0.2.0");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.tag_name, "v0.2.0");
        assert_eq!(
            info.html_url,
            "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/tag/v0.2.0"
        );
        assert_eq!(
            info.portable_url.as_deref(),
            Some(
                "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/download/v0.2.0/yasct-portable-x64.exe"
            )
        );
        assert_eq!(
            info.installer_url.as_deref(),
            Some(
                "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/download/v0.2.0/yasct-setup-x64.exe"
            )
        );
        assert_eq!(
            info.checksums_url.as_deref(),
            Some(
                "https://github.com/vluzrmos/yasct-screen-capture-tool/releases/download/v0.2.0/SHA256SUMS.txt"
            )
        );
    }

    #[test]
    fn evaluates_background_check_schedule_and_backoff() {
        let interval = UPDATE_CHECK_INTERVAL_SECS;
        assert!(should_run_background_check_at(10_000, 0, 0, interval));
        assert!(!should_run_background_check_at(10_000, 9_500, 0, interval));
        assert!(should_run_background_check_at(
            10_000 + interval,
            10_000,
            0,
            interval
        ));
        assert!(!should_run_background_check_at(
            10_000 + interval,
            10_000,
            10_000 + interval + 60,
            interval
        ));

        assert_eq!(compute_backoff_until(1000, 200, None, None), None);
        assert_eq!(
            compute_backoff_until(1000, 429, Some("120"), None),
            Some(1120)
        );
        assert_eq!(
            compute_backoff_until(1000, 403, None, Some("1500")),
            Some(1505)
        );
        assert_eq!(
            compute_backoff_until(1000, 403, None, None),
            Some(4600)
        );
    }
}
