use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: u64,
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: u64,
    pub title: String,
    pub bookmarks: Vec<Bookmark>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub next_id: u64,
    pub bar: Vec<Bookmark>,
    pub folder: Folder,
}

pub struct Store(pub std::sync::Mutex<Library>);

pub fn load(app: &AppHandle) -> Library {
    let path = bookmarks_path(app);
    let mut library = match path.as_ref().and_then(|path| fs::read_to_string(path).ok()) {
        Some(raw) => serde_json::from_str(&raw).unwrap_or_else(|_| Library::empty()),
        None => Library::empty(),
    };
    library.ensure_folder();
    library
}

pub fn save(app: &AppHandle, library: &Library) -> Result<(), String> {
    let path = bookmarks_path(app).ok_or("could not resolve the bookmarks folder")?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let raw = serde_json::to_string_pretty(library).map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| e.to_string())
}

fn bookmarks_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    Some(dir.join("bookmarks").join("bookmarks.json"))
}

impl Library {
    pub fn empty() -> Self {
        Self {
            next_id: 1,
            bar: Vec::new(),
            folder: Folder {
                id: 0,
                title: "Bookmarks".into(),
                bookmarks: Vec::new(),
            },
        }
    }

    pub fn ensure_folder(&mut self) {
        if self.folder.id == 0 {
            self.folder.id = self.alloc_id();
        }
        if self.folder.title.trim().is_empty() {
            self.folder.title = "Bookmarks".into();
        }
    }

    pub fn add(&mut self, title: String, url: String, on_bar: bool) -> Result<Bookmark, String> {
        let url = normalize_url(&url)?;
        let title = {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                url.clone()
            } else {
                trimmed.to_string()
            }
        };
        let bookmark = Bookmark {
            id: self.alloc_id(),
            title,
            url,
        };
        if on_bar {
            self.bar.push(bookmark.clone());
        } else {
            self.folder.bookmarks.push(bookmark.clone());
        }
        Ok(bookmark)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.bar.len() + self.folder.bookmarks.len();
        self.bar.retain(|bookmark| bookmark.id != id);
        self.folder.bookmarks.retain(|bookmark| bookmark.id != id);
        self.bar.len() + self.folder.bookmarks.len() != before
    }

    pub fn find_by_url(&self, url: &str) -> Option<&Bookmark> {
        let Ok(normalized) = normalize_url(url) else {
            return None;
        };
        self.bar
            .iter()
            .chain(self.folder.bookmarks.iter())
            .find(|bookmark| bookmark.url == normalized)
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }
}

fn normalize_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    let parsed = tauri::Url::parse(url).map_err(|_| "enter a full http or https address".to_string())?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed.to_string()),
        _ => Err("only http and https bookmarks are allowed".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_to_bar_and_folder_and_removes() {
        let mut library = Library::empty();
        library.ensure_folder();
        let bar = library
            .add("Example".into(), "https://example.com".into(), true)
            .unwrap();
        let folder = library
            .add("".into(), "https://duckduckgo.com".into(), false)
            .unwrap();
        assert_eq!(library.bar.len(), 1);
        assert_eq!(library.folder.bookmarks.len(), 1);
        assert_eq!(library.folder.bookmarks[0].title, "https://duckduckgo.com/");
        assert!(library.remove(bar.id));
        assert!(library.bar.is_empty());
        assert!(library.remove(folder.id));
        assert!(library.folder.bookmarks.is_empty());
        assert!(!library.remove(folder.id));
    }

    #[test]
    fn rejects_non_http_urls() {
        let mut library = Library::empty();
        assert!(library.add("x".into(), "javascript:alert(1)".into(), true).is_err());
        assert!(library.add("x".into(), "not a url".into(), true).is_err());
    }

    #[test]
    fn finds_existing_bookmark_by_url() {
        let mut library = Library::empty();
        library
            .add("Example".into(), "https://example.com/".into(), true)
            .unwrap();
        assert!(library.find_by_url("https://example.com").is_some());
        assert!(library.find_by_url("https://missing.example").is_none());
    }
}
