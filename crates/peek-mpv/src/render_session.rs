//! Dedicated `libmpv` Render API session (`vo=libmpv`) exporting video frames
//! into a double-buffered GPU texture mailbox (`wgpu` Vulkan / DX12 zero-copy)
//! with an explicit, observable `TransportMode::SoftwareUpload` fallback.
//!
//! Empirically verified on GTX 1660 + bundled `libmpv-2.dll` (`mpv v0.36.0`, API `2.1`):
//! - Primary (`GpuInteropD3d11`): `WGL_NV_DX_interop2` local D3D11 texture -> pure GPU
//!   `CopyResource` -> double-buffered NT shared handles (`0` CPU bytes/frame, ~0.7ms).
//! - Fallback (`SoftwareUpload`): `MPV_RENDER_API_TYPE_SW` RGBA buffer (never silent;
//!   reported directly via `TransportMode` and player diagnostics).

use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use peek_domain::PlaybackPlan;
use windows::core::{w, Interface, PCSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
    D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    IDXGIKeyedMutex, IDXGIResource1, DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE,
};
use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
use windows::Win32::Graphics::OpenGL::{
    glClear, glClearColor, glFinish, glGenTextures, wglCreateContext, wglDeleteContext,
    wglGetProcAddress, wglMakeCurrent, ChoosePixelFormat, SetPixelFormat, GL_COLOR_BUFFER_BIT,
    GL_TEXTURE_2D, HGLRC, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_MAIN_PLANE, PFD_SUPPORT_OPENGL,
    PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};

use crate::{MpvError, MpvRuntime, TrackInfo};

const DEFAULT_W: u32 = 1280;
const DEFAULT_H: u32 = 720;
const MAX_DIM: u32 = 3840;

// Shared-handle values and frame numbers can repeat after destroying a session.
static NEXT_FRAME_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_frame_generation() -> u64 {
    NEXT_FRAME_GENERATION.fetch_add(1, Ordering::Relaxed)
}

const WGL_ACCESS_READ_WRITE_NV: u32 = 0x0001;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_SCISSOR_TEST: u32 = 0x0C11;

const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;
const MPV_RENDER_UPDATE_FRAME: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportMode {
    GpuInteropD3d11,
    SoftwareUpload,
}

impl TransportMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::GpuInteropD3d11 => "interop-d3d11",
            Self::SoftwareUpload => "sw-upload",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FrameSnapshot {
    pub mode: TransportMode,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub frame_seq: u64,
    /// True only after a decoded video frame or explicit offline test pattern was rendered.
    pub has_video_frame: bool,
    /// Double-buffered D3D11 shared NT handles (valid when `mode == GpuInteropD3d11`).
    pub nt_handles: [isize; 2],
    /// Index (`0` or `1`) of the most recently completed GPU buffer.
    pub front_idx: usize,
    /// Software RGBA pixels (populated ONLY when `mode == SoftwareUpload`).
    pub sw_rgba: Option<Arc<Vec<u8>>>,
    /// Optional human-readable reason if fallback was triggered.
    pub fallback_reason: Option<String>,
}

impl Default for FrameSnapshot {
    fn default() -> Self {
        Self {
            mode: TransportMode::GpuInteropD3d11,
            width: 0,
            height: 0,
            generation: 0,
            frame_seq: 0,
            has_video_frame: false,
            nt_handles: [0, 0],
            front_idx: 0,
            sw_rgba: None,
            fallback_reason: None,
        }
    }
}

#[derive(Clone, Default)]
pub struct FrameMailbox {
    inner: Arc<Mutex<FrameSnapshot>>,
}

impl FrameMailbox {
    pub fn snapshot(&self) -> FrameSnapshot {
        self.inner.lock().unwrap().clone()
    }

    pub fn update(&self, f: impl FnOnce(&mut FrameSnapshot)) {
        let mut guard = self.inner.lock().unwrap();
        f(&mut guard);
    }
}

struct WakeState {
    mutex: Mutex<bool>,
    cv: Condvar,
    shutdown: AtomicBool,
    test_pattern_req: AtomicBool,
    stop_clear_req: AtomicBool,
}

impl WakeState {
    fn new() -> Self {
        Self {
            mutex: Mutex::new(false),
            cv: Condvar::new(),
            shutdown: AtomicBool::new(false),
            test_pattern_req: AtomicBool::new(false),
            stop_clear_req: AtomicBool::new(false),
        }
    }

    fn signal(&self) {
        if let Ok(mut pending) = self.mutex.lock() {
            *pending = true;
            self.cv.notify_one();
        }
    }
}

// Raw function signatures
type FnWglDxOpenDeviceNV = unsafe extern "system" fn(*mut c_void) -> HANDLE;
type FnWglDxCloseDeviceNV = unsafe extern "system" fn(HANDLE) -> i32;
type FnWglDxRegisterObjectNV =
    unsafe extern "system" fn(HANDLE, *mut c_void, u32, u32, u32) -> HANDLE;
type FnWglDxUnregisterObjectNV = unsafe extern "system" fn(HANDLE, HANDLE) -> i32;
type FnWglDxLockObjectsNV = unsafe extern "system" fn(HANDLE, i32, *mut HANDLE) -> i32;
type FnWglDxUnlockObjectsNV = unsafe extern "system" fn(HANDLE, i32, *mut HANDLE) -> i32;

type FnGlGenFramebuffers = unsafe extern "system" fn(i32, *mut u32);
type FnGlBindFramebuffer = unsafe extern "system" fn(u32, u32);
type FnGlFramebufferTexture2D = unsafe extern "system" fn(u32, u32, u32, u32, i32);
type FnGlCheckFramebufferStatus = unsafe extern "system" fn(u32) -> u32;
type FnGlViewport = unsafe extern "system" fn(i32, i32, i32, i32);
type FnGlScissor = unsafe extern "system" fn(i32, i32, i32, i32);
type FnGlEnable = unsafe extern "system" fn(u32);
type FnGlDisable = unsafe extern "system" fn(u32);
type FnGlDeleteFramebuffers = unsafe extern "system" fn(i32, *const u32);
type FnGlDeleteTextures = unsafe extern "system" fn(i32, *const u32);

type FnMpvRenderCreate =
    unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *const MpvRenderParam) -> c_int;
type FnMpvRenderFree = unsafe extern "C" fn(*mut c_void);
type FnMpvRenderRender = unsafe extern "C" fn(*mut c_void, *const MpvRenderParam) -> c_int;
type FnMpvRenderUpdate = unsafe extern "C" fn(*mut c_void) -> u64;
type FnMpvRenderSetCb =
    unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void);

#[repr(C)]
struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
    extra_exts: *const c_char,
}

#[repr(C)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

unsafe extern "C" fn mpv_get_proc_addr(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe {
        if let Some(p) = wglGetProcAddress(PCSTR(name as *const u8)) {
            let raw = p as *mut c_void;
            if raw as usize > 3 && raw as isize != -1 {
                return raw;
            }
        }
        if let Ok(m) = GetModuleHandleW(w!("opengl32.dll")) {
            if let Some(p) = GetProcAddress(m, PCSTR(name as *const u8)) {
                return p as *mut c_void;
            }
        }
        ptr::null_mut()
    }
}

unsafe extern "C" fn mpv_update_callback(ctx: *mut c_void) {
    if !ctx.is_null() {
        let wake = unsafe { &*(ctx as *const WakeState) };
        wake.signal();
    }
}

fn load_gl_proc<T>(name: &str) -> Option<T> {
    let c = CString::new(name).ok()?;
    unsafe {
        if let Some(p) = wglGetProcAddress(PCSTR(c.as_ptr() as *const u8)) {
            let raw = p as usize;
            if raw > 3 && raw != usize::MAX {
                return Some(std::mem::transmute_copy(&p));
            }
        }
        let m = GetModuleHandleW(w!("opengl32.dll")).ok()?;
        let p = GetProcAddress(m, PCSTR(c.as_ptr() as *const u8))?;
        Some(std::mem::transmute_copy(&p))
    }
}

struct GlContext {
    hwnd: HWND,
    hdc: HDC,
    hglrc: HGLRC,
}

impl GlContext {
    fn create() -> Result<Self, String> {
        unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("PEeK Render GL"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                16,
                16,
                None,
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("CreateWindowExW: {e}"))?;
            let hdc = GetDC(hwnd);
            if hdc.0.is_null() {
                let _ = DestroyWindow(hwnd);
                return Err("GetDC failed".into());
            }
            let pfd = PIXELFORMATDESCRIPTOR {
                nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                iPixelType: PFD_TYPE_RGBA,
                cColorBits: 32,
                cAlphaBits: 8,
                iLayerType: PFD_MAIN_PLANE.0 as u8,
                ..Default::default()
            };
            let pf = ChoosePixelFormat(hdc, &pfd);
            if pf == 0 {
                let _ = ReleaseDC(hwnd, hdc);
                let _ = DestroyWindow(hwnd);
                return Err("ChoosePixelFormat failed".into());
            }
            SetPixelFormat(hdc, pf, &pfd).map_err(|e| format!("SetPixelFormat: {e}"))?;
            let hglrc = wglCreateContext(hdc).map_err(|e| format!("wglCreateContext: {e}"))?;
            wglMakeCurrent(hdc, hglrc).map_err(|e| format!("wglMakeCurrent: {e}"))?;
            Ok(Self { hwnd, hdc, hglrc })
        }
    }
}

impl Drop for GlContext {
    fn drop(&mut self) {
        unsafe {
            let _ = wglMakeCurrent(HDC(ptr::null_mut()), HGLRC(ptr::null_mut()));
            let _ = wglDeleteContext(self.hglrc);
            let _ = ReleaseDC(self.hwnd, self.hdc);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

struct GlProcs {
    dx_open: FnWglDxOpenDeviceNV,
    dx_close: FnWglDxCloseDeviceNV,
    dx_reg: FnWglDxRegisterObjectNV,
    dx_unreg: FnWglDxUnregisterObjectNV,
    dx_lock: FnWglDxLockObjectsNV,
    dx_unlock: FnWglDxUnlockObjectsNV,
    gen_fbo: FnGlGenFramebuffers,
    bind_fbo: FnGlBindFramebuffer,
    fbo_tex: FnGlFramebufferTexture2D,
    check_fbo: FnGlCheckFramebufferStatus,
    viewport: FnGlViewport,
    scissor: FnGlScissor,
    enable: FnGlEnable,
    disable: FnGlDisable,
    del_fbo: FnGlDeleteFramebuffers,
    del_tex: FnGlDeleteTextures,
}

impl GlProcs {
    fn load() -> Result<Self, String> {
        Ok(Self {
            dx_open: load_gl_proc("wglDXOpenDeviceNV").ok_or("missing wglDXOpenDeviceNV")?,
            dx_close: load_gl_proc("wglDXCloseDeviceNV").ok_or("missing wglDXCloseDeviceNV")?,
            dx_reg: load_gl_proc("wglDXRegisterObjectNV").ok_or("missing wglDXRegisterObjectNV")?,
            dx_unreg: load_gl_proc("wglDXUnregisterObjectNV")
                .ok_or("missing wglDXUnregisterObjectNV")?,
            dx_lock: load_gl_proc("wglDXLockObjectsNV").ok_or("missing wglDXLockObjectsNV")?,
            dx_unlock: load_gl_proc("wglDXUnlockObjectsNV")
                .ok_or("missing wglDXUnlockObjectsNV")?,
            gen_fbo: load_gl_proc("glGenFramebuffers").ok_or("missing glGenFramebuffers")?,
            bind_fbo: load_gl_proc("glBindFramebuffer").ok_or("missing glBindFramebuffer")?,
            fbo_tex: load_gl_proc("glFramebufferTexture2D")
                .ok_or("missing glFramebufferTexture2D")?,
            check_fbo: load_gl_proc("glCheckFramebufferStatus")
                .ok_or("missing glCheckFramebufferStatus")?,
            viewport: load_gl_proc("glViewport").ok_or("missing glViewport")?,
            scissor: load_gl_proc("glScissor").ok_or("missing glScissor")?,
            enable: load_gl_proc("glEnable").ok_or("missing glEnable")?,
            disable: load_gl_proc("glDisable").ok_or("missing glDisable")?,
            del_fbo: load_gl_proc("glDeleteFramebuffers").ok_or("missing glDeleteFramebuffers")?,
            del_tex: load_gl_proc("glDeleteTextures").ok_or("missing glDeleteTextures")?,
        })
    }
}

struct GpuSurfacePair {
    width: u32,
    height: u32,
    local_tex: ID3D11Texture2D,
    shared_tex: [ID3D11Texture2D; 2],
    keyed_mutex: [Option<IDXGIKeyedMutex>; 2],
    nt_handles: [HANDLE; 2],
    gl_tex: u32,
    gl_fbo: u32,
    obj_handle: HANDLE,
}

impl GpuSurfacePair {
    fn create(
        d3d_dev: &ID3D11Device,
        gl_dev: HANDLE,
        procs: &GlProcs,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let w = width.clamp(16, MAX_DIM);
        let h = height.clamp(16, MAX_DIM);
        unsafe {
            let local_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
            };
            let mut local_tex: Option<ID3D11Texture2D> = None;
            if d3d_dev
                .CreateTexture2D(&local_desc, None, Some(&mut local_tex))
                .is_err()
            {
                let mut plain = local_desc;
                plain.MiscFlags = 0;
                d3d_dev
                    .CreateTexture2D(&plain, None, Some(&mut local_tex))
                    .map_err(|e| format!("CreateTexture2D(local): {e}"))?;
            }
            let local_tex = local_tex.ok_or("local_tex null")?;

            let shared_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE
                    | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX)
                    .0 as u32,
            };
            let mut tex_a: Option<ID3D11Texture2D> = None;
            let mut tex_b: Option<ID3D11Texture2D> = None;
            d3d_dev
                .CreateTexture2D(&shared_desc, None, Some(&mut tex_a))
                .map_err(|e| format!("CreateTexture2D(shared_a): {e}"))?;
            d3d_dev
                .CreateTexture2D(&shared_desc, None, Some(&mut tex_b))
                .map_err(|e| format!("CreateTexture2D(shared_b): {e}"))?;
            let tex_a = tex_a.ok_or("shared_a null")?;
            let tex_b = tex_b.ok_or("shared_b null")?;

            let km_a = tex_a.cast::<IDXGIKeyedMutex>().ok();
            let km_b = tex_b.cast::<IDXGIKeyedMutex>().ok();
            let h_a = tex_a
                .cast::<IDXGIResource1>()
                .map_err(|e| e.to_string())?
                .CreateSharedHandle(
                    None,
                    DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                    None,
                )
                .map_err(|e| format!("CreateSharedHandle(a): {e}"))?;
            let h_b = tex_b
                .cast::<IDXGIResource1>()
                .map_err(|e| e.to_string())?
                .CreateSharedHandle(
                    None,
                    DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                    None,
                )
                .map_err(|e| format!("CreateSharedHandle(b): {e}"))?;

            let mut gl_tex = 0u32;
            let mut gl_fbo = 0u32;
            glGenTextures(1, &mut gl_tex);
            let obj_handle = (procs.dx_reg)(
                gl_dev,
                local_tex.as_raw(),
                gl_tex,
                GL_TEXTURE_2D,
                WGL_ACCESS_READ_WRITE_NV,
            );
            if obj_handle.0.is_null() {
                let _ = CloseHandle(h_a);
                let _ = CloseHandle(h_b);
                return Err("wglDXRegisterObjectNV returned null".into());
            }

            let mut h_lock = obj_handle;
            (procs.dx_lock)(gl_dev, 1, &mut h_lock);
            (procs.gen_fbo)(1, &mut gl_fbo);
            (procs.bind_fbo)(GL_FRAMEBUFFER, gl_fbo);
            (procs.fbo_tex)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, gl_tex, 0);
            let status = (procs.check_fbo)(GL_FRAMEBUFFER);
            (procs.bind_fbo)(GL_FRAMEBUFFER, 0);
            (procs.dx_unlock)(gl_dev, 1, &mut h_lock);
            if status != 0x8CD5 {
                (procs.del_fbo)(1, &gl_fbo);
                let _ = (procs.dx_unreg)(gl_dev, obj_handle);
                let _ = CloseHandle(h_a);
                let _ = CloseHandle(h_b);
                return Err(format!("GL FBO incomplete: 0x{status:x}"));
            }

            Ok(Self {
                width: w,
                height: h,
                local_tex,
                shared_tex: [tex_a, tex_b],
                keyed_mutex: [km_a, km_b],
                nt_handles: [h_a, h_b],
                gl_tex,
                gl_fbo,
                obj_handle,
            })
        }
    }

    fn destroy(self, gl_dev: HANDLE, procs: &GlProcs) {
        unsafe {
            if self.gl_fbo != 0 {
                (procs.del_fbo)(1, &self.gl_fbo);
            }
            if !self.obj_handle.0.is_null() {
                let _ = (procs.dx_unreg)(gl_dev, self.obj_handle);
            }
            if self.gl_tex != 0 {
                (procs.del_tex)(1, &self.gl_tex);
            }
            let _ = CloseHandle(self.nt_handles[0]);
            let _ = CloseHandle(self.nt_handles[1]);
        }
    }
}

pub struct MpvRenderSession {
    runtime: Arc<MpvRuntime>,
    mailbox: FrameMailbox,
    wake: Arc<WakeState>,
    mode: TransportMode,
    fallback_reason: Option<String>,
    thread: Option<JoinHandle<()>>,
}

impl MpvRenderSession {
    pub fn new(dll_path: Option<&Path>) -> Result<Self, MpvError> {
        Self::new_with_size(dll_path, None)
    }

    pub fn new_with_size(
        dll_path: Option<&Path>,
        initial_size: Option<(u32, u32)>,
    ) -> Result<Self, MpvError> {
        let init_size = match initial_size {
            Some((w, h)) if w >= 16 && h >= 16 => (w.clamp(16, MAX_DIM), h.clamp(16, MAX_DIM)),
            _ => (DEFAULT_W, DEFAULT_H),
        };
        let runtime = Arc::new(MpvRuntime::new_for_render_api(dll_path)?);
        let mailbox = FrameMailbox::default();
        let wake = Arc::new(WakeState::new());

        let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(TransportMode, Option<String>), String>>();
        let rt_clone = Arc::clone(&runtime);
        let mb_clone = mailbox.clone();
        let wake_clone = Arc::clone(&wake);

        let thread = thread::Builder::new()
            .name("peek-mpv-render".into())
            .spawn(move || render_thread_main(rt_clone, mb_clone, wake_clone, init_size, init_tx))
            .map_err(|e| MpvError::Load(format!("spawn render thread: {e}")))?;

        let (mode, fallback_reason) = init_rx
            .recv()
            .map_err(|_| MpvError::Load("render thread exited during init".into()))?
            .map_err(MpvError::Load)?;

        Ok(Self {
            runtime,
            mailbox,
            wake,
            mode,
            fallback_reason,
            thread: Some(thread),
        })
    }

    pub fn transport_mode(&self) -> TransportMode {
        self.mode
    }

    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }

    pub fn mailbox(&self) -> FrameMailbox {
        self.mailbox.clone()
    }

    pub fn runtime(&self) -> &MpvRuntime {
        &self.runtime
    }

    /// Renders an offline SMPTE-style color bar frame (NO media playback!) for UI/HUD QA.
    pub fn render_test_pattern(&self) {
        self.wake.test_pattern_req.store(true, Ordering::Release);
        self.wake.signal();
    }

    pub fn open_plan(&self, plan: &PlaybackPlan) -> Result<(), MpvError> {
        self.runtime.open_plan(plan)
    }

    pub fn stop_and_clear(&self) -> Result<(), MpvError> {
        let r = self.runtime.stop();
        self.wake.stop_clear_req.store(true, Ordering::Release);
        self.wake.signal();
        r
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), MpvError> {
        self.runtime.set_paused(paused)
    }

    pub fn seek_relative_sec(&self, delta_sec: f64) -> Result<(), MpvError> {
        self.runtime.seek_relative_sec(delta_sec)
    }

    pub fn seek_absolute_ms(&self, ms: u64) -> Result<(), MpvError> {
        self.runtime.seek_absolute_ms(ms)
    }

    pub fn set_volume(&self, v: f64) -> Result<(), MpvError> {
        self.runtime.set_volume(v)
    }

    pub fn set_speed(&self, s: f64) -> Result<(), MpvError> {
        self.runtime.set_speed(s)
    }

    pub fn position_ms(&self) -> u64 {
        self.runtime.position_ms()
    }

    pub fn duration_ms(&self) -> u64 {
        self.runtime.duration_ms()
    }

    pub fn is_paused(&self) -> bool {
        self.runtime.is_paused()
    }

    pub fn read_tracks(&self) -> Vec<TrackInfo> {
        self.runtime.read_tracks()
    }

    pub fn set_audio_track(&self, id: i64) -> Result<(), MpvError> {
        self.runtime.set_audio_track(id)
    }

    pub fn set_subtitle_track(&self, id: Option<i64>) -> Result<(), MpvError> {
        self.runtime.set_subtitle_track(id)
    }

    pub fn api_version(&self) -> &str {
        &self.runtime.api_version
    }
}

impl Drop for MpvRenderSession {
    fn drop(&mut self) {
        self.wake.shutdown.store(true, Ordering::Release);
        self.wake.signal();
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        self.mailbox.update(|frame| *frame = FrameSnapshot::default());
        // `self.runtime` drops AFTER `mpv_render_context_free` finishes on the render thread.
    }
}

fn render_thread_main(
    runtime: Arc<MpvRuntime>,
    mailbox: FrameMailbox,
    wake: Arc<WakeState>,
    init_size: (u32, u32),
    init_tx: std::sync::mpsc::Sender<Result<(TransportMode, Option<String>), String>>,
) {
    let lib = runtime.raw_lib();
    let (rc_create, rc_free, rc_render, rc_update, rc_set_cb): (
        FnMpvRenderCreate,
        FnMpvRenderFree,
        FnMpvRenderRender,
        FnMpvRenderUpdate,
        FnMpvRenderSetCb,
    ) = unsafe {
        let Ok(a) = lib.get(b"mpv_render_context_create\0") else {
            let _ = init_tx.send(Err("missing mpv_render_context_create".into()));
            return;
        };
        let Ok(b) = lib.get(b"mpv_render_context_free\0") else {
            let _ = init_tx.send(Err("missing mpv_render_context_free".into()));
            return;
        };
        let Ok(c) = lib.get(b"mpv_render_context_render\0") else {
            let _ = init_tx.send(Err("missing mpv_render_context_render".into()));
            return;
        };
        let Ok(d) = lib.get(b"mpv_render_context_update\0") else {
            let _ = init_tx.send(Err("missing mpv_render_context_update".into()));
            return;
        };
        let Ok(e) = lib.get(b"mpv_render_context_set_update_callback\0") else {
            let _ = init_tx.send(Err("missing mpv_render_context_set_update_callback".into()));
            return;
        };
        (*a, *b, *c, *d, *e)
    };

    // Attempt primary zero-copy GPU interop path first.
    let gpu_attempt = try_init_gpu_interop(runtime.raw_ctx(), rc_create, init_size);
    match gpu_attempt {
        Ok((gl_ctx, d3d_dev, d3d_ctx, gl_dev, procs, surface, rctx)) => {
            unsafe {
                rc_set_cb(
                    rctx,
                    Some(mpv_update_callback),
                    Arc::as_ptr(&wake) as *mut c_void,
                );
            }
            let mut generation = next_frame_generation();
            let mut frame_seq = 0u64;
            let mut front_idx = 0usize;
            mailbox.update(|s| {
                s.mode = TransportMode::GpuInteropD3d11;
                s.width = surface.width;
                s.height = surface.height;
                s.generation = generation;
                s.frame_seq = frame_seq;
                s.nt_handles = [surface.nt_handles[0].0 as isize, surface.nt_handles[1].0 as isize];
                s.front_idx = front_idx;
                s.sw_rgba = None;
                s.fallback_reason = None;
            });
            let _ = init_tx.send(Ok((TransportMode::GpuInteropD3d11, None)));

            let mut cur_surface = Some(surface);
            loop {
                {
                    let mut pending = wake.mutex.lock().unwrap();
                    while !*pending
                        && !wake.shutdown.load(Ordering::Acquire)
                        && !wake.test_pattern_req.load(Ordering::Acquire)
                        && !wake.stop_clear_req.load(Ordering::Acquire)
                    {
                        let (g, _) = wake
                            .cv
                            .wait_timeout(pending, Duration::from_millis(50))
                            .unwrap();
                        pending = g;
                        if !*pending {
                            break;
                        }
                    }
                    *pending = false;
                }
                if wake.shutdown.load(Ordering::Acquire) {
                    break;
                }

                // Clear surface to cinema midnight black on stop.
                if wake.stop_clear_req.swap(false, Ordering::AcqRel) {
                    if let Some(surf) = &cur_surface {
                        let back = 1 - front_idx;
                        unsafe {
                            let mut h = surf.obj_handle;
                            (procs.dx_lock)(gl_dev, 1, &mut h);
                            (procs.bind_fbo)(GL_FRAMEBUFFER, surf.gl_fbo);
                            (procs.viewport)(0, 0, surf.width as i32, surf.height as i32);
                            glClearColor(0.043, 0.051, 0.071, 1.0);
                            glClear(GL_COLOR_BUFFER_BIT);
                            (procs.bind_fbo)(GL_FRAMEBUFFER, 0);
                            glFinish();
                            (procs.dx_unlock)(gl_dev, 1, &mut h);
                            copy_local_to_shared(&d3d_ctx, surf, back);
                        }
                        front_idx = back;
                        frame_seq += 1;
                        mailbox.update(|s| {
                            s.front_idx = front_idx;
                            s.frame_seq = frame_seq;
                            s.has_video_frame = false;
                        });
                    }
                    continue;
                }

                // Offline SMPTE color bars (NO media playback — for HUD refraction QA).
                if wake.test_pattern_req.swap(false, Ordering::AcqRel) {
                    if let Some(surf) = &cur_surface {
                        let back = 1 - front_idx;
                        draw_smpte_bars_gl(gl_dev, &procs, surf);
                        unsafe { copy_local_to_shared(&d3d_ctx, surf, back) };
                        front_idx = back;
                        frame_seq += 1;
                        mailbox.update(|s| {
                            s.front_idx = front_idx;
                            s.frame_seq = frame_seq;
                            s.has_video_frame = true;
                        });
                    }
                    continue;
                }

                // Dynamically match video native dimensions when available.
                let video_size = (
                    runtime.get_property_i64("video-params/w"),
                    runtime.get_property_i64("video-params/h"),
                );
                let has_video = matches!(video_size, (Some(w), Some(h)) if w > 0 && h > 0);
                if let (Some(vw), Some(vh)) = video_size {
                    let target_w = (vw.max(16) as u32).min(MAX_DIM);
                    let target_h = (vh.max(16) as u32).min(MAX_DIM);
                    if let Some(cur) = &cur_surface {
                        if target_w != cur.width || target_h != cur.height {
                            if let Ok(next_surf) =
                                GpuSurfacePair::create(&d3d_dev, gl_dev, &procs, target_w, target_h)
                            {
                                if let Some(old) = cur_surface.replace(next_surf) {
                                    old.destroy(gl_dev, &procs);
                                }
                                generation = next_frame_generation();
                                front_idx = 0;
                                let sref = cur_surface.as_ref().unwrap();
                                mailbox.update(|s| {
                                    s.width = sref.width;
                                    s.height = sref.height;
                                    s.generation = generation;
                                    s.nt_handles = [
                                        sref.nt_handles[0].0 as isize,
                                        sref.nt_handles[1].0 as isize,
                                    ];
                                    s.front_idx = front_idx;
                                    s.has_video_frame = false;
                                });
                            }
                        }
                    }
                }

                let flags = unsafe { rc_update(rctx) };
                if (flags & MPV_RENDER_UPDATE_FRAME) != 0 {
                    if let Some(surf) = &cur_surface {
                        let back = 1 - front_idx;
                        let rendered;
                        unsafe {
                            let mut h = surf.obj_handle;
                            (procs.dx_lock)(gl_dev, 1, &mut h);
                            let fbo = MpvOpenglFbo {
                                fbo: surf.gl_fbo as c_int,
                                w: surf.width as c_int,
                                h: surf.height as c_int,
                                internal_format: 0,
                            };
                            let mut flip: c_int = 0;
                            let params = [
                                MpvRenderParam {
                                    kind: MPV_RENDER_PARAM_OPENGL_FBO,
                                    data: &fbo as *const _ as *mut c_void,
                                },
                                MpvRenderParam {
                                    kind: MPV_RENDER_PARAM_FLIP_Y,
                                    data: &mut flip as *mut _ as *mut c_void,
                                },
                                MpvRenderParam {
                                    kind: 0,
                                    data: ptr::null_mut(),
                                },
                            ];
                            rendered = rc_render(rctx, params.as_ptr()) >= 0;
                            glFinish();
                            (procs.dx_unlock)(gl_dev, 1, &mut h);
                            copy_local_to_shared(&d3d_ctx, surf, back);
                        }
                        front_idx = back;
                        frame_seq += 1;
                        mailbox.update(|s| {
                            s.front_idx = front_idx;
                            s.frame_seq = frame_seq;
                            s.has_video_frame = rendered && has_video;
                        });
                    }
                }
            }

            unsafe {
                rc_set_cb(rctx, None, ptr::null_mut());
                rc_free(rctx);
                if let Some(surf) = cur_surface.take() {
                    surf.destroy(gl_dev, &procs);
                }
                let _ = (procs.dx_close)(gl_dev);
            }
            drop(gl_ctx);
        }
        Err(reason) => {
            // Explicit, observable software fallback (NEVER silent!).
            eprintln!("[peek-mpv] GPU interop unavailable ({reason}), falling back to sw-upload");
            run_sw_fallback(runtime, mailbox, wake, rc_create, rc_free, rc_render, rc_update, rc_set_cb, init_size, reason, init_tx);
        }
    }
}

unsafe fn copy_local_to_shared(ctx: &ID3D11DeviceContext, surf: &GpuSurfacePair, idx: usize) {
    unsafe {
        if let Some(km) = &surf.keyed_mutex[idx] {
            let _ = km.AcquireSync(0, 50);
        }
        ctx.CopyResource(&surf.shared_tex[idx], &surf.local_tex);
        ctx.Flush();
        if let Some(km) = &surf.keyed_mutex[idx] {
            let _ = km.ReleaseSync(0);
        }
    }
}

fn draw_smpte_bars_gl(gl_dev: HANDLE, procs: &GlProcs, surf: &GpuSurfacePair) {
    let bars: [[f32; 3]; 7] = [
        [0.88, 0.74, 0.45], // Spotlight gold
        [0.48, 0.72, 0.94], // Projector sky
        [0.20, 0.83, 0.60], // Mint
        [0.96, 0.45, 0.56], // Rose
        [0.35, 0.24, 0.62], // Cinema indigo
        [0.18, 0.24, 0.34], // Midnight slate
        [0.06, 0.08, 0.11], // Deep canvas
    ];
    let w = surf.width as i32;
    let h = surf.height as i32;
    let bw = (w / 7).max(1);
    unsafe {
        let mut h_obj = surf.obj_handle;
        (procs.dx_lock)(gl_dev, 1, &mut h_obj);
        (procs.bind_fbo)(GL_FRAMEBUFFER, surf.gl_fbo);
        (procs.viewport)(0, 0, w, h);
        (procs.enable)(GL_SCISSOR_TEST);
        for (i, c) in bars.iter().enumerate() {
            let x = i as i32 * bw;
            let cur_w = if i == 6 { w - x } else { bw };
            (procs.scissor)(x, 0, cur_w, h);
            glClearColor(c[0], c[1], c[2], 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        // Bright subtle horizontal band across lower third so glass dock refraction is unmistakable.
        // Note: D3D11 treats GL memory row 0 as top of screen, so y = h*5/7 lands behind bottom HUD.
        (procs.scissor)(0, (h * 5) / 7, w, h / 8);
        glClearColor(0.95, 0.82, 0.54, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        (procs.disable)(GL_SCISSOR_TEST);
        (procs.bind_fbo)(GL_FRAMEBUFFER, 0);
        glFinish();
        (procs.dx_unlock)(gl_dev, 1, &mut h_obj);
    }
}

fn try_init_gpu_interop(
    mpv_ctx: *mut c_void,
    rc_create: FnMpvRenderCreate,
    init_size: (u32, u32),
) -> Result<(GlContext, ID3D11Device, ID3D11DeviceContext, HANDLE, GlProcs, GpuSurfacePair, *mut c_void), String> {
    let gl_ctx = GlContext::create()?;
    let procs = GlProcs::load()?;

    let (d3d_dev, d3d_ctx) = unsafe {
        let mut dev: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE(ptr::null_mut()),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
        (dev.ok_or("d3d dev null")?, ctx.ok_or("d3d ctx null")?)
    };

    let gl_dev = unsafe { (procs.dx_open)(d3d_dev.as_raw()) };
    if gl_dev.0.is_null() {
        return Err("wglDXOpenDeviceNV failed".into());
    }

    let surface = match GpuSurfacePair::create(&d3d_dev, gl_dev, &procs, init_size.0, init_size.1) {
        Ok(s) => s,
        Err(e) => {
            unsafe {
                let _ = (procs.dx_close)(gl_dev);
            }
            return Err(e);
        }
    };

    let api_type = CString::new("opengl").unwrap();
    let gl_init = MpvOpenglInitParams {
        get_proc_address: mpv_get_proc_addr,
        get_proc_address_ctx: ptr::null_mut(),
        extra_exts: ptr::null(),
    };
    let params = [
        MpvRenderParam {
            kind: MPV_RENDER_PARAM_API_TYPE,
            data: api_type.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            kind: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
            data: &gl_init as *const _ as *mut c_void,
        },
        MpvRenderParam {
            kind: 0,
            data: ptr::null_mut(),
        },
    ];
    let mut rctx: *mut c_void = ptr::null_mut();
    let rc = unsafe { rc_create(&mut rctx, mpv_ctx, params.as_ptr()) };
    if rc < 0 || rctx.is_null() {
        surface.destroy(gl_dev, &procs);
        unsafe {
            let _ = (procs.dx_close)(gl_dev);
        }
        return Err(format!("mpv_render_context_create(opengl) failed: {rc}"));
    }

    Ok((gl_ctx, d3d_dev, d3d_ctx, gl_dev, procs, surface, rctx))
}

#[allow(clippy::too_many_arguments)]
fn run_sw_fallback(
    runtime: Arc<MpvRuntime>,
    mailbox: FrameMailbox,
    wake: Arc<WakeState>,
    rc_create: FnMpvRenderCreate,
    rc_free: FnMpvRenderFree,
    rc_render: FnMpvRenderRender,
    rc_update: FnMpvRenderUpdate,
    rc_set_cb: FnMpvRenderSetCb,
    init_size: (u32, u32),
    reason: String,
    init_tx: std::sync::mpsc::Sender<Result<(TransportMode, Option<String>), String>>,
) {
    let api_type = CString::new("sw").unwrap();
    let params = [
        MpvRenderParam {
            kind: MPV_RENDER_PARAM_API_TYPE,
            data: api_type.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            kind: 0,
            data: ptr::null_mut(),
        },
    ];
    let mut rctx: *mut c_void = ptr::null_mut();
    let rc = unsafe { rc_create(&mut rctx, runtime.raw_ctx(), params.as_ptr()) };
    if rc < 0 || rctx.is_null() {
        let _ = init_tx.send(Err(format!(
            "GPU interop failed ({reason}) and sw render context failed ({rc})"
        )));
        return;
    }

    unsafe {
        rc_set_cb(
            rctx,
            Some(mpv_update_callback),
            Arc::as_ptr(&wake) as *mut c_void,
        );
    }
    let mut w = init_size.0.clamp(16, 1920);
    let mut h = init_size.1.clamp(16, 1080);
    let mut frame_seq = 0u64;
    let mut generation = next_frame_generation();
    mailbox.update(|s| {
        s.mode = TransportMode::SoftwareUpload;
        s.width = w;
        s.height = h;
        s.generation = generation;
        s.nt_handles = [0, 0];
        s.fallback_reason = Some(reason.clone());
    });
    let _ = init_tx.send(Ok((TransportMode::SoftwareUpload, Some(reason))));

    let fmt = CString::new("rgb0").unwrap();
    loop {
        {
            let mut pending = wake.mutex.lock().unwrap();
            while !*pending
                && !wake.shutdown.load(Ordering::Acquire)
                && !wake.test_pattern_req.load(Ordering::Acquire)
                && !wake.stop_clear_req.load(Ordering::Acquire)
            {
                let (g, _) = wake
                    .cv
                    .wait_timeout(pending, Duration::from_millis(50))
                    .unwrap();
                pending = g;
                if !*pending {
                    break;
                }
            }
            *pending = false;
        }
        if wake.shutdown.load(Ordering::Acquire) {
            break;
        }
        if wake.stop_clear_req.swap(false, Ordering::AcqRel) {
            frame_seq += 1;
            mailbox.update(|s| {
                s.sw_rgba = None;
                s.frame_seq = frame_seq;
                s.has_video_frame = false;
            });
            continue;
        }
        if wake.test_pattern_req.swap(false, Ordering::AcqRel) {
            let mut buf = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    let bar = ((x * 7) / w) as u8;
                    buf[i] = 40 + bar * 30;
                    buf[i + 1] = 180 - bar * 18;
                    buf[i + 2] = 90 + bar * 20;
                    buf[i + 3] = 255;
                }
            }
            frame_seq += 1;
            mailbox.update(|s| {
                s.sw_rgba = Some(Arc::new(buf));
                s.frame_seq = frame_seq;
                s.has_video_frame = true;
            });
            continue;
        }
        let video_size = (
            runtime.get_property_i64("video-params/w"),
            runtime.get_property_i64("video-params/h"),
        );
        let has_video = matches!(video_size, (Some(w), Some(h)) if w > 0 && h > 0);
        if let (Some(vw), Some(vh)) = video_size {
            let nw = (vw.max(16) as u32).min(1920);
            let nh = (vh.max(16) as u32).min(1080);
            if nw != w || nh != h {
                w = nw;
                h = nh;
                generation = next_frame_generation();
            }
        }
        let flags = unsafe { rc_update(rctx) };
        if (flags & MPV_RENDER_UPDATE_FRAME) != 0 {
            let stride = (w * 4) as usize;
            let mut buf = vec![0u8; stride * h as usize];
            let sz: [c_int; 2] = [w as c_int, h as c_int];
            let ptr_val = buf.as_mut_ptr() as *mut c_void;
            let params = [
                MpvRenderParam {
                    kind: MPV_RENDER_PARAM_SW_SIZE,
                    data: sz.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    kind: MPV_RENDER_PARAM_SW_FORMAT,
                    data: fmt.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    kind: MPV_RENDER_PARAM_SW_STRIDE,
                    data: &stride as *const _ as *mut c_void,
                },
                MpvRenderParam {
                    kind: MPV_RENDER_PARAM_SW_POINTER,
                    data: ptr_val,
                },
                MpvRenderParam {
                    kind: 0,
                    data: ptr::null_mut(),
                },
            ];
            let rendered = unsafe { rc_render(rctx, params.as_ptr()) } >= 0;
            for px in buf.chunks_exact_mut(4) {
                px[3] = 255;
            }
            frame_seq += 1;
            mailbox.update(|s| {
                s.width = w;
                s.height = h;
                s.generation = generation;
                s.sw_rgba = Some(Arc::new(buf));
                s.frame_seq = frame_seq;
                s.has_video_frame = rendered && has_video;
            });
        }
    }
    unsafe {
        rc_set_cb(rctx, None, ptr::null_mut());
        rc_free(rctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locate_libmpv;

    /// Real bundled `libmpv-2.dll` Render API session test (NO media loaded, NO playback!).
    #[test]
    fn render_session_inits_gpu_interop_and_draws_test_pattern() {
        if locate_libmpv().is_none() {
            return;
        }
        let session = MpvRenderSession::new(None).expect("create MpvRenderSession");
        assert!(session.api_version().starts_with("2."));
        let snap0 = session.mailbox().snapshot();
        assert_eq!(snap0.mode, TransportMode::GpuInteropD3d11);
        assert_ne!(snap0.nt_handles[0], 0);
        assert_ne!(snap0.nt_handles[1], 0);
        assert!(snap0.width >= 16 && snap0.height >= 16);

        session.render_test_pattern();
        std::thread::sleep(Duration::from_millis(80));
        let snap1 = session.mailbox().snapshot();
        assert!(snap1.frame_seq > snap0.frame_seq, "test pattern frame must bump seq");
        assert!(snap1.has_video_frame);
        println!(
            "render_session_ok mode={} res={}x{} handles=[{},{}] seq={}->{}",
            snap1.mode.label(),
            snap1.width,
            snap1.height,
            snap1.nt_handles[0] != 0,
            snap1.nt_handles[1] != 0,
            snap0.frame_seq,
            snap1.frame_seq
        );
        session.stop_and_clear().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while session.mailbox().snapshot().has_video_frame && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let cleared = session.mailbox().snapshot();
        assert!(!cleared.has_video_frame, "a clear must not count as a video frame");
        assert!(cleared.frame_seq > snap1.frame_seq);
    }

    #[test]
    fn render_session_honors_initial_size_without_resize() {
        if locate_libmpv().is_none() {
            return;
        }
        let session = MpvRenderSession::new_with_size(None, Some((1920, 1080)))
            .expect("create 1080p MpvRenderSession");
        let snap = session.mailbox().snapshot();
        assert_eq!((snap.width, snap.height), (1920, 1080));
        assert_eq!(snap.mode, TransportMode::GpuInteropD3d11);
    }
}
