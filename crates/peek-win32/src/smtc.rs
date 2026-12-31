//! Best-effort Windows SystemMediaTransportControls (SMTC) bridge.

use windows::core::HSTRING;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Foundation::TimeSpan;

#[derive(Debug, Clone, Default)]
pub struct SmtcMetadata {
    pub title: String,
    pub subtitle: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

pub struct SmtcSession {
    controls: SystemMediaTransportControls,
}

impl SmtcSession {
    pub fn create_for_hwnd(hwnd: isize) -> Option<Self> {
        unsafe {
            let interop: ISystemMediaTransportControlsInterop =
                windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()
                    .ok()?;
            let controls: SystemMediaTransportControls =
                interop.GetForWindow(HWND(hwnd as *mut _)).ok()?;
            let _ = controls.SetIsEnabled(true);
            let _ = controls.SetIsPlayEnabled(true);
            let _ = controls.SetIsPauseEnabled(true);
            let _ = controls.SetIsStopEnabled(true);
            Some(Self { controls })
        }
    }

    pub fn update(&self, meta: &SmtcMetadata) {
        let status = if meta.playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        };
        let _ = self.controls.SetPlaybackStatus(status);

        if let Ok(updater) = self.controls.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Video);
            if let Ok(video) = updater.VideoProperties() {
                let _ = video.SetTitle(&HSTRING::from(meta.title.as_str()));
                let _ = video.SetSubtitle(&HSTRING::from(meta.subtitle.as_str()));
            }
            let _ = updater.Update();
        }

        if meta.duration_ms > 0 {
            if let Ok(tl) = SystemMediaTransportControlsTimelineProperties::new() {
                let _ = tl.SetStartTime(TimeSpan { Duration: 0 });
                let _ = tl.SetEndTime(TimeSpan {
                    Duration: (meta.duration_ms as i64) * 10_000,
                });
                let _ = tl.SetPosition(TimeSpan {
                    Duration: (meta.position_ms as i64) * 10_000,
                });
                let _ = self.controls.UpdateTimelineProperties(&tl);
            }
        }
    }

    pub fn clear(&self) {
        let _ = self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        if let Ok(updater) = self.controls.DisplayUpdater() {
            let _ = updater.ClearAll();
            let _ = updater.Update();
        }
        let _ = self.controls.SetIsEnabled(false);
    }
}

impl Drop for SmtcSession {
    fn drop(&mut self) {
        self.clear();
    }
}
