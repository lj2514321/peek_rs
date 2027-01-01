use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../assets/icons/peek.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));

    if let Some(rc) = find_rc_exe() {
        let res_path = out_dir.join("peek_app.res");
        let status = Command::new(&rc)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg("app.rc")
            .status()
            .unwrap_or_else(|e| panic!("failed to run rc.exe ({}): {e}", rc.display()));
        assert!(status.success(), "rc.exe failed with status {status}");
        println!("cargo:rustc-link-arg-bin=peek-app={}", res_path.display());
        return;
    }

    if let Some(windres) = find_on_path("windres.exe") {
        let obj_path = out_dir.join("peek_app_res.o");
        let status = Command::new(&windres)
            .args(["--target=pe-x86-64", "-O", "coff", "-i", "app.rc", "-o"])
            .arg(&obj_path)
            .status()
            .unwrap_or_else(|e| {
                panic!("failed to run windres.exe ({}): {e}", windres.display())
            });
        assert!(status.success(), "windres.exe failed with status {status}");
        println!("cargo:rustc-link-arg-bin=peek-app={}", obj_path.display());
        return;
    }

    panic!("No Windows resource compiler (rc.exe or windres.exe) found");
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(p) = find_on_path("rc.exe") {
        return Some(p);
    }
    let mut kit_roots: Vec<PathBuf> = vec![
        PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin"),
        PathBuf::from(r"D:\Windows Kits\10\bin"),
    ];
    if let Ok(sdk_dir) = env::var("WindowsSdkDir") {
        kit_roots.insert(0, Path::new(&sdk_dir).join("bin"));
    }

    let mut best: Option<(String, PathBuf)> = None;
    for root in kit_roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let ver_name = entry.file_name().to_string_lossy().to_string();
            let candidate = entry.path().join("x64").join("rc.exe");
            if candidate.is_file() {
                if best.as_ref().is_none_or(|(b, _)| ver_name > *b) {
                    best = Some((ver_name, candidate));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}
