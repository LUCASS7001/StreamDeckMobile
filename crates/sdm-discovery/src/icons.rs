//! App icons for keys: the real icon of an .exe or shortcut, rendered at 256 px, trimmed and
//! centred so every logo gets the same size and depth treatment on the phone.

use std::path::{Path, PathBuf};

use image::{imageops, ImageBuffer, Rgba, RgbaImage};

/// Edge of the stored icon.
pub const ICON_SIZE: u32 = 256;
/// The logo fills this much of the canvas; the rest is room for the phone's glow and shadow.
const CONTENT: u32 = 216;

/// URL path the PC serves icons under (the phone's own app icons live at `/icons/`).
pub const ICON_ROUTE: &str = "user-icons";

/// Turns any label into a safe file stem: `Visual Studio Code` → `visual-studio-code`.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "icon".into()
    } else {
        out.chars().take(60).collect()
    }
}

/// True for names the icon route may serve: `[a-z0-9-]+.png` or `.jpg` (game covers).
pub fn is_icon_name(name: &str) -> bool {
    icon_mime(name).is_some()
}

/// Content type of a servable icon name, `None` when the name is not allowed.
pub fn icon_mime(name: &str) -> Option<&'static str> {
    let (stem, mime) = if let Some(s) = name.strip_suffix(".png") {
        (s, "image/png")
    } else {
        (name.strip_suffix(".jpg")?, "image/jpeg")
    };
    let ok = !stem.is_empty()
        && stem.len() <= 80
        && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ok.then_some(mime)
}

/// Extracts the icon of `source` (exe, lnk, folder, anything the shell knows) into
/// `dir/<stem>.png` and returns the `src` to put in the config.
pub fn save_icon(source: &Path, dir: &Path, stem: &str) -> Result<String, String> {
    let img = extract(source)?;
    store(&normalise(&img).ok_or("the icon is empty")?, dir, stem)
}

/// Re-encodes a user-chosen picture (png/jpg/...) the same way as extracted icons.
pub fn save_picture(bytes: &[u8], dir: &Path, stem: &str) -> Result<String, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("not a picture this app can read: {e}"))?.to_rgba8();
    store(&normalise(&img).ok_or("the picture is empty")?, dir, stem)
}

fn content_hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)) as u32
}

/// Copies a cover picture (Steam's 600x900 art) into the icon folder as
/// `<slug>-<hash>.jpg`, for full-bleed game tiles.
pub fn save_cover(source: &Path, dir: &Path, stem: &str) -> Result<String, String> {
    let bytes = std::fs::read(source).map_err(|e| e.to_string())?;
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err("not a JPEG".into());
    }
    let name = format!("{}-{:08x}.jpg", slug(stem), content_hash(&bytes));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if !dir.join(&name).is_file() {
        std::fs::write(dir.join(&name), &bytes).map_err(|e| e.to_string())?;
    }
    Ok(format!("{ICON_ROUTE}/{name}"))
}

/// Saves as `<slug>-<content hash>.png`, so a changed icon gets a new name and phones can
/// cache icons forever.
fn store(img: &RgbaImage, dir: &Path, stem: &str) -> Result<String, String> {
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let png = png.into_inner();
    let name = format!("{}-{:08x}.png", slug(stem), content_hash(&png));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(&name), png).map_err(|e| e.to_string())?;
    Ok(format!("{ICON_ROUTE}/{name}"))
}

/// Trims transparent edges, scales the logo to fill the content box (upscaling small
/// legacy icons with a smooth filter) and centres it on a square canvas.
pub fn normalise(img: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 10 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    if x1 < x0 || y1 < y0 {
        return None;
    }
    let cropped = imageops::crop_imm(img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    let (cw, ch) = cropped.dimensions();
    let scale = f64::from(CONTENT) / f64::from(cw.max(ch));
    let nw = ((f64::from(cw) * scale).round() as u32).max(1);
    let nh = ((f64::from(ch) * scale).round() as u32).max(1);
    let filter = if scale > 1.0 { imageops::FilterType::CatmullRom } else { imageops::FilterType::Lanczos3 };
    let scaled = imageops::resize(&cropped, nw, nh, filter);
    let mut canvas: RgbaImage = ImageBuffer::from_pixel(ICON_SIZE, ICON_SIZE, Rgba([0, 0, 0, 0]));
    imageops::overlay(&mut canvas, &scaled, i64::from((ICON_SIZE - nw) / 2), i64::from((ICON_SIZE - nh) / 2));
    Some(canvas)
}

/// Where icons are kept: next to the config.
pub fn icons_dir(config_root: &Path) -> PathBuf {
    config_root.join("icons")
}

#[cfg(not(windows))]
fn extract(_: &Path) -> Result<RgbaImage, String> {
    Err("icon extraction is only available on Windows for now".into())
}

#[cfg(windows)]
fn extract(source: &Path) -> Result<RgbaImage, String> {
    win::extract(source)
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use image::RgbaImage;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE, SHIL_JUMBO,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    struct Com(bool);
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: balances the successful CoInitializeEx on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    pub fn extract(source: &Path) -> Result<RgbaImage, String> {
        // SAFETY: plain COM initialisation for this thread; undone by `Com` on drop.
        let com = Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
        // The shell refuses mixed separators (Steam stores its path with forward slashes).
        let wide: Vec<u16> = source
            .as_os_str()
            .encode_wide()
            .map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c })
            .chain(Some(0))
            .collect();
        let mut info = SHFILEINFOW::default();
        // SAFETY: `wide` is NUL-terminated and `info` is a valid out pointer of the right size.
        let ok = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX,
            )
        };
        if ok == 0 {
            return Err(format!("Windows has no icon for {}", source.display()));
        }
        // Jumbo (256 px) first; some old apps only ship small icons, which Windows then
        // pads into the corner of a 256 canvas. `normalise` trims and rescales those.
        let mut best: Option<RgbaImage> = None;
        for list in [SHIL_JUMBO, SHIL_EXTRALARGE] {
            // SAFETY: standard shell image list query.
            let Ok(images) = (unsafe { SHGetImageList::<IImageList>(list as i32) }) else { continue };
            // SAFETY: the index came from SHGetFileInfoW for this image list family.
            let Ok(icon) = (unsafe { images.GetIcon(info.iIcon, ILD_TRANSPARENT.0) }) else { continue };
            let img = icon_to_rgba(icon);
            // SAFETY: we own the icon returned by GetIcon.
            unsafe {
                let _ = DestroyIcon(icon);
            }
            if let Some(img) = img {
                let opaque = img.pixels().filter(|p| p[3] > 10).count();
                if opaque > 64 * 64 || list == SHIL_EXTRALARGE {
                    best = Some(img);
                    break;
                }
                best.get_or_insert(img);
            }
        }
        drop(com);
        best.ok_or_else(|| format!("could not read the icon of {}", source.display()))
    }

    fn icon_to_rgba(icon: HICON) -> Option<RgbaImage> {
        let mut ii = ICONINFO::default();
        // SAFETY: valid icon handle, valid out pointer. The bitmaps it returns are ours to delete.
        unsafe { GetIconInfo(icon, &mut ii) }.ok()?;
        let color = bitmap_bgra(ii.hbmColor);
        let mask = bitmap_bgra(ii.hbmMask);
        // SAFETY: deleting the bitmaps GetIconInfo created for us.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let (w, h, mut px) = color?;
        if px.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            // Old icon without alpha: transparency comes from the AND mask (white = see-through).
            if let Some((mw, mh, m)) = mask {
                if mw == w && mh >= h {
                    for (p, mp) in px.as_chunks_mut::<4>().0.iter_mut().zip(m.as_chunks::<4>().0) {
                        p[3] = if mp[0] == 0 { 255 } else { 0 };
                    }
                }
            }
        }
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2); // BGRA → RGBA
        }
        RgbaImage::from_raw(w, h, px)
    }

    fn bitmap_bgra(bmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
        if bmp.is_invalid() {
            return None;
        }
        let mut bm = BITMAP::default();
        // SAFETY: `bm` is a BITMAP-sized out buffer.
        let n = unsafe {
            GetObjectW(HGDIOBJ(bmp.0), std::mem::size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast()))
        };
        if n == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth as u32, bm.bmHeight as u32);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bm.bmWidth,
                biHeight: -bm.bmHeight, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        // SAFETY: memory DC for GetDIBits; buffer is w*h*4 bytes for a 32-bit top-down DIB.
        let lines = unsafe {
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(dc, bmp, 0, h, Some(buf.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            lines
        };
        (lines > 0).then_some((w, h, buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_and_names_are_safe() {
        assert_eq!(slug("Visual Studio Code"), "visual-studio-code");
        assert_eq!(slug("../../evil"), "evil");
        assert_eq!(slug("ديسكورد"), "icon");
        assert!(is_icon_name("discord.png"));
        assert!(!is_icon_name("../config.json"));
        assert!(!is_icon_name("Discord.png"));
        assert!(!is_icon_name(".png"));
    }

    #[test]
    fn small_icons_are_trimmed_and_scaled_to_the_same_size() {
        let mut img: RgbaImage = ImageBuffer::from_pixel(256, 256, Rgba([0, 0, 0, 0]));
        for y in 0..32 {
            for x in 0..32 {
                img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }
        let out = normalise(&img).unwrap_or_else(|| RgbaImage::new(1, 1));
        assert_eq!(out.dimensions(), (ICON_SIZE, ICON_SIZE));
        let opaque = out.pixels().filter(|p| p[3] > 200).count() as u32;
        assert!(opaque > CONTENT * CONTENT * 9 / 10, "logo fills the content box");
        assert_eq!(out.get_pixel(5, 5)[3], 0, "margin stays transparent");
    }

    #[cfg(windows)]
    #[test]
    fn extracts_a_real_icon_from_the_shell() {
        let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        let dir = std::env::temp_dir().join(format!("sdm-icons-{}", std::process::id()));
        let src = save_icon(&windir.join("explorer.exe"), &dir, "Explorer").unwrap_or_default();
        assert!(src.starts_with("user-icons/explorer-") && src.ends_with(".png"), "{src}");
        let name = src.trim_start_matches("user-icons/");
        assert!(is_icon_name(name));
        let saved = image::open(dir.join(name)).map(|i| i.to_rgba8()).unwrap_or_default();
        assert_eq!(saved.dimensions(), (ICON_SIZE, ICON_SIZE));
        let _ = std::fs::remove_dir_all(dir);
    }
}
