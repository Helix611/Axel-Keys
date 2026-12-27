use std::process::Command;

fn main() {
    for (key, pattern) in [("BOLD", "Liberation Sans:style=Bold"),
        ("TEXT", "Liberation Sans:style=Regular"), ("MONO", "Liberation Mono:style=Regular")] {
        let out = Command::new("fc-match").args(["-f", "%{file}", pattern]).output()
            .expect("Install fontconfig and Liberation fonts");
        let file = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success() && file.ends_with(".ttf") && !file.contains(['\n','\r']), "Missing TrueType font {pattern}");
        println!("cargo:rerun-if-changed={file}");
        println!("cargo:rustc-env=AXEL_{key}={file}");
    }
}
