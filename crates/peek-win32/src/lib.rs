//! Windows native integrations via `windows-rs` (replaces legacy 758-line C++ runner bridge):
//! - Per-process WASAPI audio session volume (`ISimpleAudioVolume` matched to current PID)
//! - SMTC (`SystemMediaTransportControls`) best-effort session updates
//! - Native clipping for the borderless main window
//!
//! Video rendering uses the in-app `libmpv` Render API zero-copy `wgpu::Texture` pipeline
//! (`peek-mpv::MpvRenderSession` + `peek-gpu::VideoSurfacePrimitive`); no child/popup `HWND` is used.

pub mod audio_session;
mod folder_picker;
pub mod smtc;
mod window_frame;

pub use audio_session::ProcessAudioSession;
pub use folder_picker::pick_folder;
pub use smtc::{SmtcMetadata, SmtcSession};
pub use window_frame::WindowFrame;
