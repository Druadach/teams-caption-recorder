use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/teams.ico");
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    let rc_path = std::path::Path::new(&out_dir).join("teams_icon.rc");
    // Path relative to crate root (windres working dir is crate root), resolved absolutely for safety.
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let ico_abs = std::path::Path::new(&manifest).join("assets/teams.ico");
    let ico_str = ico_abs.to_string_lossy().replace('\\', "\\\\");
    std::fs::write(&rc_path, format!("1 ICON \"{}\"\n", ico_str)).expect("write rc");

    let obj_path = std::path::Path::new(&out_dir).join("teams_icon.o");
    let windres =
        std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".to_string());
    let rc_ok = Command::new(&windres)
        .arg("-i")
        .arg(&rc_path)
        .arg("-o")
        .arg(&obj_path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if rc_ok {
        // Pass .o directly as linker arg: static archives would be skipped for pure-resource objects.
        println!("cargo:rustc-link-arg={}", obj_path.display());
    }
}
