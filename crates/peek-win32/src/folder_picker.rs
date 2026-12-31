//! Native directory selection for the local media library.

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FileOpenDialog, IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH,
};
use windows::core::{Result, w};

struct Apartment;

impl Apartment {
    fn init() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // Balance both S_OK and S_FALSE on the same worker thread.
        unsafe { CoUninitialize() };
    }
}

fn folder_dialog() -> Result<IFileOpenDialog> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(w!("选择本地媒体目录"))?;
        Ok(dialog)
    }
}

fn filesystem_path(item: &IShellItem) -> Result<String> {
    unsafe {
        let path = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let result = path.to_string();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(result?)
    }
}

/// Blocks the calling worker while the dialog is modal to the main window.
/// Cancelling is a normal outcome and leaves the library form untouched.
pub fn pick_folder(owner: isize) -> Result<Option<String>> {
    let _apartment = Apartment::init()?;
    let dialog = folder_dialog()?;
    unsafe {
        match dialog.Show(HWND(owner as _)) {
            Ok(()) => filesystem_path(&dialog.GetResult()?).map(Some),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::SHCreateItemFromParsingName;
    use windows::core::HSTRING;

    #[test]
    fn configures_native_folder_dialog_and_reads_shell_paths_without_showing_it() -> Result<()> {
        let _apartment = Apartment::init()?;
        let dialog = folder_dialog()?;
        let required = FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        let options = unsafe { dialog.GetOptions()? };
        assert_eq!(options & required, required);

        let dir = std::env::current_dir().unwrap();
        let name = HSTRING::from(dir.as_os_str());
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(&name, None)? };
        assert_eq!(std::path::Path::new(&filesystem_path(&item)?), dir);
        Ok(())
    }
}
