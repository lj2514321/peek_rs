use std::ffi::{c_char, c_int, c_ulong, c_void, CString};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct MpvProbeResult {
    pub dll_path: Option<PathBuf>,
    pub api_version: Option<String>,
    pub create_ok: bool,
    pub error: Option<String>,
}

/// Probes `libmpv-2.dll` lifecycle without loading any media or triggering playback.
pub fn probe_libmpv() -> MpvProbeResult {
    let candidates = [
        PathBuf::from("libmpv-2.dll"),
        PathBuf::from(r"f:\embyplayer\build\windows\x64\runner\Release\libmpv-2.dll"),
    ];

    let found = candidates.into_iter().find(|p| p.exists());
    let Some(path) = found else {
        return MpvProbeResult {
            dll_path: None,
            api_version: None,
            create_ok: false,
            error: Some("libmpv-2.dll not found in cwd or PEeK Release dir".into()),
        };
    };

    unsafe {
        let lib = match libloading::Library::new(&path) {
            Ok(lib) => lib,
            Err(e) => {
                return MpvProbeResult {
                    dll_path: Some(path),
                    api_version: None,
                    create_ok: false,
                    error: Some(format!("Library::new failed: {e}")),
                };
            }
        };

        type FnApiVersion = unsafe extern "C" fn() -> c_ulong;
        type FnCreate = unsafe extern "C" fn() -> *mut c_void;
        type FnSetOpt = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
        type FnDestroy = unsafe extern "C" fn(*mut c_void);

        let api_version = lib
            .get::<FnApiVersion>(b"mpv_client_api_version\0")
            .ok()
            .map(|f| {
                let raw = f();
                format!("{}.{}", raw >> 16, raw & 0xffff)
            });

        let mut create_ok = false;
        let mut error = None;

        if let (Ok(create), Ok(destroy)) = (
            lib.get::<FnCreate>(b"mpv_create\0"),
            lib.get::<FnDestroy>(b"mpv_terminate_destroy\0"),
        ) {
            let ctx = create();
            if !ctx.is_null() {
                if let Ok(set_opt) = lib.get::<FnSetOpt>(b"mpv_set_option_string\0") {
                    let k = CString::new("vo").unwrap();
                    let v = CString::new("null").unwrap();
                    let _ = set_opt(ctx, k.as_ptr(), v.as_ptr());
                }
                create_ok = true;
                destroy(ctx);
            } else {
                error = Some("mpv_create returned null".into());
            }
        } else {
            error = Some("missing mpv_create/mpv_terminate_destroy symbols".into());
        }

        MpvProbeResult {
            dll_path: Some(path),
            api_version,
            create_ok,
            error,
        }
    }
}
