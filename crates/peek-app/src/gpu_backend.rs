//! Startup GPU backend selector: Vulkan default, DX12 automatic fallback.
//!
//! Caches the verified backend choice in `%LOCALAPPDATA%\PEeK\gpu_backend_cache.txt`
//! so subsequent cold boots skip the ~280ms `enumerate_adapters` driver probe.

use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct BackendChoice {
    pub backend: &'static str,
    pub adapter_name: String,
    pub fallback_used: bool,
    pub reason: String,
}

fn cache_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("PEeK").join("gpu_backend_cache.txt"))
}

pub fn select_gpu_backend() -> BackendChoice {
    if let Ok(explicit) = std::env::var("WGPU_BACKEND") {
        let trimmed = explicit.trim().to_ascii_lowercase();
        if !trimmed.is_empty() {
            let static_name = match trimmed.as_str() {
                "vulkan" => "vulkan",
                "dx12" => "dx12",
                "gl" => "gl",
                _ => "custom",
            };
            return BackendChoice {
                backend: static_name,
                adapter_name: format!("env override ({trimmed})"),
                fallback_used: false,
                reason: "explicit WGPU_BACKEND env".into(),
            };
        }
    }

    if let Some(path) = cache_path() {
        if let Ok(raw) = fs::read_to_string(&path) {
            let mut parts = raw.lines();
            if let (Some(be), Some(adapter)) = (parts.next(), parts.next()) {
                let be = be.trim();
                let fb = parts.next().map(|s| s.trim() == "true").unwrap_or(false);
                if be == "vulkan" || be == "dx12" {
                    let static_be = if be == "vulkan" { "vulkan" } else { "dx12" };
                    unsafe {
                        std::env::set_var("WGPU_BACKEND", static_be);
                    }
                    return BackendChoice {
                        backend: static_be,
                        adapter_name: adapter.trim().to_string(),
                        fallback_used: fb,
                        reason: "cached probe".into(),
                    };
                }
            }
        }
    }

    let choice = if let Some(name) = probe_adapter(wgpu::Backends::VULKAN) {
        BackendChoice {
            backend: "vulkan",
            adapter_name: name,
            fallback_used: false,
            reason: "default preferred backend".into(),
        }
    } else if let Some(name) = probe_adapter(wgpu::Backends::DX12) {
        BackendChoice {
            backend: "dx12",
            adapter_name: name,
            fallback_used: true,
            reason: "no usable Vulkan adapter; fell back to DX12".into(),
        }
    } else {
        BackendChoice {
            backend: "dx12",
            adapter_name: "default".into(),
            fallback_used: true,
            reason: "no hardware Vulkan/DX12 adapter matched; forcing DX12 fallback".into(),
        }
    };

    unsafe {
        std::env::set_var("WGPU_BACKEND", choice.backend);
    }
    if let Some(path) = cache_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!("{}\n{}\n{}", choice.backend, choice.adapter_name, choice.fallback_used);
        let _ = fs::write(path, body);
    }
    choice
}

fn probe_adapter(backends: wgpu::Backends) -> Option<String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends,
        ..Default::default()
    });
    let adapters = instance.enumerate_adapters(backends);
    let best = adapters
        .iter()
        .find(|a| a.get_info().device_type == wgpu::DeviceType::DiscreteGpu)
        .or_else(|| {
            adapters
                .iter()
                .find(|a| a.get_info().device_type == wgpu::DeviceType::IntegratedGpu)
        })
        .or_else(|| {
            adapters
                .iter()
                .find(|a| a.get_info().device_type == wgpu::DeviceType::VirtualGpu)
        });
    best.map(|a| a.get_info().name)
}
