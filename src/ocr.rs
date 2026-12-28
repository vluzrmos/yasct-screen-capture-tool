use std::sync::OnceLock;

use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;

use crate::dialog::{DialogKind, DialogResult, show_modern_dialog};

#[derive(Debug, Clone)]
pub struct OcrLanguageInfo {
    pub tag: String,
    pub short_label: String,
}

static AVAILABLE_OCR_LANGS: OnceLock<Vec<OcrLanguageInfo>> = OnceLock::new();

/// Queries `Windows.Media.Ocr` once and returns available OCR languages,
/// prioritizing `pt-BR` and `en-US` when installed.
pub fn available_languages() -> &'static [OcrLanguageInfo] {
    AVAILABLE_OCR_LANGS.get_or_init(query_available_languages)
}

/// Returns `true` only when `Windows.Media.Ocr` is available on this Windows
/// installation and has at least one recognizer language ready.
pub fn is_available() -> bool {
    !available_languages().is_empty()
}

fn query_available_languages() -> Vec<OcrLanguageInfo> {
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    let Ok(size) = list.Size() else {
        return Vec::new();
    };

    let mut all_tags = Vec::new();
    for i in 0..size {
        if let Ok(lang) = list.GetAt(i)
            && let Ok(tag) = lang.LanguageTag()
        {
            let tag_str = tag.to_string();
            if !tag_str.is_empty() {
                all_tags.push(tag_str);
            }
        }
    }

    // Prioritize pt-BR and en-US first (the two requested languages)
    let mut ordered = Vec::new();
    for preferred in ["pt-BR", "en-US"] {
        if let Some(found) = all_tags.iter().find(|t| t.eq_ignore_ascii_case(preferred)) {
            ordered.push(OcrLanguageInfo {
                tag: found.clone(),
                short_label: preferred.to_ascii_uppercase(),
            });
        }
    }

    // Fallback: if neither pt-BR nor en-US is installed, still allow any installed language
    if ordered.is_empty() {
        for tag in all_tags.into_iter().take(2) {
            let short = tag.to_ascii_uppercase();
            ordered.push(OcrLanguageInfo {
                tag,
                short_label: short,
            });
        }
    }

    ordered
}

/// Runs offline OCR on a 32-bit BGRA image buffer using `Windows.Media.Ocr`.
pub fn recognize_bgra(
    bgra: &[u8],
    width: u32,
    height: u32,
    lang_tag: Option<&str>,
) -> Result<String, String> {
    if width == 0 || height == 0 {
        return Err("Imagem vazia para reconhecimento de texto.".into());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Dimensões de imagem inválidas.".to_string())?;
    if bgra.len() < expected {
        return Err("Buffer de imagem incompleto para OCR.".into());
    }

    let engine = if let Some(tag) = lang_tag {
        let lang = Language::CreateLanguage(&HSTRING::from(tag))
            .map_err(|e| format!("Idioma OCR '{tag}' inválido: {e}"))?;
        OcrEngine::TryCreateFromLanguage(&lang)
            .map_err(|e| format!("Motor OCR não disponível para '{tag}': {e}"))?
    } else {
        OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|e| format!("Motor OCR nativo do Windows indisponível: {e}"))?
    };

    let writer = DataWriter::new().map_err(|e| format!("Falha ao alocar buffer WinRT: {e}"))?;
    writer
        .WriteBytes(&bgra[..expected])
        .map_err(|e| format!("Falha ao copiar pixels para OCR: {e}"))?;
    let ibuffer = writer
        .DetachBuffer()
        .map_err(|e| format!("Falha ao preparar buffer WinRT: {e}"))?;

    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &ibuffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
    )
    .map_err(|e| format!("Falha ao criar SoftwareBitmap: {e}"))?;

    let op = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("Falha ao iniciar OCR: {e}"))?;
    let result = op
        .get()
        .map_err(|e| format!("Falha durante o reconhecimento OCR: {e}"))?;

    let lines = result
        .Lines()
        .map_err(|e| format!("Falha ao ler linhas do OCR: {e}"))?;
    let count = lines.Size().unwrap_or(0);
    let mut words = Vec::new();
    for i in 0..count {
        if let Ok(line) = lines.GetAt(i)
            && let Ok(line_words) = line.Words()
        {
            let wc = line_words.Size().unwrap_or(0);
            for j in 0..wc {
                if let Ok(word) = line_words.GetAt(j)
                    && let (Ok(txt), Ok(rect)) = (word.Text(), word.BoundingRect())
                {
                    let s = txt.to_string();
                    if !s.trim().is_empty() {
                        words.push(OcrWordBox {
                            text: s,
                            x: rect.X,
                            y: rect.Y,
                            width: rect.Width,
                            height: rect.Height,
                        });
                    }
                }
            }
        }
    }

    Ok(reconstruct_structured_text(&words))
}

#[derive(Debug, Clone)]
pub struct OcrWordBox {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Reconstructs multi-line / tabular text from OCR word bounding rectangles,
/// preserving relative horizontal columns, indentation, and paragraph gaps at near-zero cost.
pub fn reconstruct_structured_text(words: &[OcrWordBox]) -> String {
    if words.is_empty() {
        return String::new();
    }

    let mut heights: Vec<f32> = words.iter().map(|w| w.height.max(1.0)).collect();
    heights.sort_by(|a, b| a.total_cmp(b));
    let med_h = heights[heights.len() / 2].max(6.0);

    let mut char_widths: Vec<f32> = words
        .iter()
        .filter_map(|w| {
            let n = w.text.chars().count();
            if n > 0 && w.width > 0.0 {
                Some(w.width / n as f32)
            } else {
                None
            }
        })
        .collect();
    char_widths.sort_by(|a, b| a.total_cmp(b));
    let char_w = if char_widths.is_empty() {
        (med_h * 0.52).max(4.0)
    } else {
        char_widths[char_widths.len() / 2].max(3.0)
    };

    // Sort by vertical center and cluster into visual rows
    let mut sorted: Vec<&OcrWordBox> = words.iter().collect();
    sorted.sort_by(|a, b| {
        let ca = a.y + a.height * 0.5;
        let cb = b.y + b.height * 0.5;
        ca.total_cmp(&cb)
    });

    let row_tol = med_h * 0.55;
    let mut rows: Vec<(f32, Vec<&OcrWordBox>)> = Vec::new();
    for w in sorted {
        let cy = w.y + w.height * 0.5;
        if let Some((row_cy, row_words)) = rows.last_mut()
            && (cy - *row_cy).abs() <= row_tol
        {
            let n = row_words.len() as f32;
            *row_cy = (*row_cy * n + cy) / (n + 1.0);
            row_words.push(w);
            continue;
        }
        rows.push((cy, vec![w]));
    }

    let min_x = words.iter().map(|w| w.x).fold(f32::INFINITY, f32::min);

    let mut out_lines: Vec<String> = Vec::with_capacity(rows.len());
    let mut prev_cy: Option<f32> = None;

    for (row_cy, mut row_words) in rows {
        row_words.sort_by(|a, b| a.x.total_cmp(&b.x));

        // Preserve empty line when there is a large vertical paragraph gap
        if let Some(pcy) = prev_cy
            && row_cy - pcy > med_h * 1.9
        {
            out_lines.push(String::new());
        }
        prev_cy = Some(row_cy);

        let mut line = String::new();
        let first = row_words[0];
        let lead_px = (first.x - min_x).max(0.0);
        if lead_px > char_w * 1.5 {
            let lead_spaces = ((lead_px / char_w).round() as usize).min(60);
            for _ in 0..lead_spaces {
                line.push(' ');
            }
        }
        line.push_str(&first.text);
        let mut cursor_x = first.x + first.width;

        for w in &row_words[1..] {
            let gap = (w.x - cursor_x).max(0.0);
            let spaces = if gap <= char_w * 1.65 {
                1
            } else {
                ((gap / char_w).round() as usize).clamp(2, 40)
            };
            for _ in 0..spaces {
                line.push(' ');
            }
            line.push_str(&w.text);
            cursor_x = (w.x + w.width).max(cursor_x);
        }

        out_lines.push(line);
    }

    out_lines.join("\n")
}

/// Runs OCR on the selected region and shows the modern dialog.
/// If multiple languages (e.g. `PT-BR` and `EN-US`) are available, the primary button
/// lets the user switch language and re-run OCR instantaneously on the same capture.
pub fn process_ocr_bgra(bgra: &[u8], width: u32, height: u32) {
    let langs = available_languages();
    if langs.is_empty() {
        return;
    }

    let mut lang_idx = 0usize;

    loop {
        let current = &langs[lang_idx];
        let next_idx = (lang_idx + 1) % langs.len();
        let switch_label = if langs.len() > 1 {
            Some(format!("Trocar para {}", langs[next_idx].short_label))
        } else {
            None
        };

        match recognize_bgra(bgra, width, height, Some(&current.tag)) {
            Ok(text) => {
                let heading = format!("Texto detectado ({})", current.short_label);
                let body = if text.trim().is_empty() {
                    "(Nenhum texto legível foi encontrado na área selecionada)".to_string()
                } else {
                    text.clone()
                };
                let copy_payload = if text.trim().is_empty() {
                    None
                } else {
                    Some(text.as_str())
                };

                let res = show_modern_dialog(
                    DialogKind::Ocr,
                    &format!("YASCT — OCR ({})", current.short_label),
                    &heading,
                    &body,
                    copy_payload,
                    switch_label.as_deref(),
                );

                if res == DialogResult::PrimaryAction && langs.len() > 1 {
                    lang_idx = next_idx;
                    continue;
                }
                break;
            }
            Err(err) => {
                show_modern_dialog(
                    DialogKind::Warning,
                    "YASCT — OCR",
                    "Erro ao detectar texto",
                    &err,
                    None,
                    None,
                );
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_availability_query_succeeds_without_panicking() {
        let langs = available_languages();
        // On Windows 10/11 with pt-BR/en-US packs, at least one language should be found
        if is_available() {
            assert!(!langs.is_empty());
        }
    }

    #[test]
    fn ocr_blank_image_returns_empty_string() {
        if !is_available() {
            return;
        }
        let w = 200u32;
        let h = 80u32;
        let white_bgra = vec![255u8; (w * h * 4) as usize];
        let tag = available_languages()[0].tag.as_str();
        let text = recognize_bgra(&white_bgra, w, h, Some(tag))
            .expect("OCR should succeed on blank image");
        assert!(text.trim().is_empty());
    }

    #[test]
    fn ocr_recognizes_rendered_text_end_to_end() {
        if !is_available() {
            return;
        }
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED,
            );
        }
        use crate::capture::{CapturedScreen, IntRect};
        use crate::editor::model::{Annotation, ColorRgb, EditorDocument, PointF, RectF};
        use crate::editor::renderer::render_final_bgra;

        let w = 640i32;
        let h = 140i32;
        let screen = CapturedScreen {
            virtual_x: 0,
            virtual_y: 0,
            width: w,
            height: h,
            active_monitor_local: IntRect {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            bgra: vec![255u8; (w * h * 4) as usize],
        };
        let mut doc = EditorDocument::new(
            w as f32,
            h as f32,
            RectF {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: h as f32,
            },
        );
        doc.push_annotation(Annotation::Text {
            pos: PointF { x: 24.0, y: 40.0 },
            base_width: 590.0,
            base_height: 80.0,
            box_width: 590.0,
            box_height: 80.0,
            content: "YASCT Captura Offline".into(),
            font_family: "Segoe UI".into(),
            font_size: 40.0,
            bold: true,
            italic: false,
            color: ColorRgb::new(15, 23, 42),
        });

        // Zooming the viewport must NOT affect 1:1 exported output or OCR
        doc.viewport
            .zoom_at(PointF { x: 200.0, y: 70.0 }, doc.selection, 3.0);

        let (bgra, out_w, out_h) =
            render_final_bgra(&screen, &doc).expect("render_final_bgra should succeed");
        assert_eq!((out_w, out_h), (w as u32, h as u32));

        let tag = available_languages()[0].tag.as_str();
        let recognized =
            recognize_bgra(&bgra, out_w, out_h, Some(tag)).expect("OCR recognition should succeed");
        let lower = recognized.to_lowercase();
        assert!(
            lower.contains("captura") && lower.contains("offline"),
            "Expected OCR to recognize rendered text, got: {recognized:?}"
        );
    }

    #[test]
    fn reconstructs_tabular_columns_and_indentation() {
        // Simulated 2-row, 3-column table with char width = 10px, row height = 16px
        let words = vec![
            OcrWordBox {
                text: "Item".into(),
                x: 20.0,
                y: 10.0,
                width: 40.0,
                height: 16.0,
            },
            OcrWordBox {
                text: "Qtd".into(),
                x: 160.0,
                y: 11.0,
                width: 30.0,
                height: 16.0,
            },
            OcrWordBox {
                text: "Valor".into(),
                x: 260.0,
                y: 10.0,
                width: 50.0,
                height: 16.0,
            },
            OcrWordBox {
                text: "Cafe".into(),
                x: 20.0,
                y: 34.0,
                width: 40.0,
                height: 16.0,
            },
            OcrWordBox {
                text: "2".into(),
                x: 160.0,
                y: 35.0,
                width: 10.0,
                height: 16.0,
            },
            OcrWordBox {
                text: "R$18,00".into(),
                x: 260.0,
                y: 34.0,
                width: 70.0,
                height: 16.0,
            },
        ];
        let text = reconstruct_structured_text(&words);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        // Columns should be separated by multiple spaces (preserving tabular structure)
        assert!(lines[0].contains("Item          Qtd"));
        assert!(lines[1].contains("Cafe          2"));
        assert!(lines[1].ends_with("R$18,00"));
    }
}
