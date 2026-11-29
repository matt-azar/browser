mod bookmarks;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, Window,
    WindowEvent,
};

const DEFAULT_CHROME_HEIGHT: f64 = 78.0;

struct TabRec {
    label: String,
    title: String,
    url: String,
}

struct Inner {
    tabs: HashMap<u64, TabRec>,
    order: Vec<u64>,
    active: Option<u64>,
    chrome_height: f64,
}

struct AppState {
    next_id: AtomicU64,
    inner: Mutex<Inner>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TabDto {
    id: u64,
    title: String,
    url: String,
    home: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    tabs: Vec<TabDto>,
    active: Option<u64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LoadingEvt {
    id: u64,
    loading: bool,
}

fn snapshot(state: &AppState) -> Result<Snapshot, String> {
    let inner = state.inner.lock().map_err(|e| e.to_string())?;
    let tabs = inner
        .order
        .iter()
        .filter_map(|id| {
            inner.tabs.get(id).map(|tab| TabDto {
                id: *id,
                title: display_title(&tab.title, &tab.url),
                url: display_url(&tab.url),
                home: is_newtab_url(&tab.url),
            })
        })
        .collect();
    Ok(Snapshot {
        tabs,
        active: inner.active,
    })
}

fn display_url(url: &str) -> String {
    if is_newtab_url(url) {
        String::new()
    } else {
        url.to_string()
    }
}

fn display_title(title: &str, url: &str) -> String {
    if title.trim().is_empty() || is_newtab_url(url) {
        "New Tab".into()
    } else {
        title.to_string()
    }
}

fn is_newtab_url(url: &str) -> bool {
    url.is_empty()
        || url == "newtab"
        || url == "about:blank"
        || url == "about:newtab"
        || url.contains("newtab.html")
}

fn parse_webview_url(url: Option<String>) -> Result<WebviewUrl, String> {
    match url {
        None => Ok(WebviewUrl::App("newtab.html".into())),
        Some(u) if is_newtab_url(&u) => Ok(WebviewUrl::App("newtab.html".into())),
        Some(u) => {
            let parsed = tauri::Url::parse(&u).map_err(|e| e.to_string())?;
            Ok(WebviewUrl::External(parsed))
        }
    }
}

fn content_rect(window: &Window, chrome_h: f64) -> Result<(LogicalPosition<f64>, LogicalSize<f64>), String> {
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let width = size.width as f64 / scale;
    let height = ((size.height as f64 / scale) - chrome_h).max(0.0);
    Ok((
        LogicalPosition::new(0.0, chrome_h),
        LogicalSize::new(width, height),
    ))
}

fn emit_snapshot(app: &AppHandle, state: &AppState) {
    if let Ok(snap) = snapshot(state) {
        let _ = app.emit("browser://snapshot", snap);
    }
}

fn update_tab_url(app: &AppHandle, id: u64, url: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    {
        let Ok(mut inner) = state.inner.lock() else {
            return;
        };
        if let Some(tab) = inner.tabs.get_mut(&id) {
            tab.url = url.to_string();
            if is_newtab_url(url) {
                tab.title = "New Tab".into();
            }
        }
    }
    emit_snapshot(app, &state);
}

fn update_tab_title(app: &AppHandle, id: u64, title: String) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    {
        let Ok(mut inner) = state.inner.lock() else {
            return;
        };
        if let Some(tab) = inner.tabs.get_mut(&id) {
            if !is_newtab_url(&tab.url) {
                tab.title = title;
            }
        }
    }
    emit_snapshot(app, &state);
}

fn layout(window: &Window, state: &AppState) -> Result<(), String> {
    let (chrome_h, active, labels) = {
        let inner = state.inner.lock().map_err(|e| e.to_string())?;
        let labels: Vec<(u64, String)> = inner
            .order
            .iter()
            .filter_map(|id| inner.tabs.get(id).map(|t| (*id, t.label.clone())))
            .collect();
        (inner.chrome_height, inner.active, labels)
    };
    let (pos, size) = content_rect(window, chrome_h)?;
    for (id, label) in labels {
        let Some(wv) = window.get_webview(&label) else {
            continue;
        };
        let _ = wv.set_position(pos);
        let _ = wv.set_size(size);
        if Some(id) == active {
            let _ = wv.show();
        } else {
            let _ = wv.hide();
        }
    }
    Ok(())
}

fn show_only(window: &Window, state: &AppState, id: u64) -> Result<(), String> {
    {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        inner.active = Some(id);
    }
    layout(window, state)
}

fn webview_for(app: &AppHandle, state: &AppState, id: u64) -> Result<tauri::Webview, String> {
    let label = {
        let inner = state.inner.lock().map_err(|e| e.to_string())?;
        inner
            .tabs
            .get(&id)
            .map(|t| t.label.clone())
            .ok_or_else(|| format!("unknown tab {id}"))?
    };
    app.get_webview(&label)
        .ok_or_else(|| format!("webview {label} missing"))
}

fn create_tab_inner(app: &AppHandle, url: Option<String>) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let label = format!("tab-{id}");
    let window = app.get_window("main").ok_or("main window missing")?;
    let chrome_h = state
        .inner
        .lock()
        .map_err(|e| e.to_string())?
        .chrome_height;
    let (pos, size) = content_rect(&window, chrome_h)?;
    let stored_url = url.clone().unwrap_or_else(|| "newtab".into());
    let webview_url = parse_webview_url(url)?;

    let app_nav = app.clone();
    let app_title = app.clone();
    let app_load = app.clone();

    let builder = WebviewBuilder::new(label.clone(), webview_url)
        .on_navigation({
            let app = app_nav.clone();
            move |nav_url| {
                update_tab_url(&app, id, nav_url.as_str());
                true
            }
        })
        .on_document_title_changed(move |_wv, title| {
            update_tab_title(&app_title, id, title);
        })
        .on_page_load(move |_wv, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            let _ = app_load.emit(
                "browser://loading",
                LoadingEvt {
                    id,
                    loading,
                },
            );
            update_tab_url(&app_load, id, payload.url().as_str());
        });

    window
        .add_child(builder, pos, size)
        .map_err(|e| e.to_string())?;

    {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        inner.tabs.insert(
            id,
            TabRec {
                label,
                title: "New Tab".into(),
                url: stored_url,
            },
        );
        inner.order.push(id);
        inner.active = Some(id);
    }

    layout(&window, &state)?;
    let snap = snapshot(&state)?;
    let _ = app.emit("browser://snapshot", snap.clone());
    Ok(snap)
}

fn close_tab_inner(app: &AppHandle, id: u64) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let (label, was_active, fallback) = {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        let Some(tab) = inner.tabs.remove(&id) else {
            return snapshot(&state);
        };
        inner.order.retain(|tab_id| *tab_id != id);
        let was_active = inner.active == Some(id);
        let fallback = if was_active {
            inner.order.last().copied()
        } else {
            inner.active
        };
        inner.active = fallback;
        (tab.label, was_active, fallback)
    };

    if let Some(wv) = app.get_webview(&label) {
        let _ = wv.close();
    }

    if state.inner.lock().map_err(|e| e.to_string())?.order.is_empty() {
        return create_tab_inner(app, None);
    }

    if was_active {
        if let Some(window) = app.get_window("main") {
            if let Some(next) = fallback {
                show_only(&window, &state, next)?;
            }
        }
    }

    let snap = snapshot(&state)?;
    let _ = app.emit("browser://snapshot", snap.clone());
    Ok(snap)
}

fn switch_tab_inner(app: &AppHandle, id: u64) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let window = app.get_window("main").ok_or("main window missing")?;
    {
        let inner = state.inner.lock().map_err(|e| e.to_string())?;
        if !inner.tabs.contains_key(&id) {
            return Err(format!("unknown tab {id}"));
        }
    }
    show_only(&window, &state, id)?;
    let snap = snapshot(&state)?;
    let _ = app.emit("browser://snapshot", snap.clone());
    Ok(snap)
}

fn cycle_tab_inner(app: &AppHandle, delta: i32) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let next = {
        let inner = state.inner.lock().map_err(|e| e.to_string())?;
        if inner.order.is_empty() {
            return snapshot(&state);
        }
        let active = inner.active.unwrap_or(inner.order[0]);
        let idx = inner.order.iter().position(|id| *id == active).unwrap_or(0) as i32;
        let len = inner.order.len() as i32;
        let next_idx = ((idx + delta) % len + len) % len;
        inner.order[next_idx as usize]
    };
    switch_tab_inner(app, next)
}

fn active_id(state: &AppState) -> Result<u64, String> {
    state
        .inner
        .lock()
        .map_err(|e| e.to_string())?
        .active
        .ok_or_else(|| "no active tab".into())
}

fn focus_omnibox(app: &AppHandle) {
    if let Some(wv) = app.get_webview("main") {
        let _ = wv.set_focus();
    }
    let _ = app.emit("browser://focus-omnibox", ());
}

#[tauri::command]
async fn bootstrap(app: AppHandle) -> Result<Snapshot, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let empty = state
            .inner
            .lock()
            .map_err(|e| e.to_string())?
            .order
            .is_empty();
        if empty {
            create_tab_inner(&app, None)
        } else {
            snapshot(&state)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_tab(app: AppHandle, url: Option<String>) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || create_tab_inner(&app, url))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn close_tab(app: AppHandle, id: u64) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || close_tab_inner(&app, id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn switch_tab(app: AppHandle, id: u64) -> Result<Snapshot, String> {
    switch_tab_inner(&app, id)
}

#[tauri::command]
fn cycle_tab(app: AppHandle, delta: i32) -> Result<Snapshot, String> {
    cycle_tab_inner(&app, delta)
}

#[tauri::command]
fn navigate(app: AppHandle, url: String) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let id = active_id(&state)?;
    match parse_webview_url(Some(url.clone()))? {
        WebviewUrl::External(parsed) => {
            webview_for(&app, &state, id)?.navigate(parsed).map_err(|e| e.to_string())?;
        }
        WebviewUrl::App(_) => {
            return create_tab_inner(&app, None);
        }
        _ => {
            webview_for(&app, &state, id)?
                .eval(format!("window.location.href = {url:?}"))
                .map_err(|e| e.to_string())?;
        }
    }
    update_tab_url(&app, id, &url);
    snapshot(&state)
}

#[tauri::command]
fn go_back(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let id = active_id(&state)?;
    webview_for(&app, &state, id)?
        .eval("window.history.back()")
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn go_forward(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let id = active_id(&state)?;
    webview_for(&app, &state, id)?
        .eval("window.history.forward()")
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reload(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let id = active_id(&state)?;
    webview_for(&app, &state, id)?
        .reload()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_bookmarks(store: tauri::State<bookmarks::Store>) -> Result<bookmarks::Library, String> {
    let library = store.0.lock().map_err(|e| e.to_string())?;
    Ok(library.clone())
}

#[tauri::command]
fn add_bookmark(
    app: AppHandle,
    store: tauri::State<bookmarks::Store>,
    title: String,
    url: String,
    on_bar: bool,
) -> Result<bookmarks::Library, String> {
    let mut library = store.0.lock().map_err(|e| e.to_string())?;
    library.ensure_folder();
    library.add(title, url, on_bar)?;
    bookmarks::save(&app, &library)?;
    Ok(library.clone())
}

#[tauri::command]
fn remove_bookmark(
    app: AppHandle,
    store: tauri::State<bookmarks::Store>,
    id: u64,
) -> Result<bookmarks::Library, String> {
    let mut library = store.0.lock().map_err(|e| e.to_string())?;
    if !library.remove(id) {
        return Err(format!("unknown bookmark {id}"));
    }
    bookmarks::save(&app, &library)?;
    Ok(library.clone())
}

#[tauri::command]
fn toggle_current_bookmark(app: AppHandle) -> Result<bookmarks::Library, String> {
    let state = app.state::<AppState>();
    let store = app.state::<bookmarks::Store>();
    let id = active_id(&state)?;
    let (title, url) = {
        let inner = state.inner.lock().map_err(|e| e.to_string())?;
        let tab = inner
            .tabs
            .get(&id)
            .ok_or_else(|| format!("unknown tab {id}"))?;
        if is_newtab_url(&tab.url) {
            return Err("open a page before bookmarking".into());
        }
        (tab.title.clone(), tab.url.clone())
    };

    let mut library = store.0.lock().map_err(|e| e.to_string())?;
    library.ensure_folder();
    if let Some(existing) = library.find_by_url(&url).map(|bookmark| bookmark.id) {
        library.remove(existing);
    } else {
        library.add(title, url, true)?;
    }
    bookmarks::save(&app, &library)?;
    let next = library.clone();
    drop(library);
    let _ = app.emit("browser://bookmarks", next.clone());
    Ok(next)
}

#[tauri::command]
fn set_chrome_height(app: AppHandle, height: f64) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        inner.chrome_height = height.max(1.0);
    }
    if let Some(window) = app.get_window("main") {
        layout(&window, &state)?;
    }
    Ok(())
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let new_tab = MenuItem::with_id(app, "new_tab", "New Tab", true, Some("CmdOrCtrl+T"))?;
    let close_tab = MenuItem::with_id(app, "close_tab", "Close Tab", true, Some("CmdOrCtrl+W"))?;
    let focus = MenuItem::with_id(app, "focus_omnibox", "Focus Address Bar", true, Some("CmdOrCtrl+L"))?;
    let bookmark = MenuItem::with_id(
        app,
        "bookmark_page",
        "Bookmark This Page",
        true,
        Some("CmdOrCtrl+D"),
    )?;
    let reload = MenuItem::with_id(app, "reload", "Reload", true, Some("CmdOrCtrl+R"))?;
    let back = MenuItem::with_id(app, "back", "Back", true, Some("Alt+Left"))?;
    let forward = MenuItem::with_id(app, "forward", "Forward", true, Some("Alt+Right"))?;
    let next = MenuItem::with_id(app, "next_tab", "Next Tab", true, Some("CmdOrCtrl+Tab"))?;
    let prev = MenuItem::with_id(app, "prev_tab", "Previous Tab", true, Some("CmdOrCtrl+Shift+Tab"))?;

    let file = Submenu::with_items(app, "File", true, &[&new_tab, &close_tab, &focus, &bookmark])?;
    let view = Submenu::with_items(app, "View", true, &[&reload, &back, &forward, &next, &prev])?;
    Menu::with_items(app, &[&file, &view])
}

fn handle_menu(app: &AppHandle, id: &str) {
    let app = app.clone();
    let id = id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let result = match id.as_str() {
            "new_tab" => create_tab_inner(&app, None).map(|_| ()),
            "close_tab" => {
                let state = app.state::<AppState>();
                match active_id(&state) {
                    Ok(tab_id) => close_tab_inner(&app, tab_id).map(|_| ()),
                    Err(err) => Err(err),
                }
            }
            "focus_omnibox" => {
                focus_omnibox(&app);
                Ok(())
            }
            "bookmark_page" => toggle_current_bookmark(app.clone()).map(|_| ()),
            "reload" => reload(app.clone()),
            "back" => go_back(app.clone()),
            "forward" => go_forward(app.clone()),
            "next_tab" => cycle_tab_inner(&app, 1).map(|_| ()),
            "prev_tab" => cycle_tab_inner(&app, -1).map(|_| ()),
            _ => Ok(()),
        };
        if let Err(err) = result {
            eprintln!("menu action {id} failed: {err}");
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            next_id: AtomicU64::new(1),
            inner: Mutex::new(Inner {
                tabs: HashMap::new(),
                order: Vec::new(),
                active: None,
                chrome_height: DEFAULT_CHROME_HEIGHT,
            }),
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            create_tab,
            close_tab,
            switch_tab,
            cycle_tab,
            navigate,
            go_back,
            go_forward,
            reload,
            set_chrome_height,
            list_bookmarks,
            add_bookmark,
            remove_bookmark,
            toggle_current_bookmark
        ])
        .setup(|app| {
            let library = bookmarks::load(app.handle());
            app.manage(bookmarks::Store(Mutex::new(library)));
            let handle = app.handle().clone();
            let menu = build_menu(&handle)?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, event| {
                handle_menu(app, event.id().as_ref());
            });

            if let Some(window) = app.get_window("main") {
                let handle = handle.clone();
                window.on_window_event(move |event| {
                    if matches!(
                        event,
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
                    ) {
                        if let (Some(window), Some(state)) =
                            (handle.get_window("main"), handle.try_state::<AppState>())
                        {
                            let _ = layout(&window, &state);
                        }
                    }
                });
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
