// The exe icon through windres (MinGW) or rc (MSVC). Without either the exe still builds, with the default icon.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.rc");
    let dir = std::env::var("OUT_DIR").unwrap();
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        let out = format!("{dir}/icon.res");
        // rc.exe is rarely in PATH; take the newest from Windows Kits.
        let kits = std::env::var("ProgramFiles(x86)").unwrap_or_default() + r"\Windows Kits\10\bin";
        let mut found: Vec<_> = std::fs::read_dir(kits).into_iter().flatten().flatten().map(|d| d.path().join(r"x64\rc.exe")).filter(|p| p.exists()).collect();
        found.sort();
        let rc = found.pop().unwrap_or("rc".into());
        if Command::new(rc).args(["/nologo", "/fo", &out, "assets/icon.rc"]).status().is_ok_and(|s| s.success()) {
            println!("cargo:rustc-link-arg-bins={out}");
        }
        return;
    }
    let out = format!("{dir}/icon.o");
    for tool in ["x86_64-w64-mingw32-windres", "windres"] {
        if Command::new(tool).args(["assets/icon.rc", "-O", "coff", "-o", &out]).status().is_ok_and(|s| s.success()) {
            println!("cargo:rustc-link-arg-bins={out}");
            return;
        }
    }
}
