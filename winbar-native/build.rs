//! Embeds `assets/infinity-bar.ico`, `winbar-native.exe.manifest`, and `VERSIONINFO` via `rc.exe`.
//! Degrades gracefully with a cargo warning if the Windows SDK `rc.exe` is unavailable.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where").arg("rc.exe").output()
        && out.status.success()
        && let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next()
    {
        let p = PathBuf::from(line.trim());
        if p.exists() {
            return Some(p);
        }
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.exists())
            .collect();
        versions.sort();
        return versions.pop();
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=installer/winbar-native.rc");
    println!("cargo:rerun-if-changed=installer/winbar-native.exe.manifest");
    println!("cargo:rerun-if-changed=../assets/infinity-bar.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping icon/manifest resource embedding");
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let res_path = out_dir.join("winbar-native.res");
    let status = Command::new(&rc_exe)
        .args([
            "/nologo",
            "/fo",
            res_path.to_str().expect("utf8 res path"),
            "installer/winbar-native.rc",
        ])
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(s) => {
            println!("cargo:warning=rc.exe exited with {s}; skipping resource embedding");
        }
        Err(err) => {
            println!("cargo:warning=failed invoking rc.exe ({err}); skipping resource embedding");
        }
    }
}
