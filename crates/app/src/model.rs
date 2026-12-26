//! The language model: a file next to the program. Windows reads its pages when they are touched and
//! may drop them again. The setup supplies the matching file.
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Compression::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Memory::*;
use windows::core::{HSTRING, PCWSTR};

const STAMP: &str = env!("MODEL_STAMP");
fn size() -> u64 {
    env!("MODEL_SIZE").parse().unwrap_or(0)
}

pub fn file(folder: &Path) -> PathBuf {
    folder.join(format!("model-{STAMP}.bin"))
}

/// The whole model, in place until the program ends.
pub fn open() -> Option<&'static [u8]> {
    let here = std::env::current_exe().ok()?;
    let mut path = file(here.parent()?);
    // A build run by its developer may work with the model as training left it.
    if cfg!(debug_assertions)
        && !path.exists()
        && let Some(p) = std::env::var_os("AXELKEYS_MODEL")
    {
        path = p.into();
    }
    // An antivirus may hold the file for a moment.
    for _ in 0..20 {
        if let Some(data) = map(&path) {
            return Some(data).filter(|d| d.len() as u64 == size());
        }
        if !path.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    None
}

/// A file as memory: Windows shares its pages between programs and takes them back when it needs to.
pub fn map(path: &Path) -> Option<&'static [u8]> {
    unsafe {
        let access = FILE_GENERIC_READ.0;
        let share = FILE_SHARE_READ | FILE_SHARE_DELETE;
        let f =
            CreateFileW(&HSTRING::from(path), access, share, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let mut size = 0;
        let whole = GetFileSizeEx(f, &mut size).ok().filter(|_| size > 0);
        let view = whole.and_then(|_| {
            let m = CreateFileMappingW(f, None, PAGE_READONLY, 0, 0, PCWSTR::null()).ok()?;
            let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
            let _ = CloseHandle(m);
            (!v.Value.is_null()).then_some(v.Value as *const u8)
        });
        let _ = CloseHandle(f);
        Some(std::slice::from_raw_parts(view?, size as usize))
    }
}

/// Undo Windows' own LZMS.
pub fn inflate(packed: &[u8], size: usize) -> windows::core::Result<Vec<u8>> {
    let mut data = vec![0u8; size];
    let mut n = 0;
    unsafe {
        let mut h = DECOMPRESSOR_HANDLE::default();
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut h)?;
        let r =
            Decompress(h, Some(packed.as_ptr() as _), packed.len(), Some(data.as_mut_ptr() as _), size, Some(&mut n));
        let _ = CloseDecompressor(h);
        r?;
    }
    data.truncate(n);
    Ok(data)
}

// ----- warming up -----
//
// While nobody types, Windows may take the pages of the model back, and the first word after a pause
// would then wait for the disk longer than a key may wait: the correction was skipped. So when typing
// begins, a thread of its own reads the parts every word needs. Nothing is held when nobody types.

static HOT: std::sync::OnceLock<Vec<(usize, usize)>> = std::sync::OnceLock::new();
static WAKE: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

/// Remember the parts of the model each word needs and start the thread that reads them.
pub fn hot(data: &'static [u8]) {
    use engine::pack::{Pack, Sec};
    let Some(p) = Pack::open(data) else { return };
    // Everything but the vectors of rare words, which a word needs only when it is one of them.
    let all = [
        Sec::Config, Sec::Words, Sec::WordOffsets, Sec::Flags, Sec::LogCount, Sec::Sorted, Sec::Emb, Sec::EmbScale, Sec::Bias,
        Sec::Dense, Sec::Valid, Sec::Yo, Sec::Trigram, Sec::Forced, Sec::Rank, Sec::Letters, Sec::Lens, Sec::Marks,
    ];
    let parts: Vec<(usize, usize)> = all.iter().map(|s| p.raw(*s)).filter(|r| !r.is_empty()).map(|r| (r.as_ptr() as usize, r.len())).collect();
    if HOT.set(parts).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("warm".into()).spawn(|| {
        unsafe {
            use windows::Win32::System::Threading::*;
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        loop {
            {
                let mut go = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
                while !*go {
                    go = WAKE.1.wait(go).unwrap_or_else(|e| e.into_inner());
                }
                *go = false;
            }
            warm_now();
        }
    });
}

fn warm_now() {
    let Some(parts) = HOT.get() else { return };
    unsafe {
        use windows::Win32::System::Threading::GetCurrentProcess;
        let ranges: Vec<WIN32_MEMORY_RANGE_ENTRY> =
            parts.iter().map(|&(at, len)| WIN32_MEMORY_RANGE_ENTRY { VirtualAddress: at as *mut _, NumberOfBytes: len }).collect();
        // Asks the disk for all of it at once; then one touch per page brings it into the program.
        let _ = PrefetchVirtualMemory(GetCurrentProcess(), &ranges, 0);
        for &(at, len) in parts {
            let mut i = 0;
            while i < len {
                std::ptr::read_volatile((at + i) as *const u8);
                i += 4096;
            }
        }
    }
}

static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// After the memory was given back on purpose: read the model again without waiting.
pub fn warm_again() {
    LAST.store(0, std::sync::atomic::Ordering::Relaxed);
    warm();
}

/// Typing begins or a field gets the focus: read the model in the background, at most twice a
/// minute.
pub fn warm() {
    use std::sync::atomic::Ordering::Relaxed;
    let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    if now.saturating_sub(LAST.load(Relaxed)) < 30_000 {
        return;
    }
    LAST.store(now, Relaxed);
    *WAKE.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.1.notify_one();
}
