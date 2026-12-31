use std::path::Path;

use iced::Task;

use crate::messages::Message;

#[derive(Default)]
pub struct LibraryDraft {
    pub path: String,
    pub picking: bool,
    name: String,
    auto_named: bool,
}

impl LibraryDraft {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn edit_name(&mut self, name: String) {
        self.name = name;
        self.auto_named = false;
    }

    pub fn edit_path(&mut self, path: String) {
        if self.auto_named {
            self.name = folder_name(&path).to_owned();
        }
        self.path = path;
    }

    pub fn pick(&mut self, owner: isize) -> Task<Message> {
        if self.picking {
            return Task::none();
        }
        self.picking = true;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || peek_win32::pick_folder(owner))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
            },
            Message::LocalFolderPicked,
        )
    }

    pub fn finish_pick(
        &mut self,
        result: Result<Option<String>, String>,
        error: &mut Option<String>,
    ) {
        self.picking = false;
        match result {
            Ok(Some(path)) => {
                if self.name.trim().is_empty() {
                    self.auto_named = true;
                }
                self.edit_path(path);
                *error = None;
            }
            Ok(None) => {}
            Err(e) => *error = Some(format!("无法选择目录：{e}")),
        }
    }
}

fn folder_name(path: &str) -> &str {
    let path = path.trim();
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_choice_updates_suggestions_but_keeps_user_names() {
        let mut draft = LibraryDraft::default();
        let mut error = Some("旧错误".to_string());
        draft.finish_pick(Ok(Some(r"D:\影片".into())), &mut error);
        assert_eq!(draft.name(), "影片");
        assert!(error.is_none());
        draft.finish_pick(Ok(Some(r"\\nas\share\纪录片".into())), &mut error);
        assert_eq!(draft.name(), "纪录片");
        draft.edit_name("家庭片库".into());
        draft.finish_pick(Ok(Some(r"E:\".into())), &mut error);
        assert_eq!(draft.name(), "家庭片库");
        assert_eq!(draft.path, r"E:\");
        assert_eq!(folder_name(r"D:\"), r"D:\");
    }

    #[test]
    fn cancel_and_error_leave_the_draft_intact_and_allow_retry() {
        let mut draft = LibraryDraft::default();
        draft.edit_name("NAS".into());
        draft.edit_path(r"\\nas\share".into());
        let mut error = None;
        for result in [Ok(None), Err("失败".to_owned())] {
            let cancelled = result.is_ok();
            draft.picking = true;
            draft.finish_pick(result, &mut error);
            assert!(!draft.picking);
            assert_eq!(error.is_none(), cancelled);
            assert_eq!(draft.name(), "NAS");
            assert_eq!(draft.path, r"\\nas\share");
        }
    }
}
