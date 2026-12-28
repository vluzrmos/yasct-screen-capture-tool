use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::clipboard::{self, CF_DIB, Clipboard};
use crate::win_util::{file_timestamp, modern_save_file_dialog, show_save_error_dialog};
use image::{ImageFormat, RgbaImage};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::core::{HSTRING, Interface, factory};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};

const SHARE_FILE_PREFIX: &str = "YASCT_Share_";
/// Target apps may read the shared file long after the Share Sheet closes, so it is only removed later.
const SHARE_FILE_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Converts top-down 32-bit BGRA pixels into an `RgbaImage`.
pub fn bgra_to_rgba_image(bgra: &[u8], width: u32, height: u32) -> Result<RgbaImage, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Dimensões de imagem inválidas.".to_string())?;
    if bgra.len() < expected {
        return Err("Buffer de imagem incompleto.".into());
    }

    let mut rgba = vec![0u8; expected];
    for (src, dst) in bgra[..expected]
        .as_chunks::<4>()
        .0
        .iter()
        .zip(rgba.as_chunks_mut::<4>().0)
    {
        dst[0] = src[2]; // R
        dst[1] = src[1]; // G
        dst[2] = src[0]; // B
        dst[3] = 255; // A (opaque screenshot)
    }

    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "Falha ao construir imagem RGBA.".to_string())
}

pub fn encode_png(bgra: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let img = bgra_to_rgba_image(bgra, width, height)?;
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("Falha ao codificar PNG: {e}"))?;
    Ok(out.into_inner())
}

/// Copies the final 1:1 image to the Windows clipboard in both `CF_DIB` and `PNG` formats.
pub fn copy_image_to_clipboard(bgra: &[u8], width: u32, height: u32) -> Result<(), String> {
    let stride = (width as usize) * 4;
    let pixel_bytes = stride * (height as usize);
    if bgra.len() < pixel_bytes {
        return Err("Buffer de imagem inválido para cópia.".into());
    }

    let png_bytes = encode_png(bgra, width, height)?;

    // Build CF_DIB (BITMAPINFOHEADER + bottom-up BGRA rows)
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let dib_size = hdr_size + pixel_bytes;

    let mut hdr: BITMAPINFOHEADER = unsafe { std::mem::zeroed() };
    hdr.biSize = hdr_size as u32;
    hdr.biWidth = width as i32;
    hdr.biHeight = height as i32; // bottom-up DIB for maximum app compatibility
    hdr.biPlanes = 1;
    hdr.biBitCount = 32;
    hdr.biCompression = BI_RGB;
    hdr.biSizeImage = pixel_bytes as u32;
    // SAFETY: plain-old-data struct with no padding, viewed as its raw bytes
    let hdr_bytes = unsafe { std::slice::from_raw_parts((&raw const hdr).cast::<u8>(), hdr_size) };

    let clipboard = Clipboard::open()?;
    clipboard.clear()?;
    clipboard.set(CF_DIB, dib_size, |dst| {
        let (dst_hdr, dst_pixels) = dst.split_at_mut(hdr_size);
        dst_hdr.copy_from_slice(hdr_bytes);
        let src_rows = bgra[..pixel_bytes].chunks_exact(stride).rev();
        for (dst_row, src_row) in dst_pixels.chunks_exact_mut(stride).zip(src_rows) {
            dst_row.copy_from_slice(src_row);
        }
    })?;

    // Registered "PNG" format for modern apps (Discord, Slack, browsers, etc.). Optional: every
    // app can already paste the CF_DIB stored above.
    if let Some(cf_png) = clipboard::register_format("PNG") {
        let _ = clipboard.set(cf_png, png_bytes.len(), |dst| {
            dst.copy_from_slice(&png_bytes)
        });
    }

    Ok(())
}

pub enum SaveDialogResult {
    Saved(PathBuf),
    Cancelled,
    Failed {
        toast_message: String,
        opened_defender_settings: bool,
    },
}

/// Opens the modern Windows `IFileSaveDialog` (OneDrive/cloud-safe) and saves the image in PNG/JPEG/BMP/WebP.
pub fn save_image_with_dialog(
    owner: HWND,
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Result<SaveDialogResult, String> {
    let default_name = format!("YASCT_{}.png", file_timestamp());

    let Some(path) = modern_save_file_dialog(
        owner,
        "YASCT — Salvar captura como",
        &default_name,
        "png",
        &[
            ("PNG (*.png)", "*.png"),
            ("JPEG (*.jpg;*.jpeg)", "*.jpg;*.jpeg"),
            ("BMP (*.bmp)", "*.bmp"),
            ("WebP (*.webp)", "*.webp"),
            ("Todos os arquivos (*.*)", "*.*"),
        ],
    ) else {
        return Ok(SaveDialogResult::Cancelled);
    };

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    let img = bgra_to_rgba_image(bgra, width, height)?;
    let mut bytes = Vec::new();
    match ext.as_str() {
        "jpg" | "jpeg" => {
            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95);
            enc.encode_image(&rgb)
                .map_err(|e| format!("Falha ao codificar JPEG: {e}"))?;
        }
        "bmp" => {
            let mut cur = Cursor::new(&mut bytes);
            img.write_to(&mut cur, ImageFormat::Bmp)
                .map_err(|e| format!("Falha ao codificar BMP: {e}"))?;
        }
        "webp" => {
            let mut cur = Cursor::new(&mut bytes);
            img.write_to(&mut cur, ImageFormat::WebP)
                .map_err(|e| format!("Falha ao codificar WebP: {e}"))?;
        }
        _ => {
            let mut cur = Cursor::new(&mut bytes);
            img.write_to(&mut cur, ImageFormat::Png)
                .map_err(|e| format!("Falha ao codificar PNG: {e}"))?;
        }
    }

    match std::fs::write(&path, &bytes) {
        Ok(()) => Ok(SaveDialogResult::Saved(path)),
        Err(io_err) => {
            let outcome = show_save_error_dialog(owner, &path, &io_err);
            Ok(SaveDialogResult::Failed {
                toast_message: outcome.toast_message,
                opened_defender_settings: outcome.opened_defender_settings,
            })
        }
    }
}

/// Removes temporary images left by previous shares once they are old enough to be unused.
pub fn cleanup_shared_files() {
    cleanup_shared_files_in(&std::env::temp_dir(), SHARE_FILE_MAX_AGE);
}

fn cleanup_shared_files_in(dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let is_share_file = name.starts_with(SHARE_FILE_PREFIX) && name.ends_with(".png");
        let expired = || {
            entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > max_age))
        };
        if is_share_file && expired() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Opens the native Windows 10/11 Share Sheet (`DataTransferManager`) for the captured PNG.
pub fn share_image_native(
    owner_hwnd: HWND,
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    cleanup_shared_files();
    let png_bytes = encode_png(bgra, width, height)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!("{SHARE_FILE_PREFIX}{ts}.png"));
    std::fs::write(&temp_path, &png_bytes)
        .map_err(|e| format!("Falha ao gravar imagem temporária para compartilhamento: {e}"))?;

    let path_str = temp_path.to_string_lossy().to_string();
    let win_hwnd = WinHwnd(owner_hwnd);

    let interop: IDataTransferManagerInterop =
        factory::<DataTransferManager, IDataTransferManagerInterop>()
            .map_err(|e| format!("Compartilhamento nativo do Windows indisponível: {e}"))?;

    let dtm: DataTransferManager = unsafe {
        interop
            .GetForWindow(win_hwnd)
            .map_err(|e| format!("Falha ao obter DataTransferManager para a janela: {e}"))?
    };

    let handler = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
        move |_sender, args_opt| {
            if let Some(args) = args_opt
                && let Ok(req) = args.Request()
            {
                let deferral = req.GetDeferral().ok();
                if let Ok(data) = req.Data() {
                    if let Ok(props) = data.Properties() {
                        let _ = props.SetTitle(&HSTRING::from("Captura YASCT"));
                        let _ = props.SetDescription(&HSTRING::from("Imagem capturada com YASCT"));
                    }
                    if let Ok(op) = StorageFile::GetFileFromPathAsync(&HSTRING::from(&path_str))
                        && let Ok(file) = op.get()
                    {
                        if let Ok(stream_ref) = RandomAccessStreamReference::CreateFromFile(&file) {
                            let _ = data.SetBitmap(&stream_ref);
                        }
                        let items: Vec<Option<windows::Storage::IStorageItem>> =
                            vec![file.cast::<windows::Storage::IStorageItem>().ok()];
                        if let Ok(iter) = windows_collections_single_item(items) {
                            let _ = data.SetStorageItemsReadOnly(&iter);
                        }
                    }
                }
                if let Some(def) = deferral {
                    let _ = def.Complete();
                }
            }
            Ok(())
        },
    );

    let _token = dtm
        .DataRequested(&handler)
        .map_err(|e| format!("Falha ao registrar evento de compartilhamento: {e}"))?;

    unsafe {
        interop
            .ShowShareUIForWindow(win_hwnd)
            .map_err(|e| format!("Falha ao abrir diálogo de compartilhamento do Windows: {e}"))?;
    }

    Ok(())
}

/// Helper to wrap a single `IStorageItem` into an `IIterable<IStorageItem>` via WinRT `PropertyValue`?
/// Even cleaner: we use `DataPackage::SetBitmap` (which works for all image share targets) and
/// `IIterable` via `windows::core::implement` if needed.
#[windows::core::implement(windows::Foundation::Collections::IIterable<windows::Storage::IStorageItem>)]
struct SingleStorageItemIterable(Option<windows::Storage::IStorageItem>);

#[windows::core::implement(windows::Foundation::Collections::IIterator<windows::Storage::IStorageItem>)]
struct SingleStorageItemIterator {
    item: Option<windows::Storage::IStorageItem>,
    done: std::cell::Cell<bool>,
}

impl windows::Foundation::Collections::IIterable_Impl<windows::Storage::IStorageItem>
    for SingleStorageItemIterable_Impl
{
    fn First(
        &self,
    ) -> windows::core::Result<
        windows::Foundation::Collections::IIterator<windows::Storage::IStorageItem>,
    > {
        let iter = SingleStorageItemIterator {
            item: self.0.clone(),
            done: std::cell::Cell::new(self.0.is_none()),
        };
        Ok(iter.into())
    }
}

impl windows::Foundation::Collections::IIterator_Impl<windows::Storage::IStorageItem>
    for SingleStorageItemIterator_Impl
{
    fn Current(&self) -> windows::core::Result<windows::Storage::IStorageItem> {
        if self.done.get() {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_BOUNDS,
            ));
        }
        self.item
            .clone()
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_BOUNDS))
    }

    fn HasCurrent(&self) -> windows::core::Result<bool> {
        Ok(!self.done.get() && self.item.is_some())
    }

    fn MoveNext(&self) -> windows::core::Result<bool> {
        self.done.set(true);
        Ok(false)
    }

    fn GetMany(
        &self,
        items: &mut [Option<windows::Storage::IStorageItem>],
    ) -> windows::core::Result<u32> {
        if self.done.get() || items.is_empty() {
            return Ok(0);
        }
        if let Some(item) = &self.item {
            items[0] = Some(item.clone());
            self.done.set(true);
            return Ok(1);
        }
        Ok(0)
    }
}

fn windows_collections_single_item(
    mut items: Vec<Option<windows::Storage::IStorageItem>>,
) -> windows::core::Result<
    windows::Foundation::Collections::IIterable<windows::Storage::IStorageItem>,
> {
    let first = items.pop().flatten();
    Ok(SingleStorageItemIterable(first).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_expired_share_files() {
        let dir = std::env::temp_dir().join(format!("yasct-test-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let create = |name: &str, age_hours: u64| {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            let modified = SystemTime::now() - Duration::from_secs(age_hours * 3600);
            file.set_modified(modified).unwrap();
        };
        create("YASCT_Share_1.png", 48);
        create("YASCT_Share_2.png", 1);
        create("outro.png", 48);

        cleanup_shared_files_in(&dir, SHARE_FILE_MAX_AGE);

        assert!(!dir.join("YASCT_Share_1.png").exists());
        assert!(dir.join("YASCT_Share_2.png").exists());
        assert!(dir.join("outro.png").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
