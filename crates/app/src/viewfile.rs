//! Look files on the disk, and the dialogs of Windows that ask for them.
use crate::store::read_capped;
use crate::views::{FILE_MOST, View, from_text, to_text};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR, w};

fn read(path: &Path) -> Option<View> {
    from_text(&read_capped(path, FILE_MOST)?)
}
fn save(path: &Path, v: &View) -> bool {
    let tmp = path.with_extension("axellook-new");
    let done = std::fs::write(&tmp, to_text(v)).and_then(|()| std::fs::rename(&tmp, path)).is_ok();
    if !done {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// 0 nothing to tell, 1 a dialog is open, 2 saved, 3 could not be read, 4 could not be written.
static STATE: AtomicU8 = AtomicU8::new(0);
static NEW: Mutex<Option<View>> = Mutex::new(None);

pub fn state() -> u8 {
    STATE.load(SeqCst)
}
/// What was told is old news on the next page.
pub fn forget() {
    for told in 2..=4 {
        let _ = STATE.compare_exchange(told, 0, SeqCst, SeqCst);
    }
}
/// A look has come from a file; told once.
pub fn take_new() -> Option<View> {
    NEW.lock().ok()?.take()
}

fn away(work: impl FnOnce() -> u8 + Send + 'static) {
    if STATE.swap(1, SeqCst) == 1 {
        return;
    }
    let made = std::thread::Builder::new().name("look".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let state = work();
        unsafe { CoUninitialize() };
        STATE.store(state, SeqCst);
        // The window may be asleep.
        crate::window::updates_changed();
    });
    if made.is_err() {
        STATE.store(0, SeqCst);
    }
}

/// Ask for a file and read it, away from the window.
pub fn load_from_file() {
    away(|| match unsafe { ask(None) } {
        None => 0,
        Some(path) => match read(Path::new(&path)) {
            Some(v) => {
                if let Ok(mut n) = NEW.lock() {
                    *n = Some(v);
                }
                0
            }
            None => 3,
        },
    });
}
pub fn save_to_file(v: View) {
    away(move || match unsafe { ask(Some(&v.name)) } {
        None => 0,
        Some(path) => if save(Path::new(&path), &v) { 2 } else { 4 },
    });
}

/// `name`: save under this name; none: open.
unsafe fn ask(name: Option<&str>) -> Option<String> {
    unsafe {
        let d: IFileDialog = if name.is_some() {
            windows::core::Interface::cast(&CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?).ok()?
        } else {
            windows::core::Interface::cast(&CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?).ok()?
        };
        let kind = HSTRING::from(crate::tr("Вид Axel Keys", "Axel Keys look"));
        let kinds = [COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: w!("*.axellook") }];
        let more = if name.is_some() { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST };
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | more).ok()?;
        let _ = d.SetFileTypes(&kinds);
        let _ = d.SetDefaultExtension(w!("axellook"));
        if let Some(n) = name {
            let plain: String = n.chars().map(|c| if r#"\/:*?"<>|."#.contains(c) { '_' } else { c }).collect();
            let _ = d.SetFileName(&HSTRING::from(plain));
        }
        d.Show(None).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path
    }
}

#[cfg(test)]
#[test]
fn files_are_written_whole_and_read_with_care() {
    let folder = std::env::temp_dir().join(format!("axelkeys-looks-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("вид.axellook");
    let v = View::of(&crate::store::Settings::default(), "Ночь");
    assert!(save(&file, &v));
    assert_eq!(read(&file), Some(v.clone()));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    std::fs::write(&file, " ".repeat(FILE_MOST as usize + 1)).unwrap();
    assert!(read(&file).is_none() && read(&folder).is_none() && read(&folder.join("нет")).is_none());
    assert!(!save(&folder.join("нет").join("x.axellook"), &v));
    std::fs::remove_dir_all(folder).unwrap();
}
