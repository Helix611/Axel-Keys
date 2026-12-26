//! Ordinary Windows resources for both programs: icon, manifest, version and, for the setup, the
//! compressed files it installs. `prep installer` puts those files into the folder named by
//! AXELKEYS_PAYLOAD; without it the setup builds empty and says that it is damaged.
use std::{env, fs, path::Path, path::PathBuf};

#[path = "../dll_link.rs"]
mod dll_link;

/// The resources of the setup and the files they are read from.
const FILES: [&str; 5] = ["APP", "UNINSTALL", "MODEL", "KEYS", "TEXTS"];

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let assets = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../app/assets");
    let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
    println!("cargo:rerun-if-changed=build.rs");
    dll_link::write();
    println!("cargo:rerun-if-env-changed=AXELKEYS_PAYLOAD");
    for f in ["app.manifest", "icon.ico"] {
        println!("cargo:rerun-if-changed={}", assets.join(f).display());
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The same PE timestamp for the same build inputs.
        println!("cargo:rustc-link-arg-bins=/Brepro");
    }

    let (mut payload, mut stamp, mut size) = (String::new(), "0".repeat(16), "0".to_string());
    if let Some(dir) = env::var_os("AXELKEYS_PAYLOAD").map(PathBuf::from) {
        let note = dir.join("stamp.txt");
        println!("cargo:rerun-if-changed={}", note.display());
        let text = fs::read_to_string(&note).expect("stamp.txt: run `prep installer`");
        let mut parts = text.split_whitespace();
        stamp = parts.next().expect("stamp").into();
        size = parts.next().expect("size").into();
        for name in FILES {
            let file = dir.join(format!("{}.xz", name.to_lowercase()));
            println!("cargo:rerun-if-changed={}", file.display());
            assert!(file.is_file(), "{} is missing", file.display());
            payload += &format!("{name} RCDATA \"{}\"\n", slashes(&file));
        }
    }
    // The setup unpacks the model the program was built for.
    println!("cargo:rustc-env=MODEL_STAMP={stamp}");
    println!("cargo:rustc-env=MODEL_SIZE={size}");

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = format!("{},0", version.replace('.', ","));
    for (bin, internal, title, more) in [
        ("axelkeys-setup", "AxelKeysSetup", "Axel Keys Setup", payload.as_str()),
        ("uninstall", "Uninstall", "Axel Keys Uninstall", ""),
    ] {
        let rc = format!(
            r#"#pragma code_page(65001)
1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Axel"
      VALUE "FileDescription", "{title}"
      VALUE "InternalName", "{internal}"
      VALUE "LegalCopyright", "Copyright (c) 2026 Axel"
      VALUE "OriginalFilename", "{internal}.exe"
      VALUE "ProductName", "Axel Keys"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
{more}"#,
            icon = slashes(&assets.join("icon.ico")),
            manifest = slashes(&assets.join("app.manifest")),
        );
        let path = out.join(format!("{bin}.rc"));
        fs::write(&path, rc).unwrap();
        embed_resource::compile_for(&path, [bin], embed_resource::NONE).manifest_required().unwrap();
    }
}
