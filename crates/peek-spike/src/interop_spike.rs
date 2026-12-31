//! M1 Empirical Zero-Copy GPU Interop Spike:
//! Proves (with zero real media playback) whether the bundled `libmpv-2.dll`
//! (`mpv v0.36.0`, API `2.1`) can render via `mpv_render_context` (OpenGL/WGL)
//! into a shared D3D11 texture (`WGL_NV_DX_interop2`) that `wgpu 27` samples
//! directly on BOTH Vulkan (`VK_KHR_external_memory_win32`) and DX12
//! (`ID3D12Device::OpenSharedHandle`) with zero CPU pixel copy.

use std::ffi::{c_char, c_int, c_ulong, c_void, CString};
use std::path::PathBuf;
use std::ptr;
use std::time::Instant;

use libloading::Library;
use windows::core::{w, Interface, PCSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
    D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    IDXGIKeyedMutex, IDXGIResource1, DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE,
};
use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
use windows::Win32::Graphics::OpenGL::{
    glClear, glClearColor, glFinish, glGenTextures, wglCreateContext, wglDeleteContext,
    wglGetCurrentContext, wglGetProcAddress, wglMakeCurrent, ChoosePixelFormat, SetPixelFormat,
    GL_COLOR_BUFFER_BIT, GL_TEXTURE_2D, HGLRC, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW,
    PFD_MAIN_PLANE, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};

use crate::telemetry::{compute_frame_stats, sample_memory};

const TEST_W: u32 = 1920;
const TEST_H: u32 = 1080;
const FRAMES: usize = 60;

// WGL_NV_DX_interop constants & signatures
const WGL_ACCESS_READ_WRITE_NV: u32 = 0x0001;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;

type FnWglDxOpenDeviceNV = unsafe extern "system" fn(*mut c_void) -> HANDLE;
type FnWglDxCloseDeviceNV = unsafe extern "system" fn(HANDLE) -> i32;
type FnWglDxRegisterObjectNV = unsafe extern "system" fn(HANDLE, *mut c_void, u32, u32, u32) -> HANDLE;
type FnWglDxUnregisterObjectNV = unsafe extern "system" fn(HANDLE, HANDLE) -> i32;
type FnWglDxLockObjectsNV = unsafe extern "system" fn(HANDLE, i32, *mut HANDLE) -> i32;
type FnWglDxUnlockObjectsNV = unsafe extern "system" fn(HANDLE, i32, *mut HANDLE) -> i32;

type FnGlGenFramebuffers = unsafe extern "system" fn(i32, *mut u32);
type FnGlBindFramebuffer = unsafe extern "system" fn(u32, u32);
type FnGlFramebufferTexture2D = unsafe extern "system" fn(u32, u32, u32, u32, i32);
type FnGlCheckFramebufferStatus = unsafe extern "system" fn(u32) -> u32;
type FnGlViewport = unsafe extern "system" fn(i32, i32, i32, i32);
type FnGlDeleteFramebuffers = unsafe extern "system" fn(i32, *const u32);
type FnGlDeleteTextures = unsafe extern "system" fn(i32, *const u32);
type FnGlGetString = unsafe extern "system" fn(u32) -> *const u8;

// libmpv render API types
type FnMpvCreate = unsafe extern "C" fn() -> *mut c_void;
type FnMpvSetOpt = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvInit = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnMpvDestroy = unsafe extern "C" fn(*mut c_void);
type FnMpvRenderCreate = unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *const MpvRenderParam) -> c_int;
type FnMpvRenderFree = unsafe extern "C" fn(*mut c_void);
type FnMpvRenderRender = unsafe extern "C" fn(*mut c_void, *const MpvRenderParam) -> c_int;
type FnMpvApiVersion = unsafe extern "C" fn() -> c_ulong;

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

const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;

unsafe extern "C" fn mpv_get_proc_addr(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe {
        let p = wglGetProcAddress(PCSTR(name as *const u8));
        if let Some(f) = p {
            let raw = f as *mut c_void;
            if raw as usize > 3 && raw as isize != -1 {
                return raw;
            }
        }
        let gl_mod = windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("opengl32.dll"));
        if let Ok(m) = gl_mod {
            if let Some(f) = GetProcAddress(m, PCSTR(name as *const u8)) {
                return f as *mut c_void;
            }
        }
        ptr::null_mut()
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
        let m = windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("opengl32.dll")).ok()?;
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
                w!("PEeK Interop Dummy GL"),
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
                return Err(format!("ChoosePixelFormat failed: {:?}", GetLastError()));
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

fn locate_libmpv() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(r"f:\peek-rs\dist\PEeK-rs-x64\libmpv-2.dll"),
        PathBuf::from(r"f:\embyplayer\build\windows\x64\runner\Release\libmpv-2.dll"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

fn create_d3d11_interop_pair() -> Result<(ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11Texture2D, HANDLE, Option<IDXGIKeyedMutex>), String> {
    unsafe {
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
        let dev = dev.ok_or("D3D11CreateDevice returned null")?;
        let ctx = ctx.ok_or("D3D11CreateDevice ctx null")?;

        // 1) Local GPU texture (MiscFlags = 0) registered with WGL_NV_DX_interop2
        //    (avoids NVIDIA's KEYEDMUTEX restriction in wglDXRegisterObjectNV).
        let local_desc = D3D11_TEXTURE2D_DESC {
            Width: TEST_W,
            Height: TEST_H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };
        let mut local_tex: Option<ID3D11Texture2D> = None;
        if dev.CreateTexture2D(&local_desc, None, Some(&mut local_tex)).is_err() {
            let mut plain_desc = local_desc;
            plain_desc.MiscFlags = 0;
            dev.CreateTexture2D(&plain_desc, None, Some(&mut local_tex))
                .map_err(|e| format!("CreateTexture2D(local): {e}"))?;
        }
        let local_tex = local_tex.ok_or("local_tex null")?;

        // 2) Shared NT-handle texture for wgpu Vulkan/DX12 import (pure GPU CopyResource).
        let shared_desc = D3D11_TEXTURE2D_DESC {
            Width: TEST_W,
            Height: TEST_H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX).0 as u32,
        };
        let mut shared_tex: Option<ID3D11Texture2D> = None;
        dev.CreateTexture2D(&shared_desc, None, Some(&mut shared_tex))
            .map_err(|e| format!("CreateTexture2D(shared): {e}"))?;
        let shared_tex = shared_tex.ok_or("shared_tex null")?;

        let km = shared_tex.cast::<IDXGIKeyedMutex>().ok();
        let dxgi: IDXGIResource1 = shared_tex.cast().map_err(|e| format!("QI IDXGIResource1: {e}"))?;
        let handle = dxgi
            .CreateSharedHandle(
                None,
                DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                None,
            )
            .map_err(|e| format!("CreateSharedHandle: {e}"))?;
        Ok((dev, ctx, local_tex, shared_tex, handle, km))
    }
}

fn read_center_pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
) -> [u8; 4] {
    let bpr = 256u32;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_1px"),
        size: bpr as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: TEST_W / 2,
                y: TEST_H / 2,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bpr),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(enc.finish()));
    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    let _ = rx.recv();
    let data = slice.get_mapped_range();
    let px = [data[0], data[1], data[2], data[3]];
    drop(data);
    buf.unmap();
    px
}

fn bench_cpu_upload(device: &wgpu::Device, queue: &wgpu::Queue, label: &str) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sw_upload_tex"),
        size: wgpu::Extent3d {
            width: TEST_W,
            height: TEST_H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let bytes = vec![128u8; (TEST_W * TEST_H * 4) as usize];
    let mut times = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        let t0 = Instant::now();
        let val = ((i * 4) & 255) as u8;
        let _ = val;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(TEST_W * 4),
                rows_per_image: Some(TEST_H),
            },
            wgpu::Extent3d {
                width: TEST_W,
                height: TEST_H,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::empty());
        let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
        times.push(t0.elapsed().as_secs_f32() * 1000.0);
    }
    let st = compute_frame_stats(&times);
    println!(
        "{{\"event\":\"sw_upload_bench\",\"backend\":\"{}\",\"res\":\"{}x{}\",\"frames\":{},\"p50_ms\":{:.2},\"p95_ms\":{:.2},\"max_ms\":{:.2},\"cpu_bytes_per_frame\":{}}}",
        label,
        TEST_W,
        TEST_H,
        st.count,
        st.p50_ms,
        st.p95_ms,
        st.max_ms,
        TEST_W * TEST_H * 4
    );
}

pub fn run_interop_spike() -> i32 {
    println!("{{\"event\":\"m1_spike_start\",\"res\":\"{}x{}\",\"frames\":{}}}", TEST_W, TEST_H, FRAMES);
    let mem0 = sample_memory();
    println!(
        "{{\"event\":\"m1_mem_baseline\",\"ws_mb\":{:.1},\"priv_mb\":{:.1}}}",
        mem0.working_set_mb, mem0.private_mb
    );

    // 1) GL context + WGL_NV_DX_interop2 symbols
    let gl = match GlContext::create() {
        Ok(g) => g,
        Err(e) => {
            println!("{{\"event\":\"gl_init_fail\",\"err\":\"{}\"}}", e);
            return 1;
        }
    };
    unsafe {
        let gl_ver_fn: Option<FnGlGetString> = {
            let m = windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("opengl32.dll")).ok();
            m.and_then(|mm| GetProcAddress(mm, PCSTR(b"glGetString\0".as_ptr())))
                .map(|f| std::mem::transmute_copy(&f))
        };
        if let Some(gs) = gl_ver_fn {
            let r = std::ffi::CStr::from_ptr(gs(0x1F01) as *const i8).to_string_lossy();
            let v = std::ffi::CStr::from_ptr(gs(0x1F02) as *const i8).to_string_lossy();
            println!("{{\"event\":\"gl_ready\",\"renderer\":\"{}\",\"version\":\"{}\",\"has_ctx\":{}}}", r, v, !wglGetCurrentContext().0.is_null());
        }
    }

    let dx_open: FnWglDxOpenDeviceNV = match load_gl_proc("wglDXOpenDeviceNV") {
        Some(f) => f,
        None => {
            println!("{{\"event\":\"interop_missing\",\"sym\":\"wglDXOpenDeviceNV\"}}");
            return 2;
        }
    };
    let dx_close: FnWglDxCloseDeviceNV = load_gl_proc("wglDXCloseDeviceNV").unwrap();
    let dx_reg: FnWglDxRegisterObjectNV = load_gl_proc("wglDXRegisterObjectNV").unwrap();
    let dx_unreg: FnWglDxUnregisterObjectNV = load_gl_proc("wglDXUnregisterObjectNV").unwrap();
    let dx_lock: FnWglDxLockObjectsNV = load_gl_proc("wglDXLockObjectsNV").unwrap();
    let dx_unlock: FnWglDxUnlockObjectsNV = load_gl_proc("wglDXUnlockObjectsNV").unwrap();
    let gl_gen_fbo: FnGlGenFramebuffers = load_gl_proc("glGenFramebuffers").unwrap();
    let gl_bind_fbo: FnGlBindFramebuffer = load_gl_proc("glBindFramebuffer").unwrap();
    let gl_fbo_tex: FnGlFramebufferTexture2D = load_gl_proc("glFramebufferTexture2D").unwrap();
    let gl_check_fbo: FnGlCheckFramebufferStatus = load_gl_proc("glCheckFramebufferStatus").unwrap();
    let gl_viewport: FnGlViewport = load_gl_proc("glViewport").unwrap();
    let gl_del_fbo: FnGlDeleteFramebuffers = load_gl_proc("glDeleteFramebuffers").unwrap();
    let gl_del_tex: FnGlDeleteTextures = load_gl_proc("glDeleteTextures").unwrap();
    println!("{{\"event\":\"wgl_nv_dx_interop_loaded\",\"ok\":true}}");

    // 2) Create local GL-interop texture + shared NT-handle texture for wgpu (0 CPU copy)
    let (d3d_dev, d3d_ctx, d3d_local_tex, d3d_shared_tex, nt_handle, keyed_mutex) =
        match create_d3d11_interop_pair() {
            Ok(x) => x,
            Err(e) => {
                println!("{{\"event\":\"d3d11_pair_fail\",\"err\":\"{}\"}}", e);
                return 3;
            }
        };
    println!(
        "{{\"event\":\"d3d11_pair_ready\",\"keyed_mutex\":{},\"handle_nonzero\":{}}}",
        keyed_mutex.is_some(),
        !nt_handle.0.is_null()
    );

    // 3) Register local D3D11 texture with OpenGL via WGL_NV_DX_interop2
    let gl_dev = unsafe { dx_open(d3d_dev.as_raw()) };
    if gl_dev.0.is_null() {
        println!("{{\"event\":\"wglDXOpenDeviceNV_fail\",\"err\":\"{:?}\"}}", unsafe { GetLastError() });
        return 4;
    }
    let mut gl_tex = 0u32;
    let mut gl_fbo = 0u32;
    let obj_handle: HANDLE;
    unsafe {
        glGenTextures(1, &mut gl_tex);
        obj_handle = dx_reg(gl_dev, d3d_local_tex.as_raw(), gl_tex, GL_TEXTURE_2D, WGL_ACCESS_READ_WRITE_NV);
        if obj_handle.0.is_null() {
            println!("{{\"event\":\"wglDXRegisterObjectNV_fail\",\"err\":\"{:?}\"}}", GetLastError());
            let _ = dx_close(gl_dev);
            return 5;
        }
        let mut h = obj_handle;
        let lk = dx_lock(gl_dev, 1, &mut h);
        gl_gen_fbo(1, &mut gl_fbo);
        gl_bind_fbo(GL_FRAMEBUFFER, gl_fbo);
        gl_fbo_tex(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, gl_tex, 0);
        let status = gl_check_fbo(GL_FRAMEBUFFER);
        gl_bind_fbo(GL_FRAMEBUFFER, 0);
        let _ = dx_unlock(gl_dev, 1, &mut h);
        println!(
            "{{\"event\":\"gl_d3d11_fbo_ready\",\"lock_ok\":{},\"fbo_status\":\"0x{:x}\"}}",
            lk != 0,
            status
        );
        if status != 0x8CD5 {
            return 6;
        }
    }

    // 4) Real libmpv mpv_render_context_create(MPV_RENDER_API_TYPE_OPENGL) probe (NO media loaded!)
    if let Some(dll_path) = locate_libmpv() {
        unsafe {
            match Library::new(&dll_path) {
                Ok(lib) => {
                    let api_fn: FnMpvApiVersion = *lib.get(b"mpv_client_api_version\0").unwrap();
                    let create_fn: FnMpvCreate = *lib.get(b"mpv_create\0").unwrap();
                    let set_opt: FnMpvSetOpt = *lib.get(b"mpv_set_option_string\0").unwrap();
                    let init_fn: FnMpvInit = *lib.get(b"mpv_initialize\0").unwrap();
                    let destroy_fn: FnMpvDestroy = *lib.get(b"mpv_terminate_destroy\0").unwrap();
                    let rc_create: FnMpvRenderCreate = *lib.get(b"mpv_render_context_create\0").unwrap();
                    let rc_render: FnMpvRenderRender = *lib.get(b"mpv_render_context_render\0").unwrap();
                    let rc_free: FnMpvRenderFree = *lib.get(b"mpv_render_context_free\0").unwrap();

                    let ver = api_fn();
                    let ctx = create_fn();
                    let set_kv = |k: &str, v: &str| {
                        let ck = CString::new(k).unwrap();
                        let cv = CString::new(v).unwrap();
                        set_opt(ctx, ck.as_ptr(), cv.as_ptr())
                    };
                    let r_vo = set_kv("vo", "libmpv");
                    let r_ao = set_kv("ao", "null");
                    let r_hw = set_kv("hwdec", "auto-copy");
                    let r_init = init_fn(ctx);

                    let api_type = CString::new("opengl").unwrap();
                    let gl_init = MpvOpenglInitParams {
                        get_proc_address: mpv_get_proc_addr,
                        get_proc_address_ctx: ptr::null_mut(),
                        extra_exts: ptr::null(),
                    };
                    let params = [
                        MpvRenderParam { kind: MPV_RENDER_PARAM_API_TYPE, data: api_type.as_ptr() as *mut c_void },
                        MpvRenderParam { kind: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, data: &gl_init as *const _ as *mut c_void },
                        MpvRenderParam { kind: 0, data: ptr::null_mut() },
                    ];
                    let mut rctx: *mut c_void = ptr::null_mut();
                    let r_rc = rc_create(&mut rctx, ctx, params.as_ptr());

                    let mut r_render = -999i32;
                    if r_rc == 0 && !rctx.is_null() {
                        let mut h = obj_handle;
                        dx_lock(gl_dev, 1, &mut h);
                        let fbo = MpvOpenglFbo {
                            fbo: gl_fbo as c_int,
                            w: TEST_W as c_int,
                            h: TEST_H as c_int,
                            internal_format: 0,
                        };
                        let mut flip: c_int = 1;
                        let rparams = [
                            MpvRenderParam { kind: MPV_RENDER_PARAM_OPENGL_FBO, data: &fbo as *const _ as *mut c_void },
                            MpvRenderParam { kind: MPV_RENDER_PARAM_FLIP_Y, data: &mut flip as *mut _ as *mut c_void },
                            MpvRenderParam { kind: 0, data: ptr::null_mut() },
                        ];
                        r_render = rc_render(rctx, rparams.as_ptr());
                        glFinish();
                        dx_unlock(gl_dev, 1, &mut h);
                        rc_free(rctx);
                    }
                    destroy_fn(ctx);
                    println!(
                        "{{\"event\":\"mpv_render_api_probe\",\"api\":\"{}.{}\",\"vo_libmpv\":{},\"ao_null\":{},\"hwdec_autocopy\":{},\"init\":{},\"rc_create\":{},\"rc_render\":{}}}",
                        ver >> 16,
                        ver & 0xffff,
                        r_vo,
                        r_ao,
                        r_hw,
                        r_init,
                        r_rc,
                        r_render
                    );
                }
                Err(e) => println!("{{\"event\":\"mpv_load_fail\",\"err\":\"{}\"}}", e),
            }
        }
    } else {
        println!("{{\"event\":\"mpv_missing\"}}");
    }

    // 5) Test wgpu Vulkan zero-copy import via VK_KHR_external_memory_win32
    let hal_desc = wgpu_hal::TextureDescriptor {
        label: Some("peek_mpv_shared_d3d11"),
        size: wgpu::Extent3d {
            width: TEST_W,
            height: TEST_H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
        memory_flags: wgpu_hal::MemoryFlags::empty(),
        view_formats: vec![],
    };
    let wgpu_desc = wgpu::TextureDescriptor {
        label: Some("peek_mpv_shared_d3d11"),
        size: hal_desc.size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    };

    let mut exit_code = 0;
    for (backend_name, backend_flag) in [
        ("vulkan", wgpu::Backends::VULKAN),
        ("dx12", wgpu::Backends::DX12),
    ] {
        let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: backend_flag,
            ..Default::default()
        });
        let adapter = pollster_block(inst.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }));
        let Ok(adapter) = adapter else {
            println!("{{\"event\":\"wgpu_adapter_missing\",\"backend\":\"{}\"}}", backend_name);
            continue;
        };
        let info = adapter.get_info();
        let has_ext = adapter.features().contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32);
        let req_features = if backend_name == "vulkan" && has_ext {
            wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32
        } else {
            wgpu::Features::empty()
        };
        let Ok((device, queue)) = pollster_block(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("m1_spike"),
            required_features: req_features,
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })) else {
            println!("{{\"event\":\"wgpu_device_fail\",\"backend\":\"{}\"}}", backend_name);
            exit_code = 10;
            continue;
        };

        let imported: Option<wgpu::Texture> = if backend_name == "vulkan" {
            if !has_ext {
                println!("{{\"event\":\"vk_ext_mem_unsupported\"}}");
                None
            } else {
                let hal_tex = unsafe {
                    device.as_hal::<wgpu_hal::vulkan::Api>().and_then(|vk_dev| {
                        vk_dev.texture_from_d3d11_shared_handle(nt_handle, &hal_desc).ok()
                    })
                };
                hal_tex.map(|t| unsafe { device.create_texture_from_hal::<wgpu_hal::vulkan::Api>(t, &wgpu_desc) })
            }
        } else {
            let hal_tex = unsafe {
                device.as_hal::<wgpu_hal::dx12::Api>().and_then(|dx_dev| {
                    let mut res: Option<ID3D12Resource> = None;
                    let hr = dx_dev.raw_device().OpenSharedHandle(nt_handle, &mut res);
                    if hr.is_err() {
                        println!("{{\"event\":\"dx12_open_shared_fail\",\"err\":\"{:?}\"}}", hr);
                        return None;
                    }
                    let res = res?;
                    Some(wgpu_hal::dx12::Device::texture_from_raw(
                        res,
                        wgpu::TextureFormat::Rgba8Unorm,
                        wgpu::TextureDimension::D2,
                        hal_desc.size,
                        1,
                        1,
                    ))
                })
            };
            hal_tex.map(|t| unsafe { device.create_texture_from_hal::<wgpu_hal::dx12::Api>(t, &wgpu_desc) })
        };

        if let Some(shared_tex) = imported {
            let mut times = Vec::with_capacity(FRAMES);
            let mut verified = Vec::new();
            for i in 0..FRAMES {
                let t0 = Instant::now();
                let r = ((i * 4) % 256) as u8;
                let g = (255 - (i * 3) % 256) as u8;
                let b = ((i * 7 + 40) % 256) as u8;
                unsafe {
                    let mut h = obj_handle;
                    dx_lock(gl_dev, 1, &mut h);
                    gl_bind_fbo(GL_FRAMEBUFFER, gl_fbo);
                    gl_viewport(0, 0, TEST_W as i32, TEST_H as i32);
                    glClearColor(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0);
                    glClear(GL_COLOR_BUFFER_BIT);
                    gl_bind_fbo(GL_FRAMEBUFFER, 0);
                    glFinish();
                    dx_unlock(gl_dev, 1, &mut h);

                    // Pure GPU-to-GPU copy into shared NT-handle texture (0 CPU bytes!)
                    if let Some(km) = &keyed_mutex {
                        let _ = km.AcquireSync(0, 100);
                    }
                    d3d_ctx.CopyResource(&d3d_shared_tex, &d3d_local_tex);
                    d3d_ctx.Flush();
                    if let Some(km) = &keyed_mutex {
                        let _ = km.ReleaseSync(0);
                    }
                }
                if i == 0 || i == 30 || i == FRAMES - 1 {
                    let px = read_center_pixel(&device, &queue, &shared_tex);
                    let ok = px[0].abs_diff(r) <= 1 && px[1].abs_diff(g) <= 1 && px[2].abs_diff(b) <= 1;
                    verified.push((i, [r, g, b, 255], px, ok));
                }
                times.push(t0.elapsed().as_secs_f32() * 1000.0);
            }
            let st = compute_frame_stats(&times);
            let all_ok = verified.iter().all(|v| v.3);
            println!(
                "{{\"event\":\"zero_copy_bench\",\"backend\":\"{}\",\"adapter\":\"{}\",\"vk_ext\":{},\"all_pixels_ok\":{},\"frames\":{},\"p50_ms\":{:.2},\"p95_ms\":{:.2},\"max_ms\":{:.2},\"cpu_bytes_per_frame\":0,\"checks\":\"{:?}\"}}",
                backend_name,
                info.name,
                has_ext,
                all_ok,
                st.count,
                st.p50_ms,
                st.p95_ms,
                st.max_ms,
                verified
            );
            if !all_ok {
                exit_code = 11;
            }
        } else {
            println!("{{\"event\":\"zero_copy_import_failed\",\"backend\":\"{}\"}}", backend_name);
            exit_code = 12;
        }

        // Honest apples-to-apples CPU upload baseline on the same backend
        bench_cpu_upload(&device, &queue, backend_name);
    }

    let mem1 = sample_memory();
    println!(
        "{{\"event\":\"m1_mem_after\",\"ws_mb\":{:.1},\"priv_mb\":{:.1}}}",
        mem1.working_set_mb, mem1.private_mb
    );

    unsafe {
        if gl_fbo != 0 {
            gl_del_fbo(1, &gl_fbo);
        }
        if !obj_handle.0.is_null() {
            let _ = dx_unreg(gl_dev, obj_handle);
        }
        if gl_tex != 0 {
            gl_del_tex(1, &gl_tex);
        }
        let _ = dx_close(gl_dev);
        let _ = CloseHandle(nt_handle);
    }
    drop(gl);
    exit_code
}

fn pollster_block<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}
