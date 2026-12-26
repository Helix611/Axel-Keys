// Shared by the build scripts of the program and the setup: no library is taken from the folder a
// program lies in. The setup runs from Downloads, where anything may lie next to it.
pub fn write() {
    println!("cargo:rerun-if-changed={}/../dll_link.rs", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    for arg in [
        // What a program imports comes from System32 only (Windows 10 1607 and later).
        "/DEPENDENTLOADFLAG:0x800",
        // The runtime of Visual C++ is part of the program: VCRUNTIME140.dll comes with many
        // programs but not with Windows. The rest of the runtime stays Windows' own ("hybrid
        // CRT" of Microsoft): the start-up code and the static VC runtime belong together.
        "/NODEFAULTLIB:msvcrt.lib",
        "/NODEFAULTLIB:vcruntime.lib",
        "/NODEFAULTLIB:libucrt.lib",
        "/DEFAULTLIB:libcmt.lib",
        "/DEFAULTLIB:libvcruntime.lib",
        "/DEFAULTLIB:ucrt.lib",
    ] {
        println!("cargo:rustc-link-arg-bins={arg}");
    }
}
