use std::io::Cursor;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ImageFormat, RgbaImage};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::core::{HSTRING, Interface, factory};
use windows_sys::Win32::Foundation::{HWND, MAX_PATH};
use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};

use crate::win_util::to_wide;

const CF_DIB: u32 = 8;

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
        .chunks_exact(4)
        .zip(rgba.chunks_exact_mut(4))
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

    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return Err("Não foi possível abrir a área de transferência.".into());
        }
        EmptyClipboard();

        // 1. CF_DIB
        let h_dib = GlobalAlloc(GMEM_MOVEABLE, dib_size);
        if h_dib.is_null() {
            CloseClipboard();
            return Err("Falha ao alocar memória para CF_DIB.".into());
        }
        let dib_ptr = GlobalLock(h_dib) as *mut u8;
        if dib_ptr.is_null() {
            CloseClipboard();
            return Err("Falha ao bloquear memória para CF_DIB.".into());
        }

        let mut hdr: BITMAPINFOHEADER = std::mem::zeroed();
        hdr.biSize = hdr_size as u32;
        hdr.biWidth = width as i32;
        hdr.biHeight = height as i32; // bottom-up DIB for maximum app compatibility
        hdr.biPlanes = 1;
        hdr.biBitCount = 32;
        hdr.biCompression = BI_RGB;
        hdr.biSizeImage = pixel_bytes as u32;

        std::ptr::copy_nonoverlapping(&hdr as *const BITMAPINFOHEADER as *const u8, dib_ptr, hdr_size);

        let dst_pixels = dib_ptr.add(hdr_size);
        for y in 0..(height as usize) {
            let src_row = &bgra[(height as usize - 1 - y) * stride..][..stride];
            std::ptr::copy_nonoverlapping(src_row.as_ptr(), dst_pixels.add(y * stride), stride);
        }
        GlobalUnlock(h_dib);
        SetClipboardData(CF_DIB, h_dib);

        // 2. Registered "PNG" format for modern apps (Discord, Slack, browsers, etc.)
        let png_fmt_name = to_wide("PNG");
        let cf_png = RegisterClipboardFormatW(png_fmt_name.as_ptr());
        if cf_png != 0 {
            let h_png = GlobalAlloc(GMEM_MOVEABLE, png_bytes.len());
            if !h_png.is_null() {
                let png_ptr = GlobalLock(h_png) as *mut u8;
                if !png_ptr.is_null() {
                    std::ptr::copy_nonoverlapping(png_bytes.as_ptr(), png_ptr, png_bytes.len());
                    GlobalUnlock(h_png);
                    SetClipboardData(cf_png, h_png);
                }
            }
        }

        CloseClipboard();
    }

    Ok(())
}

/// Opens the native Windows Save As dialog and saves the image in PNG/JPEG/BMP/WebP.
pub fn save_image_with_dialog(
    owner: HWND,
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Result<Option<PathBuf>, String> {
    let filter: Vec<u16> = concat!(
        "PNG (*.png)\0*.png\0",
        "JPEG (*.jpg;*.jpeg)\0*.jpg;*.jpeg\0",
        "BMP (*.bmp)\0*.bmp\0",
        "WebP (*.webp)\0*.webp\0",
        "Todos os arquivos (*.*)\0*.*\0\0"
    )
    .encode_utf16()
    .collect();

    let title = to_wide("YASCT — Salvar captura como");
    let def_ext = to_wide("png");
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let default_name = format!("YASCT_{ts}.png");

    let mut file_buf = vec![0u16; MAX_PATH as usize * 4];
    let default_w = to_wide(&default_name);
    let copy_len = default_w.len().min(file_buf.len());
    file_buf[..copy_len].copy_from_slice(&default_w[..copy_len]);

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return Ok(None);
    }

    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let path = PathBuf::from(String::from_utf16_lossy(&file_buf[..len]));

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    let img = bgra_to_rgba_image(bgra, width, height)?;
    match ext.as_str() {
        "jpg" | "jpeg" => {
            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
            let mut file = std::fs::File::create(&path)
                .map_err(|e| format!("Falha ao criar arquivo JPEG: {e}"))?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 95);
            enc.encode_image(&rgb)
                .map_err(|e| format!("Falha ao salvar JPEG: {e}"))?;
        }
        "bmp" => {
            img.save_with_format(&path, ImageFormat::Bmp)
                .map_err(|e| format!("Falha ao salvar BMP: {e}"))?;
        }
        "webp" => {
            img.save_with_format(&path, ImageFormat::WebP)
                .map_err(|e| format!("Falha ao salvar WebP: {e}"))?;
        }
        _ => {
            img.save_with_format(&path, ImageFormat::Png)
                .map_err(|e| format!("Falha ao salvar PNG: {e}"))?;
        }
    }

    Ok(Some(path))
}

/// Opens the native Windows 10/11 Share Sheet (`DataTransferManager`) for the captured PNG.
pub fn share_image_native(
    owner_hwnd: HWND,
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    let png_bytes = encode_png(bgra, width, height)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!("YASCT_Share_{ts}.png"));
    std::fs::write(&temp_path, &png_bytes)
        .map_err(|e| format!("Falha ao gravar imagem temporária para compartilhamento: {e}"))?;

    let path_str = temp_path.to_string_lossy().to_string();
    let win_hwnd = WinHwnd(owner_hwnd);

    let interop: IDataTransferManagerInterop = factory::<DataTransferManager, IDataTransferManagerInterop>()
        .map_err(|e| format!("Compartilhamento nativo do Windows indisponível: {e}"))?;

    let dtm: DataTransferManager = unsafe {
        interop
            .GetForWindow(win_hwnd)
            .map_err(|e| format!("Falha ao obter DataTransferManager para a janela: {e}"))?
    };

    let handler = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
        move |_sender, args_opt| {
            if let Some(args) = args_opt {
                if let Ok(req) = args.Request() {
                    let deferral = req.GetDeferral().ok();
                    if let Ok(data) = req.Data() {
                        if let Ok(props) = data.Properties() {
                            let _ = props.SetTitle(&HSTRING::from("Captura YASCT"));
                            let _ = props.SetDescription(&HSTRING::from(
                                "Imagem capturada com YASCT",
                            ));
                        }
                        if let Ok(op) = StorageFile::GetFileFromPathAsync(&HSTRING::from(&path_str)) {
                            if let Ok(file) = op.get() {
                                if let Ok(stream_ref) = RandomAccessStreamReference::CreateFromFile(&file) {
                                    let _ = data.SetBitmap(&stream_ref);
                                }
                                let items: Vec<Option<windows::Storage::IStorageItem>> =
                                    vec![file.cast::<windows::Storage::IStorageItem>().ok()];
                                if let Ok(iter) =
                                    windows_collections_single_item(items)
                                {
                                    let _ = data.SetStorageItemsReadOnly(&iter);
                                }
                            }
                        }
                    }
                    if let Some(def) = deferral {
                        let _ = def.Complete();
                    }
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
