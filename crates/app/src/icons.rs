//! The icons of the programs on the «Programs» page, so that they can be told apart at a glance.
//! Only where the program file is kept is remembered, beside the list of names; nothing is sent.
use crate::store;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

/// Side of a kept icon in pixels.
const SIZE: usize = crate::ui::ICON_SIDE;
/// Where the file of each listed program is; kept with the list, in `programs.json`.
static PATHS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn paths<R>(f: impl FnOnce(&mut HashMap<String, String>) -> R) -> R {
    let mut p = PATHS.lock().unwrap_or_else(|e| e.into_inner());
    f(p.get_or_insert_with(HashMap::new))
}

pub fn path(name: &str) -> Option<String> {
    paths(|all| all.get(name).cloned())
}

/// A program was seen in front, or read from the list: remember where its file is. True when that
/// is news and the list is to be written again.
pub fn note(name: &str, path: &str) -> bool {
    paths(|all| {
        let news = all.get(name).map(String::as_str) != Some(path);
        if news {
            all.insert(name.to_string(), path.to_string());
        }
        news
    })
}

/// Programs listed before their files were remembered: most of them are running right now.
fn look_for(names: &[String]) {
    let lacking: Vec<&String> = paths(|all| names.iter().filter(|n| !all.contains_key(*n)).collect());
    if lacking.is_empty() {
        return;
    }
    let mut ids = [0u32; 4096];
    let mut bytes = 0;
    if unsafe { EnumProcesses(ids.as_mut_ptr(), std::mem::size_of_val(&ids) as u32, &mut bytes) }.is_err() {
        return;
    }
    let mut found = vec![];
    for &pid in &ids[..bytes as usize / 4] {
        let Some(path) = path_of(pid) else { continue };
        let name = crate::apps::name_of(&path);
        if lacking.iter().any(|n| **n == name) && !found.iter().any(|(n, _)| *n == name) {
            found.push((name, path));
        }
    }
    if !found.is_empty() {
        for (name, path) in &found {
            note(name, path);
        }
        let seen = crate::shared::lock(&crate::probe::SEEN).clone();
        store::save_programs(&seen);
    }
}

fn path_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 600];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// The icon of a program file as `SIZE` × `SIZE` pixels, 0xAARRGGBB; none when it has none.
pub fn extract(path: &str) -> Option<Vec<u32>> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    unsafe {
        let mut icon = HICON::default();
        let got = SHDefExtractIconW(PCWSTR(wide.as_ptr()), 0, 0, Some(&mut icon), None, SIZE as u32);
        if got.0 != 0 || icon.is_invalid() {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            biHeight: -(SIZE as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let out = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|map| {
            let old = SelectObject(dc, map.into());
            let drawn = DrawIconEx(dc, 0, 0, icon, SIZE as i32, SIZE as i32, 0, None, DI_NORMAL).is_ok();
            let _ = GdiFlush();
            let px = (drawn && !bits.is_null()).then(|| std::slice::from_raw_parts(bits as *const u32, SIZE * SIZE).to_vec());
            SelectObject(dc, old);
            let _ = DeleteObject(map.into());
            px
        });
        let _ = DeleteDC(dc);
        let _ = DestroyIcon(icon);
        out.and_then(straight)
    }
}

/// Windows leaves the colours multiplied by the opacity, and an old icon without one all clear.
fn straight(mut px: Vec<u32>) -> Option<Vec<u32>> {
    if px.iter().all(|p| p >> 24 == 0) {
        for p in px.iter_mut().filter(|p| **p != 0) {
            *p |= 0xff00_0000;
        }
    } else {
        for p in px.iter_mut() {
            let a = *p >> 24;
            if a > 0 && a < 255 {
                let c = |s: u32| (((*p >> s) & 255) * 255 / a).min(255) << s;
                *p = a << 24 | c(16) | c(8) | c(0);
            }
        }
    }
    px.iter().any(|p| p >> 24 != 0).then_some(px)
}

/// The path an icon was read from, and the icon, if the file has one.
type Kept = HashMap<String, (String, Option<Rc<Vec<u32>>>)>;
thread_local!(static ICONS: RefCell<Kept> = RefCell::default());
// Names already looked for among the running programs: the search is made once, not every frame.
thread_local!(static SOUGHT: RefCell<HashSet<String>> = RefCell::default());

/// The icons of the listed programs, in the same order. A file is read again only when the program
/// has moved, as one that updates itself does.
pub fn of(names: &[String]) -> Vec<Option<Rc<Vec<u32>>>> {
    ICONS.with_borrow_mut(|kept| {
        let unsought: Vec<String> = SOUGHT.with_borrow_mut(|s| names.iter().filter(|n| !s.contains(*n) && s.insert((*n).clone())).cloned().collect());
        if !unsought.is_empty() {
            look_for(&unsought);
        }
        names
            .iter()
            .map(|n| {
                paths(|all| {
                    let now = all.get(n)?;
                    if kept.get(n).is_none_or(|k| k.0 != *now) {
                        kept.insert(n.clone(), (now.clone(), extract(now).map(Rc::new)));
                    }
                    kept.get(n)?.1.clone()
                })
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_of_windows_has_an_icon() {
        let px = extract(r"C:\Windows\explorer.exe").expect("explorer has an icon");
        assert_eq!(px.len(), SIZE * SIZE);
        assert!(px.iter().filter(|p| *p >> 24 > 200).count() > SIZE * 4);
        assert!(extract(r"C:\no\such.exe").is_none());
    }
}
