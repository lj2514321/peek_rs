//! Clip the entire window, including the GPU swapchain and its input area.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, HRGN, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsIconic, IsWindowArranged, IsZoomed, ShowWindow, SW_HIDE,
};
use windows::core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
struct RoundedRect {
    width: i32,
    height: i32,
    radius: i32,
}

impl RoundedRect {
    fn region(self) -> Result<HRGN> {
        let diameter = self.radius * 2;
        // GDI excludes the final row and column of a rounded rectangle.
        let region = unsafe {
            CreateRoundRectRgn(0, 0, self.width + 1, self.height + 1, diameter, diameter)
        };
        if region.is_invalid() {
            return Err(Error::from_win32());
        }
        Ok(region)
    }
}

pub struct WindowFrame {
    hwnd: isize,
    applied: Option<RoundedRect>,
}

impl WindowFrame {
    pub fn new(hwnd: isize) -> Self {
        Self {
            hwnd,
            applied: None,
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    pub fn is_rounded(&self) -> bool {
        self.applied.is_some()
    }

    /// Hide synchronously before any swapchain / libmpv teardown can expose
    /// the unpainted native window. Must run on the window thread.
    pub fn hide_for_exit(&self) {
        unsafe { let _ = ShowWindow(HWND(self.hwnd as _), SW_HIDE); }
    }

    /// Run on the window thread. SetWindowRgn itself emits position changes,
    /// so only replace the region when its physical geometry has changed.
    pub fn sync(&mut self, fullscreen: bool, radius_px: i32) -> Result<()> {
        let hwnd = HWND(self.hwnd as _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                return Ok(());
            }
            let next = if fullscreen || IsZoomed(hwnd).as_bool() || IsWindowArranged(hwnd).as_bool()
            {
                None
            } else {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect)?;
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                let radius = radius_px.min(width.min(height) / 2);
                (radius > 0).then_some(RoundedRect {
                    width,
                    height,
                    radius,
                })
            };
            if next == self.applied {
                return Ok(());
            }

            let region = next
                .map(RoundedRect::region)
                .transpose()?
                .unwrap_or_default();
            // A null region restores the full rectangle. On success Windows
            // owns the handle and releases it on replacement or destruction.
            if SetWindowRgn(hwnd, region, true) == 0 {
                let error = Error::from_win32();
                if !region.is_invalid() {
                    let _ = DeleteObject(region);
                }
                return Err(error);
            }
            self.applied = next;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{GetRgnBox, PtInRegion};

    #[test]
    fn rounded_region_cuts_all_corners_but_keeps_every_edge_at_multiple_scales() {
        for (width, height, radius) in [(1280, 800, 28), (1377, 921, 35), (1920, 1200, 42)] {
            let region = RoundedRect {
                width,
                height,
                radius,
            }
            .region()
            .unwrap();
            let mut bounds = RECT::default();
            unsafe {
                let _ = GetRgnBox(region, &mut bounds);
                let inside = |x, y| PtInRegion(region, x, y).as_bool();
                for x in [0, width - 1] {
                    for y in [0, height - 1] {
                        assert!(!inside(x, y));
                    }
                    assert!(inside(x, height / 2));
                }
                for y in [0, height - 1] {
                    assert!(inside(width / 2, y));
                }
                assert!(!inside(radius / 5, radius / 5));
                assert!(inside(radius / 2, radius / 2));
                assert!(DeleteObject(region).as_bool());
            }
            assert_eq!(
                (bounds.left, bounds.top, bounds.right, bounds.bottom),
                (0, 0, width, height)
            );
        }
    }
}
