//! Sounds and texts: files next to the program, put there by the setup.
use std::sync::OnceLock;

/// The whole file in place, page-aligned. None when it is not there: the program works without it.
pub fn bytes(name: &str) -> Option<&'static [u8]> {
    static KEYS: OnceLock<Option<&[u8]>> = OnceLock::new();
    static TEXTS: OnceLock<Option<&[u8]>> = OnceLock::new();
    let kept = match name {
        "keys.bin" => &KEYS,
        "texts.bin" => &TEXTS,
        _ => return None,
    };
    *kept.get_or_init(|| {
        let next = std::env::current_exe().ok().and_then(|p| crate::model::map(&p.parent()?.join(name)));
        // A build run by its developer has no setup behind it.
        #[cfg(debug_assertions)]
        let next =
            next.or_else(|| crate::model::map(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join(name)));
        next
    })
}
