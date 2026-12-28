use std::os::windows::process::CommandExt;
use std::process::Command;

use image::GrayImage;
use windows_sys::Win32::Foundation::HWND;

use crate::dialog::{DialogKind, DialogResult, show_modern_dialog};
use crate::tray::show_balloon;
use crate::win_util::open_url;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiConfig {
    pub ssid: String,
    pub password: String,
    pub auth_type: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QrContent {
    Link { raw: String, url: String },
    Wifi(WifiConfig),
    Text(String),
}

pub fn bgra_to_gray(bgra: &[u8], width: u32, height: u32) -> GrayImage {
    let mut gray = GrayImage::new(width, height);
    for y in 0..height {
        let row = (y * width) as usize;
        for x in 0..width {
            let idx = (row + x as usize) * 4;
            if idx + 2 < bgra.len() {
                let b = bgra[idx] as u32;
                let g = bgra[idx + 1] as u32;
                let r = bgra[idx + 2] as u32;
                let luma = ((77 * r + 150 * g + 29 * b) >> 8) as u8;
                gray.put_pixel(x, y, image::Luma([luma]));
            }
        }
    }
    gray
}

pub fn process_bgra_image(tray_hwnd: HWND, bgra: &[u8], width: u32, height: u32) -> bool {
    let gray = bgra_to_gray(bgra, width, height);
    process_gray_image(tray_hwnd, &gray)
}

pub fn process_gray_image(tray_hwnd: HWND, gray: &GrayImage) -> bool {
    match decode_qr_from_gray(gray) {
        Some(raw) => {
            let content = parse_qr_content(&raw);
            handle_qr_content(tray_hwnd, content);
            true
        }
        None => {
            show_modern_dialog(
                DialogKind::Warning,
                "YASCT — QR Code",
                "Nenhum QR Code encontrado",
                "Não foi possível detectar nenhum QR Code na área selecionada.\nTente recortar mais próximo do código ou verifique o contraste.",
                None,
                None,
            );
            false
        }
    }
}

pub fn decode_qr_from_gray(gray: &GrayImage) -> Option<String> {
    if let Some(text) = try_decode(gray) {
        return Some(text);
    }

    let inverted = invert_gray(gray);
    if let Some(text) = try_decode(&inverted) {
        return Some(text);
    }

    if gray.width() < 600 && gray.height() < 600 {
        let up = upscale_2x(gray);
        if let Some(text) = try_decode(&up) {
            return Some(text);
        }
        let up_inv = invert_gray(&up);
        if let Some(text) = try_decode(&up_inv) {
            return Some(text);
        }
    }

    None
}

fn try_decode(gray: &GrayImage) -> Option<String> {
    let mut prepared = rqrr::PreparedImage::prepare(gray.clone());
    let grids = prepared.detect_grids();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode()
            && !content.is_empty()
        {
            return Some(content);
        }
    }
    None
}

fn invert_gray(gray: &GrayImage) -> GrayImage {
    let mut out = gray.clone();
    for p in out.pixels_mut() {
        p.0[0] = 255 - p.0[0];
    }
    out
}

fn upscale_2x(gray: &GrayImage) -> GrayImage {
    let (w, h) = gray.dimensions();
    let mut out = GrayImage::new(w * 2, h * 2);
    for y in 0..h {
        for x in 0..w {
            let p = *gray.get_pixel(x, y);
            out.put_pixel(x * 2, y * 2, p);
            out.put_pixel(x * 2 + 1, y * 2, p);
            out.put_pixel(x * 2, y * 2 + 1, p);
            out.put_pixel(x * 2 + 1, y * 2 + 1, p);
        }
    }
    out
}

pub fn parse_qr_content(raw: &str) -> QrContent {
    let trimmed = raw.trim();

    if let Some(wifi) = parse_wifi_qr(trimmed) {
        return QrContent::Wifi(wifi);
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return QrContent::Link {
            raw: trimmed.to_string(),
            url: trimmed.to_string(),
        };
    }
    if lower.starts_with("www.") && !trimmed.contains(char::is_whitespace) {
        return QrContent::Link {
            raw: trimmed.to_string(),
            url: format!("https://{trimmed}"),
        };
    }

    QrContent::Text(trimmed.to_string())
}

pub fn parse_wifi_qr(input: &str) -> Option<WifiConfig> {
    let body = input
        .strip_prefix("WIFI:")
        .or_else(|| input.strip_prefix("wifi:"))?;

    let mut ssid = String::new();
    let mut password = String::new();
    let mut auth_type = String::new();
    let mut hidden = false;

    let mut chars = body.chars().peekable();
    while chars.peek().is_some() {
        let mut key = String::new();
        while let Some(&c) = chars.peek() {
            chars.next();
            if c == ':' {
                break;
            }
            if c == ';' {
                key.clear();
                break;
            }
            key.push(c);
        }

        if key.is_empty() {
            continue;
        }

        let mut val = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(escaped) = chars.next() {
                    val.push(escaped);
                }
            } else if c == ';' {
                break;
            } else {
                val.push(c);
            }
        }

        match key.to_ascii_uppercase().as_str() {
            "S" => ssid = val,
            "P" => password = val,
            "T" => auth_type = val,
            "H" => hidden = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if ssid.is_empty() {
        return None;
    }

    if auth_type.is_empty() {
        auth_type = if password.is_empty() {
            "nopass".to_string()
        } else {
            "WPA".to_string()
        };
    }

    Some(WifiConfig {
        ssid,
        password,
        auth_type,
        hidden,
    })
}

fn handle_qr_content(tray_hwnd: HWND, content: QrContent) {
    match content {
        QrContent::Link { raw, url } => {
            let res = show_modern_dialog(
                DialogKind::Link,
                "YASCT — QR Code (Link)",
                "Link encontrado",
                &raw,
                Some(&raw),
                Some("Abrir no navegador"),
            );

            if res == DialogResult::PrimaryAction {
                open_url(&url);
            }
        }
        QrContent::Wifi(wifi) => {
            let pass_display = if wifi.password.is_empty() {
                "(sem senha)".to_string()
            } else {
                wifi.password.clone()
            };
            let hidden_line = if wifi.hidden {
                "\nRede oculta: Sim"
            } else {
                ""
            };
            let details = format!(
                "Rede (SSID): {}\nSegurança: {}\nSenha: {}{}",
                wifi.ssid, wifi.auth_type, pass_display, hidden_line
            );
            let default_copy = if wifi.password.is_empty() {
                wifi.ssid.clone()
            } else {
                wifi.password.clone()
            };

            let res = show_modern_dialog(
                DialogKind::Wifi,
                "YASCT — QR Code (Wi-Fi)",
                &format!("Rede Wi-Fi: {}", wifi.ssid),
                &details,
                Some(&default_copy),
                Some("Adicionar rede Wi-Fi"),
            );

            if res == DialogResult::PrimaryAction {
                match add_wifi_profile(&wifi) {
                    Ok(msg) => {
                        if !tray_hwnd.is_null() {
                            show_balloon(tray_hwnd, "Rede Wi-Fi adicionada", &msg);
                        }
                    }
                    Err(err) => {
                        show_modern_dialog(
                            DialogKind::Warning,
                            "YASCT — Wi-Fi",
                            "Não foi possível adicionar a rede Wi-Fi",
                            &err,
                            None,
                            None,
                        );
                    }
                }
            }
        }
        QrContent::Text(text) => {
            show_modern_dialog(
                DialogKind::Text,
                "YASCT — QR Code",
                "Conteúdo lido do QR Code",
                &text,
                Some(&text),
                None,
            );
        }
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn build_wlan_profile_xml(wifi: &WifiConfig) -> String {
    let ssid_xml = xml_escape(&wifi.ssid);
    let ssid_hex = hex_encode(wifi.ssid.as_bytes());
    let non_broadcast = if wifi.hidden {
        "\n    <nonBroadcast>true</nonBroadcast>"
    } else {
        ""
    };

    let auth_upper = wifi.auth_type.to_ascii_uppercase();
    let (auth, encryption, key_xml) = if auth_upper == "NOPASS" || wifi.password.is_empty() {
        ("open", "none", String::new())
    } else if auth_upper == "WEP" {
        (
            "open",
            "WEP",
            format!(
                "\n      <sharedKey>\n        <keyType>networkKey</keyType>\n        <protected>false</protected>\n        <keyMaterial>{}</keyMaterial>\n      </sharedKey>",
                xml_escape(&wifi.password)
            ),
        )
    } else if auth_upper.contains("WPA3") || auth_upper.contains("SAE") {
        (
            "WPA3SAE",
            "AES",
            format!(
                "\n      <sharedKey>\n        <keyType>passPhrase</keyType>\n        <protected>false</protected>\n        <keyMaterial>{}</keyMaterial>\n      </sharedKey>",
                xml_escape(&wifi.password)
            ),
        )
    } else {
        (
            "WPA2PSK",
            "AES",
            format!(
                "\n      <sharedKey>\n        <keyType>passPhrase</keyType>\n        <protected>false</protected>\n        <keyMaterial>{}</keyMaterial>\n      </sharedKey>",
                xml_escape(&wifi.password)
            ),
        )
    };

    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{ssid_xml}</name>
  <SSIDConfig>
    <SSID>
      <hex>{ssid_hex}</hex>
      <name>{ssid_xml}</name>
    </SSID>{non_broadcast}
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>{auth}</authentication>
        <encryption>{encryption}</encryption>
        <useOneX>false</useOneX>
      </authEncryption>{key_xml}
    </security>
  </MSM>
</WLANProfile>
"#
    )
}

fn add_wifi_profile(wifi: &WifiConfig) -> Result<String, String> {
    let xml = build_wlan_profile_xml(wifi);
    let temp_path = std::env::temp_dir().join(format!("yasct-wifi-{}.xml", std::process::id()));

    std::fs::write(&temp_path, xml.as_bytes())
        .map_err(|e| format!("Falha ao criar arquivo temporário de perfil Wi-Fi: {e}"))?;

    let add_arg = format!("filename={}", temp_path.display());
    let output = Command::new("netsh")
        .args(["wlan", "add", "profile", &add_arg, "user=current"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let _ = std::fs::remove_file(&temp_path);

    let output = output.map_err(|e| format!("Falha ao executar netsh: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "O Windows retornou um erro ao adicionar o perfil Wi-Fi:\n{}{}",
            stdout.trim(),
            if stderr.trim().is_empty() {
                String::new()
            } else {
                format!("\n{}", stderr.trim())
            }
        ));
    }

    let name_arg = format!("name={}", wifi.ssid);
    let _ = Command::new("netsh")
        .args(["wlan", "connect", &name_arg])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    Ok(format!(
        "A rede \"{}\" foi adicionada ao Windows.",
        wifi.ssid
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrcode::{Color, QrCode};

    fn render_qr_gray(payload: &str, module_px: u32, quiet_zone: u32, inverted: bool) -> GrayImage {
        let code = QrCode::new(payload.as_bytes()).expect("payload should fit in QR code");
        let qr_w = code.width() as u32;
        let total = (qr_w + quiet_zone * 2) * module_px;

        let (dark_val, light_val) = if inverted {
            (245u8, 15u8)
        } else {
            (10u8, 250u8)
        };
        let mut img = GrayImage::from_pixel(total, total, image::Luma([light_val]));

        for y in 0..qr_w {
            for x in 0..qr_w {
                if code[(x as usize, y as usize)] == Color::Dark {
                    let px_x = (x + quiet_zone) * module_px;
                    let px_y = (y + quiet_zone) * module_px;
                    for dy in 0..module_px {
                        for dx in 0..module_px {
                            img.put_pixel(px_x + dx, px_y + dy, image::Luma([dark_val]));
                        }
                    }
                }
            }
        }
        img
    }

    fn decode_and_parse(payload: &str) -> QrContent {
        let img = render_qr_gray(payload, 6, 4, false);
        let decoded = decode_qr_from_gray(&img)
            .unwrap_or_else(|| panic!("failed to decode QR for payload: {payload}"));
        assert_eq!(decoded, payload);
        parse_qr_content(&decoded)
    }

    #[test]
    fn decodes_links_wifi_and_text() {
        assert_eq!(
            decode_and_parse("https://example.com/yasct"),
            QrContent::Link {
                raw: "https://example.com/yasct".into(),
                url: "https://example.com/yasct".into(),
            }
        );
        assert_eq!(
            decode_and_parse(r"WIFI:T:WPA;S:Minha\;Rede;P:s3nha\:123\\!;H:true;;"),
            QrContent::Wifi(WifiConfig {
                ssid: "Minha;Rede".into(),
                password: "s3nha:123\\!".into(),
                auth_type: "WPA".into(),
                hidden: true,
            })
        );
        assert_eq!(
            decode_and_parse("Atenção: YASCT em Rust!"),
            QrContent::Text("Atenção: YASCT em Rust!".into())
        );
    }

    #[test]
    fn decodes_inverted_and_small_qr() {
        let inv = render_qr_gray("https://rust-lang.org", 6, 4, true);
        assert_eq!(
            decode_qr_from_gray(&inv).as_deref(),
            Some("https://rust-lang.org")
        );

        let tiny = render_qr_gray("tel:+5511999998888", 2, 2, false);
        assert_eq!(
            decode_qr_from_gray(&tiny).as_deref(),
            Some("tel:+5511999998888")
        );
    }
}
