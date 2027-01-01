use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn parse_version_tuple(version: &str) -> (u16, u16, u16, u16) {
    let mut parts = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| p.parse::<u16>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(1),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn main() {
    println!("cargo:rerun-if-env-changed=PEEK_RELEASE_VERSION");
    println!("cargo:rerun-if-changed=../../assets/icons/peek.ico");

    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let resolved_version = env::var("PEEK_RELEASE_VERSION")
        .ok()
        .map(|v| v.trim().trim_start_matches(['v', 'V']).to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or(pkg_version);
    println!("cargo:rustc-env=PEEK_APP_VERSION={resolved_version}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_abs = fs::canonicalize(manifest_dir.join("../../assets/icons/peek.ico"))
        .unwrap_or_else(|_| manifest_dir.join("../../assets/icons/peek.ico"));
    // Strip Windows extended-length prefix \\?\ which rc.exe rejects.
    let ico_str = ico_abs
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");

    let (maj, min, pat, rev) = parse_version_tuple(&resolved_version);
    let rc_content = format!(
        r#"#pragma code_page(65001)
1 ICON "{ico_str}"

1 VERSIONINFO
FILEVERSION {maj},{min},{pat},{rev}
PRODUCTVERSION {maj},{min},{pat},{rev}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "PEeK - Private Cinema Client"
            VALUE "FileVersion", "{maj}.{min}.{pat}.{rev}"
            VALUE "InternalName", "PEeK"
            VALUE "OriginalFilename", "PEeK.exe"
            VALUE "ProductName", "PEeK"
            VALUE "ProductVersion", "{resolved_version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 0x04B0
    END
END
"#
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let rc_path = out_dir.join("peek_app.rc");
    fs::write(&rc_path, rc_content).expect("write generated peek_app.rc");

    if let Some(rc) = find_rc_exe() {
        let res_path = out_dir.join("peek_app.res");
        let status = Command::new(&rc)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .unwrap_or_else(|e| panic!("failed to run rc.exe ({}): {e}", rc.display()));
        assert!(status.success(), "rc.exe failed with status {status}");
        println!("cargo:rustc-link-arg-bin=peek-app={}", res_path.display());
        return;
    }

    if let Some(windres) = find_on_path("windres.exe") {
        let obj_path = out_dir.join("peek_app_res.o");
        let status = Command::new(&windres)
            .args(["--target=pe-x86-64", "-O", "coff", "-i"])
            .arg(&rc_path)
            .arg("-o")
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
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let ver_name = entry.file_name().to_string_lossy().to_string();
            let candidate = entry.path().join("x64").join("rc.exe");
            if candidate.is_file()
                && best.as_ref().is_none_or(|(b, _)| ver_name > *b)
            {
                best = Some((ver_name, candidate));
            }
        }
    }
    best.map(|(_, p)| p)
}
