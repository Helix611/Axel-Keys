use std::{env, fs, path::Path};

#[path = "../dll_link.rs"]
mod dll_link;
#[path = "../model_stamp.rs"]
mod model_stamp;
use model_stamp::stamp;

fn main() {
    // The trained model lies next to the program as a file. The program knows its size and stamp,
    // so it never works with another one. `prep installer` puts both into the setup.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Produce the same PE timestamp for the same build inputs.
        println!("cargo:rustc-link-arg-bin=axelkeys=/Brepro");
    }
    let model = env::var("AXELKEYS_MODEL").unwrap_or_else(|_| "../../model/compact.bin".into());
    for asset in ["app.rc", "app.manifest", "icon.ico", "paused.ico"] {
        println!("cargo:rerun-if-changed=assets/{asset}");
    }
    println!("cargo:rerun-if-env-changed=AXELKEYS_MODEL");
    println!("cargo:rerun-if-changed={model}");
    dll_link::write();
    let data = if Path::new(&model).exists() { fs::read(&model).unwrap() } else { vec![] };
    println!("cargo:rustc-env=MODEL_STAMP={:016x}", stamp(&data));
    println!("cargo:rustc-env=MODEL_SIZE={}", data.len());
    embed_resource::compile("assets/app.rc", embed_resource::NONE).manifest_required().unwrap();
}
