//! Dynamic `libmpv-2.dll` runtime wrapper with safe property diagnostics,
//! Render API session (`MpvRenderSession`), and strict credential/URL redaction.

pub mod render_session;
pub use render_session::{
    FrameMailbox, FrameSnapshot, MpvRenderSession, TransportMode,
};

use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use libloading::Library;
use peek_domain::{HardwareDecodingMode, PlaybackPlan};
use thiserror::Error;

const MAX_DIAG_LOG_BYTES: u64 = 1024 * 1024; // 1 MiB rotation

#[derive(Debug, Error)]
pub enum MpvError {
    #[error("libmpv-2.dll not found")]
    NotFound,
    #[error("failed to load libmpv: {0}")]
    Load(String),
    #[error("missing libmpv symbol: {0}")]
    Symbol(String),
    #[error("mpv_create failed")]
    CreateFailed,
    #[error("mpv command error ({0})")]
    Api(i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    pub id: i64,
    pub kind: String, // "video", "audio", "sub"
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub selected: bool,
    pub default: bool,
    pub forced: bool,
    pub external: bool,
    /// Audio channel count (`audio-channels`, `0` for non-audio tracks).
    pub audio_channels: u32,
}

pub fn parse_track_list_json(raw: &str) -> Vec<TrackInfo> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let id = t.get("id")?.as_i64()?;
                    let kind = t.get("type")?.as_str()?.to_string();
                    Some(TrackInfo {
                        id,
                        kind,
                        title: t
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        lang: t
                            .get("lang")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        codec: t
                            .get("codec")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        selected: t
                            .get("selected")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        default: t
                            .get("default")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        forced: t
                            .get("forced")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        external: t
                            .get("external")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        audio_channels: t
                            .get("audio-channels")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChapterInfo {
    pub title: String,
    pub start_sec: f64,
}

/// Parses mpv's JSON `chapter-list` node (`[{"title":"…","time":12.5}, …]`).
pub fn parse_chapter_list_json(raw: &str) -> Vec<ChapterInfo> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let time = c.get("time")?.as_f64()?;
                    Some(ChapterInfo {
                        title: c
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        start_sec: time.max(0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default)]
pub struct SafeDiagnostics {
    pub video_codec: String,
    pub audio_codec: String,
    pub hwdec_current: String,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub dropped_frames: i64,
    pub cache_sec: f64,
}

type FnApiVersion = unsafe extern "C" fn() -> c_ulong;
type FnCreate = unsafe extern "C" fn() -> *mut c_void;
type FnInitialize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnDestroy = unsafe extern "C" fn(*mut c_void);
type FnSetOpt = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnSetPropStr = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnSetProp = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *const c_void) -> c_int;
type FnGetPropStr = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnCommand = unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int;

const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_DOUBLE: c_int = 5;
const MPV_FORMAT_NODE: c_int = 6;
const MPV_FORMAT_NODE_ARRAY: c_int = 7;

#[repr(C)]
union MpvNodeValue {
    string: *const c_char,
    list: *const MpvNodeList,
    // mpv_node includes 64-bit scalar formats in the same union.
    int64: i64,
}

#[repr(C)]
struct MpvNode {
    value: MpvNodeValue,
    format: c_int,
}

#[repr(C)]
struct MpvNodeList {
    num: c_int,
    values: *const MpvNode,
    keys: *const *const c_char,
}

/// Redacts tokens, credentials, and query URLs before writing diagnostic logs.
pub fn redact_sensitive(input: &str, known_secrets: &[&str]) -> String {
    let mut out = input.to_string();
    for secret in known_secrets {
        if !secret.is_empty() {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    // Redact common auth query params / headers in case an error string echoes them.
    for marker in ["api_key=", "Token=", "token=", "X-Emby-Token:", "Authorization:"] {
        let mut search_from = 0;
        while let Some(rel) = out[search_from..].find(marker) {
            let mut start = search_from + rel + marker.len();
            while out.as_bytes().get(start) == Some(&b' ') {
                start += 1;
            }
            let end = out[start..]
                .find(|c: char| c == '&' || c == ' ' || c == '"' || c == '\r' || c == '\n')
                .map(|off| start + off)
                .unwrap_or(out.len());
            if end > start {
                out.replace_range(start..end, "[REDACTED]");
                search_from = start + "[REDACTED]".len();
            } else {
                search_from = start;
            }
        }
    }
    out
}

pub fn append_diagnostic_log(line: &str, known_secrets: &[&str]) {
    let Some(data_dir) = peek_storage::data_dir() else {
        return;
    };
    let dir = data_dir.join("logs");
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("playback_diagnostics.log");
    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() >= MAX_DIAG_LOG_BYTES {
            let prev = dir.join("playback_diagnostics.previous.log");
            let _ = fs::rename(&log_path, prev);
        }
    }
    let clean = redact_sensitive(line, known_secrets);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(f, "{clean}");
    }
}

pub fn locate_libmpv() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from("libmpv-2.dll")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("libmpv-2.dll"));
        }
    }
    candidates.push(PathBuf::from(
        r"f:\embyplayer\build\windows\x64\runner\Release\libmpv-2.dll",
    ));
    candidates.into_iter().find(|p| p.exists())
}

pub struct MpvRuntime {
    lib: Library,
    ctx: *mut c_void,
    pub dll_path: PathBuf,
    pub api_version: String,
    fn_set_opt: FnSetOpt,
    fn_set_prop_str: FnSetPropStr,
    fn_set_prop: FnSetProp,
    fn_get_prop_str: FnGetPropStr,
    fn_free: FnFree,
    fn_command: FnCommand,
    fn_destroy: FnDestroy,
}

// Safety: libmpv handle is documented thread-safe for commands/properties.
unsafe impl Send for MpvRuntime {}
unsafe impl Sync for MpvRuntime {}

impl MpvRuntime {
    /// Creates and initializes a libmpv instance. Pass `headless = true` for `vo=null` tests.
    pub fn new(dll_path: Option<&Path>, hwnd: Option<isize>, headless: bool) -> Result<Self, MpvError> {
        let path = match dll_path {
            Some(p) if p.exists() => p.to_path_buf(),
            _ => locate_libmpv().ok_or(MpvError::NotFound)?,
        };

        unsafe {
            let lib = Library::new(&path).map_err(|e| MpvError::Load(e.to_string()))?;
            let api_fn: FnApiVersion = *lib
                .get(b"mpv_client_api_version\0")
                .map_err(|_| MpvError::Symbol("mpv_client_api_version".into()))?;
            let create_fn: FnCreate = *lib
                .get(b"mpv_create\0")
                .map_err(|_| MpvError::Symbol("mpv_create".into()))?;
            let init_fn: FnInitialize = *lib
                .get(b"mpv_initialize\0")
                .map_err(|_| MpvError::Symbol("mpv_initialize".into()))?;
            let fn_destroy: FnDestroy = *lib
                .get(b"mpv_terminate_destroy\0")
                .map_err(|_| MpvError::Symbol("mpv_terminate_destroy".into()))?;
            let fn_set_opt: FnSetOpt = *lib
                .get(b"mpv_set_option_string\0")
                .map_err(|_| MpvError::Symbol("mpv_set_option_string".into()))?;
            let fn_set_prop_str: FnSetPropStr = *lib
                .get(b"mpv_set_property_string\0")
                .map_err(|_| MpvError::Symbol("mpv_set_property_string".into()))?;
            let fn_set_prop: FnSetProp = *lib
                .get(b"mpv_set_property\0")
                .map_err(|_| MpvError::Symbol("mpv_set_property".into()))?;
            let fn_get_prop_str: FnGetPropStr = *lib
                .get(b"mpv_get_property_string\0")
                .map_err(|_| MpvError::Symbol("mpv_get_property_string".into()))?;
            let fn_free: FnFree = *lib
                .get(b"mpv_free\0")
                .map_err(|_| MpvError::Symbol("mpv_free".into()))?;
            let fn_command: FnCommand = *lib
                .get(b"mpv_command\0")
                .map_err(|_| MpvError::Symbol("mpv_command".into()))?;

            let raw_ver = api_fn();
            let api_version = format!("{}.{}", raw_ver >> 16, raw_ver & 0xffff);
            let ctx = create_fn();
            if ctx.is_null() {
                return Err(MpvError::CreateFailed);
            }

            let runtime = Self {
                lib,
                ctx,
                dll_path: path,
                api_version,
                fn_set_opt,
                fn_set_prop_str,
                fn_set_prop,
                fn_get_prop_str,
                fn_free,
                fn_command,
                fn_destroy,
            };

            // Safe baseline options (lua/osc/libplacebo/vulkan are stripped in bundled libmpv builds).
            for (k, v) in [
                ("keep-open", "yes"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
            ] {
                if let Err(e) = runtime.set_option(k, v) {
                    eprintln!("[peek-mpv] optional option {k}={v} ignored: {e}");
                }
            }

            if headless {
                runtime.set_option("vo", "null")?;
                runtime.set_option("ao", "null")?;
            } else {
                // Bundled media_kit libmpv-2.dll is built with `-Dlibplacebo=disabled -Dvulkan=disabled`
                // and `-Degl-angle=enabled` + `d3d11`! `vo=gpu-next` does NOT exist in it.
                // Raw `log-file` echoes loadfile URLs (including api_key). Keep it OFF by default;
                // enable only when user explicitly sets PEEK_MPV_LOG=1 for local triage.
                runtime.configure_debug_log();
                runtime.set_option("vo", "gpu")?;
                let _ = runtime.set_option("gpu-api", "d3d11");
                let _ = runtime.set_option("gpu-context", "d3d11");
                let _ = runtime.set_option("ao", "wasapi");
                if let Some(wid) = hwnd {
                    runtime.set_option("wid", &wid.to_string())?;
                }
            }

            let code = init_fn(runtime.ctx);
            if code < 0 {
                return Err(MpvError::Api(code));
            }
            Ok(runtime)
        }
    }

    /// Creates a `libmpv` instance configured for `mpv_render_context` (`vo=libmpv`).
    /// Does NOT attach a `wid` child window and keeps raw `log-file` off unless `PEEK_MPV_LOG=1`.
    pub fn new_for_render_api(dll_path: Option<&Path>) -> Result<Self, MpvError> {
        let path = match dll_path {
            Some(p) if p.exists() => p.to_path_buf(),
            _ => locate_libmpv().ok_or(MpvError::NotFound)?,
        };

        unsafe {
            let lib = Library::new(&path).map_err(|e| MpvError::Load(e.to_string()))?;
            let api_fn: FnApiVersion = *lib
                .get(b"mpv_client_api_version\0")
                .map_err(|_| MpvError::Symbol("mpv_client_api_version".into()))?;
            let create_fn: FnCreate = *lib
                .get(b"mpv_create\0")
                .map_err(|_| MpvError::Symbol("mpv_create".into()))?;
            let init_fn: FnInitialize = *lib
                .get(b"mpv_initialize\0")
                .map_err(|_| MpvError::Symbol("mpv_initialize".into()))?;
            let fn_destroy: FnDestroy = *lib
                .get(b"mpv_terminate_destroy\0")
                .map_err(|_| MpvError::Symbol("mpv_terminate_destroy".into()))?;
            let fn_set_opt: FnSetOpt = *lib
                .get(b"mpv_set_option_string\0")
                .map_err(|_| MpvError::Symbol("mpv_set_option_string".into()))?;
            let fn_set_prop_str: FnSetPropStr = *lib
                .get(b"mpv_set_property_string\0")
                .map_err(|_| MpvError::Symbol("mpv_set_property_string".into()))?;
            let fn_set_prop: FnSetProp = *lib
                .get(b"mpv_set_property\0")
                .map_err(|_| MpvError::Symbol("mpv_set_property".into()))?;
            let fn_get_prop_str: FnGetPropStr = *lib
                .get(b"mpv_get_property_string\0")
                .map_err(|_| MpvError::Symbol("mpv_get_property_string".into()))?;
            let fn_free: FnFree = *lib
                .get(b"mpv_free\0")
                .map_err(|_| MpvError::Symbol("mpv_free".into()))?;
            let fn_command: FnCommand = *lib
                .get(b"mpv_command\0")
                .map_err(|_| MpvError::Symbol("mpv_command".into()))?;

            let raw_ver = api_fn();
            let api_version = format!("{}.{}", raw_ver >> 16, raw_ver & 0xffff);
            let ctx = create_fn();
            if ctx.is_null() {
                return Err(MpvError::CreateFailed);
            }

            let runtime = Self {
                lib,
                ctx,
                dll_path: path,
                api_version,
                fn_set_opt,
                fn_set_prop_str,
                fn_set_prop,
                fn_get_prop_str,
                fn_free,
                fn_command,
                fn_destroy,
            };

            for (k, v) in [
                ("keep-open", "yes"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("cache", "yes"),
                ("demuxer-max-bytes", "64MiB"),
                ("demuxer-max-back-bytes", "16MiB"),
                ("demuxer-readahead-secs", "15"),
                ("network-timeout", "15"),
            ] {
                if let Err(e) = runtime.set_option(k, v) {
                    eprintln!("[peek-mpv] optional option {k}={v} ignored: {e}");
                }
            }
            runtime.configure_debug_log();
            runtime.set_option("vo", "libmpv")?;
            let _ = runtime.set_option("ao", "wasapi");
            let _ = runtime.set_option("hwdec", "auto-copy");

            let code = init_fn(runtime.ctx);
            if code < 0 {
                return Err(MpvError::Api(code));
            }
            Ok(runtime)
        }
    }

    pub(crate) fn raw_ctx(&self) -> *mut c_void {
        self.ctx
    }

    pub(crate) fn raw_lib(&self) -> &Library {
        &self.lib
    }

    fn configure_debug_log(&self) {
        if std::env::var("PEEK_MPV_LOG").as_deref() != Ok("1") {
            return;
        }
        if let Some(dir) = peek_storage::data_dir() {
            let log_dir = dir.join("logs");
            let _ = fs::create_dir_all(&log_dir);
            let log_file = log_dir.join("mpv_runtime.log");
            let _ = self.set_option("log-file", &log_file.display().to_string());
            let _ = self.set_option("msg-level", "cplayer=info,vo=v,ffmpeg=warn");
        }
    }

    pub fn set_option(&self, key: &str, value: &str) -> Result<(), MpvError> {
        let k = CString::new(key).map_err(|e| MpvError::Load(e.to_string()))?;
        let v = CString::new(value).map_err(|e| MpvError::Load(e.to_string()))?;
        let code = unsafe { (self.fn_set_opt)(self.ctx, k.as_ptr(), v.as_ptr()) };
        if code < 0 { Err(MpvError::Api(code)) } else { Ok(()) }
    }

    pub fn set_property_str(&self, key: &str, value: &str) -> Result<(), MpvError> {
        let k = CString::new(key).map_err(|e| MpvError::Load(e.to_string()))?;
        let v = CString::new(value).map_err(|e| MpvError::Load(e.to_string()))?;
        let code = unsafe { (self.fn_set_prop_str)(self.ctx, k.as_ptr(), v.as_ptr()) };
        if code < 0 { Err(MpvError::Api(code)) } else { Ok(()) }
    }

    pub fn set_property_f64(&self, key: &str, value: f64) -> Result<(), MpvError> {
        let k = CString::new(key).map_err(|e| MpvError::Load(e.to_string()))?;
        let code = unsafe {
            (self.fn_set_prop)(
                self.ctx,
                k.as_ptr(),
                MPV_FORMAT_DOUBLE,
                &value as *const f64 as *const c_void,
            )
        };
        if code < 0 { Err(MpvError::Api(code)) } else { Ok(()) }
    }

    pub fn set_property_bool(&self, key: &str, value: bool) -> Result<(), MpvError> {
        let k = CString::new(key).map_err(|e| MpvError::Load(e.to_string()))?;
        let flag: c_int = if value { 1 } else { 0 };
        let code = unsafe {
            (self.fn_set_prop)(
                self.ctx,
                k.as_ptr(),
                MPV_FORMAT_FLAG,
                &flag as *const c_int as *const c_void,
            )
        };
        if code < 0 { Err(MpvError::Api(code)) } else { Ok(()) }
    }

    pub fn get_property_str(&self, key: &str) -> Option<String> {
        let k = CString::new(key).ok()?;
        let ptr = unsafe { (self.fn_get_prop_str)(self.ctx, k.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { (self.fn_free)(ptr as *mut c_void) };
        Some(s)
    }

    pub fn set_hwdec(&self, mode: HardwareDecodingMode) -> Result<(), MpvError> {
        let val = match self.get_property_str("current-vo").as_deref() {
            Some("libmpv") => match mode {
                HardwareDecodingMode::Automatic => "auto-copy",
                HardwareDecodingMode::Software => "no",
            },
            _ => mode.mpv_value(),
        };
        self.set_property_str("hwdec", val)
    }

    fn set_http_headers(&self, headers: &[(String, String)]) -> Result<(), MpvError> {
        // A node array keeps comma-bearing values (e.g. Accept) in one header
        // and replaces the previous file's headers even when the list is empty.
        let strings: Vec<CString> = headers.iter()
            .map(|(name, value)| CString::new(format!("{name}: {value}")))
            .collect::<Result<_, _>>()
            .map_err(|_| MpvError::Load("invalid HTTP header".into()))?;
        let values: Vec<_> = strings.iter().map(|value| MpvNode {
            value: MpvNodeValue { string: value.as_ptr() },
            format: MPV_FORMAT_STRING,
        }).collect();
        let list = MpvNodeList {
            num: values.len() as c_int,
            values: values.as_ptr(),
            keys: std::ptr::null(),
        };
        let node = MpvNode {
            value: MpvNodeValue { list: &list },
            format: MPV_FORMAT_NODE_ARRAY,
        };
        // mpv_set_property copies the node synchronously.
        let code = unsafe {
            (self.fn_set_prop)(
                self.ctx,
                c"http-header-fields".as_ptr(),
                MPV_FORMAT_NODE,
                (&node as *const MpvNode).cast(),
            )
        };
        if code < 0 { Err(MpvError::Api(code)) } else { Ok(()) }
    }

    pub fn open_plan(&self, plan: &PlaybackPlan) -> Result<(), MpvError> {
        self.set_hwdec(plan.hwdec)?;
        self.set_http_headers(&plan.http_headers)?;
        let is_http = plan.is_remote
            || plan.stream_url.starts_with("http://")
            || plan.stream_url.starts_with("https://");
        let lavf_opts = if is_http {
            "reconnect=1,reconnect_streamed=1,reconnect_delay_max=2"
        } else {
            ""
        };
        if let Err(e) = self.set_property_str("stream-lavf-o", lavf_opts) {
            eprintln!("[peek-mpv] optional property stream-lavf-o ignored: {e}");
        }
        if plan.start_position_ms > 0 {
            let sec = plan.start_position_ms as f64 / 1000.0;
            self.set_property_str("start", &format!("{sec:.2}"))?;
        } else {
            let _ = self.set_property_str("start", "none");
        }
        self.command(&["loadfile", &plan.stream_url, "replace"])?;
        self.set_paused(false)?;

        let cur_vo = self.get_property_str("current-vo").unwrap_or_default();
        append_diagnostic_log(
            &format!(
                "open_plan method={:?} remote={} hwdec={:?} start_ms={} vo={} hwdec_cur={}",
                plan.method,
                plan.is_remote,
                plan.hwdec,
                plan.start_position_ms,
                cur_vo,
                self.get_property_str("hwdec-current").unwrap_or_default()
            ),
            &[],
        );
        Ok(())
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), MpvError> {
        self.set_property_bool("pause", paused)
    }

    pub fn seek_relative_sec(&self, delta_sec: f64) -> Result<(), MpvError> {
        self.command(&["seek", &format!("{delta_sec:.2}"), "relative"])
    }

    pub fn seek_absolute_ms(&self, ms: u64) -> Result<(), MpvError> {
        let sec = ms as f64 / 1000.0;
        self.command(&["seek", &format!("{sec:.2}"), "absolute"])
    }

    pub fn set_volume(&self, volume_0_100: f64) -> Result<(), MpvError> {
        self.set_property_f64("volume", volume_0_100.clamp(0.0, 100.0))
    }

    pub fn set_speed(&self, speed: f64) -> Result<(), MpvError> {
        self.set_property_f64("speed", speed.clamp(0.25, 4.0))
    }

    pub fn stop(&self) -> Result<(), MpvError> {
        self.command(&["stop"])
    }

    pub fn position_ms(&self) -> u64 {
        self.get_property_str("time-pos")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|sec| (sec * 1000.0).max(0.0) as u64)
            .unwrap_or(0)
    }

    pub fn duration_ms(&self) -> u64 {
        self.get_property_str("duration")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|sec| (sec * 1000.0).max(0.0) as u64)
            .unwrap_or(0)
    }

    pub fn is_paused(&self) -> bool {
        self.get_property_str("pause").as_deref() == Some("yes")
    }

    pub fn read_tracks(&self) -> Vec<TrackInfo> {
        self.get_property_str("track-list")
            .map(|raw| parse_track_list_json(&raw))
            .unwrap_or_default()
    }

    pub fn read_chapters(&self) -> Vec<ChapterInfo> {
        self.get_property_str("chapter-list")
            .map(|raw| parse_chapter_list_json(&raw))
            .unwrap_or_default()
    }

    /// Absolute playback position (ms) up to which the demuxer has buffered data.
    ///
    /// `demuxer-cache-time` is the end of the cached range for file-like streams; live / HLS
    /// streams only expose `demuxer-cache-duration` (seconds cached ahead), which is applied on
    /// top of the current position instead.
    pub fn buffered_ms(&self) -> u64 {
        if let Some(t) = self
            .get_property_str("demuxer-cache-time")
            .and_then(|s| s.parse::<f64>().ok())
        {
            if t > 0.0 {
                return (t * 1000.0) as u64;
            }
        }
        let ahead = self
            .get_property_str("demuxer-cache-duration")
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        self.position_ms() + (ahead.max(0.0) * 1000.0) as u64
    }

    pub fn set_audio_track(&self, id: i64) -> Result<(), MpvError> {
        self.set_property_str("aid", &id.to_string())
    }

    pub fn set_subtitle_track(&self, id: Option<i64>) -> Result<(), MpvError> {
        match id {
            Some(n) => self.set_property_str("sid", &n.to_string()),
            None => self.set_property_str("sid", "no"),
        }
    }

    pub fn get_property_i64(&self, key: &str) -> Option<i64> {
        self.get_property_str(key).and_then(|s| s.parse::<i64>().ok())
    }

    pub fn read_safe_diagnostics(&self) -> SafeDiagnostics {
        SafeDiagnostics {
            video_codec: self.get_property_str("video-codec").unwrap_or_default(),
            audio_codec: self.get_property_str("audio-codec-name").unwrap_or_default(),
            hwdec_current: self.get_property_str("hwdec-current").unwrap_or_default(),
            width: self
                .get_property_str("width")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            height: self
                .get_property_str("height")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            fps: self
                .get_property_str("container-fps")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0),
            dropped_frames: self
                .get_property_str("frame-drop-count")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            cache_sec: self
                .get_property_str("demuxer-cache-duration")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0),
        }
    }

    fn command(&self, args: &[&str]) -> Result<(), MpvError> {
        let c_args: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a).map_err(|e| MpvError::Load(e.to_string())))
            .collect::<Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let code = unsafe { (self.fn_command)(self.ctx, ptrs.as_ptr()) };
        if code < 0 { Err(MpvError::Api(code)) } else { Ok(()) }
    }
}

impl Drop for MpvRuntime {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { (self.fn_destroy)(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
        let _ = &self.lib;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_track_list_json() {
        let raw = r#"[
            {"id":1,"type":"video","codec":"hevc","selected":true},
            {"id":2,"type":"audio","lang":"jpn","title":"Japanese 5.1","codec":"eac3","selected":true},
            {"id":3,"type":"sub","lang":"chi","title":"简体中文","codec":"ass","selected":false}
        ]"#;
        let tracks = parse_track_list_json(raw);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[1].kind, "audio");
        assert_eq!(tracks[1].lang, "jpn");
        assert!(tracks[1].selected);
        assert_eq!(tracks[2].kind, "sub");
        assert_eq!(tracks[2].title, "简体中文");
        assert!(!tracks[2].selected);
    }

    #[test]
    fn parses_mpv_chapter_list_json() {
        let raw = r#"[
            {"title":"Intro","time":0.0},
            {"title":"","time":125.5},
            {"title":"Credits","time":5120.25}
        ]"#;
        let chapters = parse_chapter_list_json(raw);
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].title, "Intro");
        assert!((chapters[1].start_sec - 125.5).abs() < 1e-9);
        assert_eq!(chapters[1].title, "");
        assert!((chapters[2].start_sec - 5120.25).abs() < 1e-9);
        assert!(parse_chapter_list_json("not json").is_empty());
        assert!(parse_chapter_list_json(r#"[{"title":"no time"}]"#).is_empty());
    }

    #[test]
    fn redacts_tokens_and_auth_headers() {
        let raw = "err https://nas/stream?api_key=SECRET123&static=true X-Emby-Token: ABC999 raw=MYTOK";
        let clean = redact_sensitive(raw, &["MYTOK"]);
        assert!(!clean.contains("SECRET123"));
        assert!(!clean.contains("ABC999"));
        assert!(!clean.contains("MYTOK"));
        assert!(clean.contains("[REDACTED]"));
    }

    /// Real `libmpv-2.dll` headless init & property round-trip (NO media loaded, NO playback!).
    #[test]
    fn headless_libmpv_lifecycle_and_properties() {
        if locate_libmpv().is_none() {
            return;
        }
        let mpv = MpvRuntime::new(None, None, true).expect("init headless libmpv");
        assert!(mpv.api_version.starts_with("2."));
        mpv.set_hwdec(HardwareDecodingMode::Automatic).unwrap();
        mpv.set_volume(65.0).unwrap();
        mpv.set_speed(1.5).unwrap();
        assert_eq!(mpv.get_property_str("hwdec").as_deref(), Some("auto-safe"));
        let vol: f64 = mpv.get_property_str("volume").unwrap().parse().unwrap();
        assert!((vol - 65.0).abs() < 0.5);
        let spd: f64 = mpv.get_property_str("speed").unwrap().parse().unwrap();
        assert!((spd - 1.5).abs() < 0.01);
        let diag = mpv.read_safe_diagnostics();
        assert_eq!(diag.width, 0);
        mpv.set_http_headers(&[
            ("Referer".into(), "https://media.example.test/".into()),
            ("Accept".into(), "video/mp4, video/webm".into()),
        ]).unwrap();
        let headers = mpv.get_property_str("http-header-fields").unwrap();
        assert!(headers.contains("Referer: https://media.example.test/"));
        assert!(headers.contains("video/webm"));
        mpv.set_http_headers(&[]).unwrap();
        assert!(mpv.get_property_str("http-header-fields").unwrap_or_default().is_empty());
    }
}
