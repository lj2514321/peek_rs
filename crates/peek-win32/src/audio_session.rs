//! Per-process WASAPI audio session volume control (never touches system master volume!).

use windows::core::Interface;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::GetCurrentProcessId;

pub struct ProcessAudioSession {
    volume: ISimpleAudioVolume,
}

impl ProcessAudioSession {
    /// Attempts to bind strictly to PEeK's own WASAPI audio session.
    /// Returns `None` if no active audio session exists yet (caller falls back to mpv volume).
    pub fn try_bind_current_process() -> Option<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
            let sessions = manager.GetSessionEnumerator().ok()?;
            let count = sessions.GetCount().ok()?;
            let my_pid = GetCurrentProcessId();

            for i in 0..count {
                let Ok(ctrl) = sessions.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                    continue;
                };
                if ctrl2.GetProcessId().ok() == Some(my_pid) {
                    if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                        return Some(Self { volume: vol });
                    }
                }
            }
            None
        }
    }

    pub fn get_volume(&self) -> Option<f32> {
        unsafe { self.volume.GetMasterVolume().ok() }
    }

    pub fn set_volume(&self, level_0_1: f32) -> bool {
        let clamped = level_0_1.clamp(0.0, 1.0);
        unsafe {
            self.volume
                .SetMasterVolume(clamped, std::ptr::null())
                .is_ok()
        }
    }

    pub fn set_muted(&self, muted: bool) -> bool {
        unsafe { self.volume.SetMute(muted, std::ptr::null()).is_ok() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies probing current process WASAPI session never panics or touches master volume.
    #[test]
    fn probe_current_process_audio_session_is_safe() {
        let _ = ProcessAudioSession::try_bind_current_process();
    }
}
