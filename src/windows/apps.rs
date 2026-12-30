//! The installed apps: what the start menu shows, with those from the Microsoft Store.

use crate::apps::App;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree},
        UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItemImageFactory, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY},
    },
    core::{HSTRING, Result},
};

pub fn apps() -> Vec<App> {
    let mut all = list().unwrap_or_default();
    all.sort_by_cached_key(|app| app.name.to_lowercase());
    all
}

fn list() -> Result<Vec<App>> {
    let mut all = vec![];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut next = [None];
        while items.Next(&mut next, None).is_ok() && let Some(item) = next[0].take() {
            let (Some(name), Some(id)) = (text(&item, SIGDN_NORMALDISPLAY), text(&item, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            all.push(App { hidden: is_no_app(&id), icon: id.clone(), id, name, ..Default::default() });
        }
    }
    Ok(all)
}

fn text(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let text = item.GetDisplayName(kind).ok()?;
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        result
    }
}

/// Start menus also have manuals, websites, and programs that remove other programs.
fn is_no_app(id: &str) -> bool {
    let id = id.to_lowercase();
    id.starts_with("http") || id.rsplit('\\').next().unwrap_or("").starts_with("unins") || [".txt", ".rtf", ".htm", ".html", ".chm", ".pdf", ".url", ".md"].iter().any(|end| id.ends_with(end))
}

pub fn icon(app: &App, size: i32) -> Image { picture(&app.icon, size).unwrap_or_default() }

fn picture(id: &str, size: i32) -> Result<Image> {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(size as u32, size as u32);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(format!(r"shell:AppsFolder\{id}")), None)?;
        let bitmap = item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY)?;
        // A height below zero asks for the top line first.
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let screen = GetDC(None);
        GetDIBits(screen, bitmap, 0, size as u32, Some(pixels.make_mut_bytes().as_mut_ptr().cast()), &mut BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
    }
    let pixels_now = pixels.make_mut_slice();
    let solid = pixels_now.iter().all(|p| p.a == 0); // an old icon that knows nothing about transparency
    for p in pixels_now { (p.r, p.b) = (p.b, p.r); if solid { p.a = 255; } } // Windows has blue first
    Ok(Image::from_rgba8_premultiplied(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_no_app_is_left_out() {
        for id in [r"{6D809377-6AF0-444B-8957-A3773F02200E}\Git\ReleaseNotes.html", "https://www.python.org/", r"C:\Games\unins000.exe"] { assert!(is_no_app(id), "{id}"); }
        for id in ["Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "308046B0AF4A39CB", r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe"] { assert!(!is_no_app(id), "{id}"); }
    }
}
