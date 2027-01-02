//! Account-scoped stale-while-revalidate library snapshots and browse restoration.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const PREFIX: &str = "library-v1/";
const PAGE_SIZE: usize = 36;
const MAX_ITEMS: usize = 2160;
const MAX_AGE_MS: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct Ticket {
    pub generation: u64,
    pub key: String,
    pub start: usize,
    pub append: bool,
}
#[derive(Default)]
pub struct LibraryState {
    pub scope: String,
    pub key: String,
    pub generation: u64,
    pub scroll: f32,
    restore_count: usize,
    last_write: Option<Instant>,
    restoring: bool,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Browse {
    parent: Option<String>,
    path: Vec<MediaItem>,
    sort: MediaLibrarySort,
    kind: MediaLibraryKindFilter,
    status: MediaLibraryStatusFilter,
    year: String,
    search: String,
    scroll: f32,
    loaded: usize,
}
#[derive(Debug, Serialize, Deserialize)]
struct Snapshot {
    items: Vec<MediaItem>,
    total: usize,
    saved_ms: u64,
}

fn digest(value: &[u8]) -> String {
    hex::encode(Sha256::digest(value))
}
fn scope(session: &AuthenticatedServer) -> String {
    let mut base = session.server.api_base_uri.clone();
    let _ = base.set_username("");
    let _ = base.set_password(None);
    base.set_query(None);
    base.set_fragment(None);
    digest(format!("{}|{}|{}", base, session.server.server_id, session.user_id).as_bytes())
}
fn query_key(scope: &str, query: &MediaLibraryQuery) -> String {
    let query = serde_json::json!([
        query.parent_id,
        query.search_term,
        query.sort,
        query.kind_filter,
        query.status_filter,
        query.year
    ]);
    format!("{PREFIX}{scope}/{}", digest(query.to_string().as_bytes()))
}
fn clean_url(url: &mut url::Url) {
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_fragment(None);
    let pairs: Vec<_> = url
        .query_pairs()
        .filter(|(k, _)| matches!(k.as_ref(), "tag" | "maxWidth" | "quality" | "format"))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !pairs.is_empty() {
        url.query_pairs_mut().extend_pairs(pairs);
    }
}
fn clean_item(item: &MediaItem) -> MediaItem {
    let mut item = item.clone();
    for url in [&mut item.image_uri, &mut item.backdrop_uri]
        .into_iter()
        .flatten()
    {
        clean_url(url);
    }
    for person in &mut item.people {
        if let Some(url) = &mut person.image_uri {
            clean_url(url);
        }
    }
    // Playback paths can contain signed URLs. Fetch those only when opening detail / playing.
    item.media_sources.clear();
    item.source_path = None;
    item
}
fn snapshot(storage: &PeekStorage, key: &str) -> Option<Snapshot> {
    let row = storage.cache_get(key).ok()??;
    let s: Snapshot = serde_json::from_str(&row.payload_json).ok()?;
    ((now_millis() as u64).saturating_sub(s.saved_ms) <= MAX_AGE_MS && s.items.len() <= MAX_ITEMS)
        .then_some(s)
}

impl PeekApp {
    pub(crate) fn reset_library(&mut self) {
        self.persist_library_browse();
        self.library = LibraryState {
            generation: self.library.generation.wrapping_add(1),
            ..Default::default()
        };
    }
    pub(crate) fn restore_library_browse(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let scope = scope(session);
        if self.library.scope == scope {
            return;
        }
        self.library = LibraryState {
            scope: scope.clone(),
            generation: self.library.generation.wrapping_add(1),
            ..Default::default()
        };
        let browse: Browse = self
            .storage
            .get_setting_raw(&format!("library-browse-v1/{scope}"))
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        self.lib_parent_id = browse.parent;
        self.lib_path = browse.path;
        self.lib_sort = browse.sort;
        self.lib_kind = browse.kind;
        self.lib_status = browse.status;
        self.lib_year = browse.year;
        self.lib_search = browse.search;
        self.library.scroll = if browse.scroll.is_finite() {
            browse.scroll.max(0.0)
        } else {
            0.0
        };
        self.library.restore_count = browse.loaded.clamp(PAGE_SIZE, 100_000);
        self.lib_items.clear();
        self.lib_total = 0;
    }

    pub(crate) fn persist_library_browse(&mut self) {
        if self.library.scope.is_empty() {
            return;
        }
        let browse = Browse {
            parent: self.lib_parent_id.clone(),
            path: self
                .lib_path
                .iter()
                .map(|p| MediaItem {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    kind: p.kind,
                    ..Default::default()
                })
                .collect(),
            sort: self.lib_sort,
            kind: self.lib_kind,
            status: self.lib_status,
            year: self.lib_year.clone(),
            search: self.lib_search.clone(),
            scroll: self.library.scroll,
            loaded: self.lib_items.len().max(self.library.restore_count),
        };
        if let Ok(json) = serde_json::to_string(&browse) {
            let _ = self
                .storage
                .set_setting_raw(&format!("library-browse-v1/{}", self.library.scope), &json);
        }
        self.library.last_write = Some(Instant::now());
    }

    pub(crate) fn library_scrolled(&mut self, y: f32) {
        if matches!(self.page, Page::Tab(Tab::Library)) && !self.library.key.is_empty() {
            if self.library.restoring {
                if (y - self.library.scroll).abs() < 2.0 {
                    self.library.restoring = false;
                } else {
                    return;
                }
            }
            self.library.scroll = y.max(0.0);
            if self
                .library
                .last_write
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(600))
            {
                self.persist_library_browse();
            }
        }
    }

    pub(crate) fn load_library_task(&mut self, append: bool) -> Task<Message> {
        let Some(session) = self.session.clone() else {
            return Task::none();
        };
        self.restore_library_browse();
        if append && self.lib_loading {
            return Task::none();
        }
        let mut query = MediaLibraryQuery {
            parent_id: self.lib_parent_id.clone(),
            search_term: (!self.lib_search.trim().is_empty())
                .then(|| self.lib_search.trim().to_string()),
            sort: self.lib_sort,
            kind_filter: self.lib_kind,
            status_filter: self.lib_status,
            year: self.lib_year.trim().parse().ok(),
            start_index: 0,
            limit: PAGE_SIZE,
        };
        let key = query_key(&self.library.scope, &query);
        let changed = self.library.key != key;
        let first = self.library.key.is_empty();
        let mut tasks = Vec::new();
        if changed {
            self.lib_items.clear();
            self.lib_total = 0;
            self.lib_selected.clear();
            if !first {
                self.library.scroll = 0.0;
                self.library.restore_count = PAGE_SIZE;
            }
            self.library.key = key.clone();
            if let Some(cached) = snapshot(&self.storage, &key) {
                tasks.extend(self.queue_images_for(&cached.items, 440));
                self.lib_items = cached.items;
                self.lib_total = cached.total;
            }
        }
        if append {
            query.start_index = self.lib_items.len();
        } else {
            // Refresh the entire loaded prefix so pagination and the visible anchor stay coherent.
            query.limit = self
                .lib_items
                .len()
                .max(self.library.restore_count)
                .clamp(PAGE_SIZE, 100_000);
            if matches!(self.page, Page::Tab(Tab::Library)) {
                self.library.restoring = true;
                self.current_scroll_y = self.library.scroll;
                self.motion.main_scroll.jump_to(self.library.scroll);
                tasks.push(scroll_to(self.library.scroll));
            }
        }
        self.lib_loading = true;
        self.library.generation = self.library.generation.wrapping_add(1);
        let ticket = Ticket {
            generation: self.library.generation,
            key,
            start: query.start_index,
            append,
        };
        let client = self.client.clone();
        tasks.push(Task::perform(
            async move {
                client
                    .fetch_items(&session, &query)
                    .await
                    .map(|p| (p.items, p.total_count))
                    .map_err(|e| e.to_string())
            },
            move |result| Message::LibraryLoaded(ticket.clone(), result),
        ));
        self.persist_library_browse();
        Task::batch(tasks)
    }

    pub(crate) fn apply_library(
        &mut self,
        ticket: Ticket,
        result: Result<(Vec<MediaItem>, usize), String>,
    ) -> Task<Message> {
        if ticket.generation != self.library.generation
            || ticket.key != self.library.key
            || self
                .session
                .as_ref()
                .is_none_or(|s| scope(s) != self.library.scope)
        {
            return Task::none();
        }
        self.lib_loading = false;
        let (items, total) = match result {
            Ok(value) => value,
            Err(e) => {
                self.library.restoring = false;
                return self.handle_api_err(
                    if self.lib_items.is_empty() {
                        "媒体库查询失败"
                    } else {
                        "后台刷新失败，已保留缓存"
                    },
                    e,
                );
            }
        };
        let mut tasks = self.queue_images_for(&items, 440);
        if ticket.append {
            if ticket.start != self.lib_items.len() {
                return Task::none();
            }
            let mut ids: HashSet<_> = self.lib_items.iter().map(|i| i.id.clone()).collect();
            self.lib_items
                .extend(items.into_iter().filter(|i| ids.insert(i.id.clone())));
        } else {
            let anchor = self
                .motion
                .reveals
                .first_visible(&format!("library/{}/grid/", self.library.key));
            let y = preserve_anchor(
                &self.lib_items,
                &items,
                self.library.scroll,
                self.window_size.width,
                self.settings.card_width_px,
                anchor.as_deref(),
            );
            if items != self.lib_items {
                self.lib_items = items;
            }
            let restore_scroll = self.library.restoring || (y - self.library.scroll).abs() > 0.5;
            self.library.scroll = y;
            if restore_scroll && matches!(self.page, Page::Tab(Tab::Library)) {
                self.current_scroll_y = y;
                self.motion.main_scroll.jump_to(y);
                tasks.push(scroll_to(y));
            }
            self.library.restoring = false;
        }
        self.lib_total = total;
        self.lib_selected
            .retain(|id| self.lib_items.iter().any(|item| &item.id == id));
        let saved = Snapshot {
            items: self
                .lib_items
                .iter()
                .take(MAX_ITEMS)
                .map(clean_item)
                .collect(),
            total,
            saved_ms: now_millis() as u64,
        };
        if let Ok(json) = serde_json::to_string(&saved) {
            let _ = self
                .storage
                .cache_put(&ticket.key, &format!("{:020}", saved.saved_ms), &json);
            let _ = self.storage.prune_library_cache(
                128,
                &format!("{:020}", saved.saved_ms.saturating_sub(MAX_AGE_MS)),
            );
        }
        self.cache_count = self.storage.cache_count().unwrap_or(0);
        self.persist_library_browse();
        Task::batch(tasks)
    }
}
fn scroll_to(y: f32) -> Task<Message> {
    iced::widget::operation::scroll_to(
        iced::widget::Id::new("main_scroll"),
        iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
    )
}

/// Keep the first visible row's surviving media in place when server order changes.
fn preserve_anchor(
    old: &[MediaItem],
    new: &[MediaItem],
    y: f32,
    width: f32,
    card_width: f32,
    visible_id: Option<&str>,
) -> f32 {
    if y <= 230.0 || old.is_empty() {
        return y;
    }
    let avail = crate::views::shell::browse_avail_width(width);
    let grid = crate::views::cards::GridLayout::compute(avail, card_width);
    let title_h = if grid.card_w > 210.0 { 21.0 } else { 19.0 };
    let stride = (grid.card_w / 0.62).round() + title_h + 38.0 + grid.gap_y;
    let index = visible_id
        .and_then(|id| old.iter().position(|item| item.id == id))
        .unwrap_or_else(|| {
            (((y - 230.0) / stride).floor() as usize * grid.cols).min(old.len() - 1)
        });
    for (offset, item) in old[index..].iter().enumerate() {
        if let Some(next) = new.iter().position(|n| n.id == item.id) {
            return (y
                + (next as isize / grid.cols as isize
                    - (index + offset) as isize / grid.cols as isize) as f32
                    * stride)
                .max(0.0);
        }
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_items_strip_auth_and_signed_playback_paths() {
        let item = MediaItem {
            image_uri: Some(
                "https://user:secret@example.test/cover?api_key=secret&tag=abc&token=secret#secret"
                    .parse()
                    .unwrap(),
            ),
            source_path: Some("https://example.test/play?token=secret".into()),
            media_sources: vec![Default::default()],
            ..Default::default()
        };
        let json = serde_json::to_string(&clean_item(&item)).unwrap();
        assert!(!json.contains("secret"));
        assert!(json.contains("tag=abc"));
        assert!(clean_item(&item).media_sources.is_empty());
    }
}
