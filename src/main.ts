import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { resolveInput } from "./url.ts";

type Tab = {
  id: number;
  title: string;
  url: string;
  home: boolean;
};

type Bookmark = {
  id: number;
  title: string;
  url: string;
};

type Library = {
  bar: Bookmark[];
  folder: { id: number; title: string; bookmarks: Bookmark[] };
};

type Snapshot = {
  tabs: Tab[];
  active: number | null;
};

type LoadingEvt = {
  id: number;
  loading: boolean;
};

const tabList = document.querySelector("#tab-list") as HTMLDivElement;
const omnibox = document.querySelector("#omnibox") as HTMLInputElement;
const chromeEl = document.querySelector("#chrome") as HTMLElement;
const newTabBtn = document.querySelector("#new-tab") as HTMLButtonElement;
const backBtn = document.querySelector("#back") as HTMLButtonElement;
const forwardBtn = document.querySelector("#forward") as HTMLButtonElement;
const reloadBtn = document.querySelector("#reload") as HTMLButtonElement;
const toolbar = document.querySelector("#toolbar") as HTMLFormElement;
const winMinBtn = document.querySelector("#win-min") as HTMLButtonElement;
const winMaxBtn = document.querySelector("#win-max") as HTMLButtonElement;
const winCloseBtn = document.querySelector("#win-close") as HTMLButtonElement;
const tabDrag = document.querySelector("#tab-drag") as HTMLElement;
const appWindow = getCurrentWindow();
const bookmarksEl = document.querySelector("#bookmarks") as HTMLElement;
const bookmarksFolderBtn = document.querySelector("#bookmarks-folder") as HTMLButtonElement;
const bookmarkBar = document.querySelector("#bookmark-bar") as HTMLDivElement;
const bookmarkFolderList = document.querySelector("#bookmark-folder-list") as HTMLDivElement;
const bookmarkAddBtn = document.querySelector("#bookmark-add") as HTMLButtonElement;
const bookmarkForm = document.querySelector("#bookmark-form") as HTMLFormElement;
const bookmarkTitleInput = document.querySelector("#bookmark-title") as HTMLInputElement;
const bookmarkUrlInput = document.querySelector("#bookmark-url") as HTMLInputElement;
const bookmarkWhere = document.querySelector("#bookmark-where") as HTMLSelectElement;
const bookmarkPageBtn = document.querySelector("#bookmark-page") as HTMLButtonElement;

let snapshot: Snapshot = { tabs: [], active: null };
let library: Library = { bar: [], folder: { id: 0, title: "Bookmarks", bookmarks: [] } };
let folderOpen = false;

function normalizeBookmarkUrl(url: string): string | null {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      return null;
    }
    return parsed.toString();
  } catch {
    return null;
  }
}

function findBookmarkForUrl(url: string): Bookmark | undefined {
  const normalized = normalizeBookmarkUrl(url);
  if (!normalized) {
    return undefined;
  }
  return [...library.bar, ...library.folder.bookmarks].find(
    (bookmark) => bookmark.url === normalized,
  );
}

function activeTab(): Tab | undefined {
  return snapshot.tabs.find((tab) => tab.id === snapshot.active);
}

function renderTabs() {
  tabList.replaceChildren();
  for (const tab of snapshot.tabs) {
    const el = document.createElement("button");
    el.type = "button";
    el.className = tab.id === snapshot.active ? "tab active" : "tab";
    el.role = "tab";
    el.title = tab.title;

    const title = document.createElement("span");
    title.className = "tab-title";
    title.textContent = tab.title;

    const close = document.createElement("button");
    close.type = "button";
    close.className = "tab-close";
    close.title = "Close tab";
    close.setAttribute("aria-label", "Close tab");
    close.textContent = "×";
    close.addEventListener("click", (event) => {
      event.stopPropagation();
      void invoke("close_tab", { id: tab.id });
    });

    el.append(title, close);
    el.addEventListener("click", () => {
      void invoke("switch_tab", { id: tab.id });
    });
    el.addEventListener("auxclick", (event) => {
      if (event.button === 1) {
        event.preventDefault();
        void invoke("close_tab", { id: tab.id });
      }
    });
    tabList.append(el);
  }

  const active = activeTab();
  if (document.activeElement !== omnibox) {
    omnibox.value = active?.url ?? "";
  }
}

function homeActive(): boolean {
  return activeTab()?.home ?? false;
}

function bookmarkButton(bookmark: Bookmark): HTMLDivElement {
  const el = document.createElement("div");
  el.className = "bookmark";

  const open = document.createElement("button");
  open.type = "button";
  open.className = "bookmark-title";
  open.title = bookmark.url;
  open.textContent = bookmark.title;
  open.addEventListener("click", () => {
    void invoke("navigate", { url: bookmark.url });
  });

  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "bookmark-remove";
  remove.title = "Remove bookmark";
  remove.setAttribute("aria-label", "Remove bookmark");
  remove.textContent = "×";
  remove.addEventListener("click", () => {
    void invoke<Library>("remove_bookmark", { id: bookmark.id }).then(applyLibrary);
  });

  el.append(open, remove);
  return el;
}

function renderPageBookmarkButton() {
  const tab = activeTab();
  const canBookmark = Boolean(tab && !tab.home && normalizeBookmarkUrl(tab.url));
  const existing = tab ? findBookmarkForUrl(tab.url) : undefined;
  bookmarkPageBtn.disabled = !canBookmark;
  bookmarkPageBtn.classList.toggle("active", Boolean(existing));
  bookmarkPageBtn.setAttribute("aria-pressed", String(Boolean(existing)));
  bookmarkPageBtn.title = existing ? "Remove bookmark" : "Bookmark this page";
  bookmarkPageBtn.setAttribute(
    "aria-label",
    existing ? "Remove bookmark" : "Bookmark this page",
  );
}

function renderBookmarks() {
  const home = homeActive();
  bookmarksEl.hidden = !home;
  if (!home) {
    folderOpen = false;
    bookmarkForm.hidden = true;
  }
  bookmarksFolderBtn.textContent = library.folder.title;
  bookmarksFolderBtn.setAttribute("aria-expanded", String(folderOpen));
  bookmarkFolderList.hidden = !home || !folderOpen;

  bookmarkBar.replaceChildren();
  for (const bookmark of library.bar) {
    bookmarkBar.append(bookmarkButton(bookmark));
  }

  bookmarkFolderList.replaceChildren();
  if (library.folder.bookmarks.length === 0) {
    const empty = document.createElement("span");
    empty.id = "bookmark-empty";
    empty.textContent = "Folder is empty";
    bookmarkFolderList.append(empty);
  } else {
    for (const bookmark of library.folder.bookmarks) {
      bookmarkFolderList.append(bookmarkButton(bookmark));
    }
  }

  renderPageBookmarkButton();
}

function applyLibrary(next: Library) {
  library = next;
  renderBookmarks();
  void reportChromeHeight();
}

async function applySnapshot(next: Snapshot) {
  snapshot = next;
  renderTabs();
  renderBookmarks();
}

async function toggleCurrentPageBookmark() {
  try {
    const next = await invoke<Library>("toggle_current_bookmark");
    applyLibrary(next);
  } catch {
    // Ignore when the active tab is not a bookmarkable page.
  }
}

async function reportChromeHeight() {
  const height = chromeEl.getBoundingClientRect().height;
  await invoke("set_chrome_height", { height });
}

function isTypingTarget(target: EventTarget | null): boolean {
  return target === omnibox;
}

window.addEventListener("DOMContentLoaded", async () => {
  winMinBtn.addEventListener("click", () => {
    void appWindow.minimize();
  });
  winMaxBtn.addEventListener("click", () => {
    void appWindow.toggleMaximize();
  });
  winCloseBtn.addEventListener("click", () => {
    void appWindow.close();
  });
  tabDrag.addEventListener("dblclick", () => {
    void appWindow.toggleMaximize();
  });

  newTabBtn.addEventListener("click", () => {
    void invoke("create_tab");
  });
  backBtn.addEventListener("click", () => {
    void invoke("go_back");
  });
  forwardBtn.addEventListener("click", () => {
    void invoke("go_forward");
  });
  reloadBtn.addEventListener("click", () => {
    void invoke("reload");
  });
  bookmarkPageBtn.addEventListener("click", () => {
    void toggleCurrentPageBookmark();
  });

  bookmarksFolderBtn.addEventListener("click", () => {
    folderOpen = !folderOpen;
    bookmarkForm.hidden = true;
    renderBookmarks();
    void reportChromeHeight();
  });
  bookmarkAddBtn.addEventListener("click", () => {
    bookmarkForm.hidden = !bookmarkForm.hidden;
    folderOpen = false;
    renderBookmarks();
    if (!bookmarkForm.hidden) {
      bookmarkTitleInput.focus();
    }
    void reportChromeHeight();
  });
  bookmarkForm.addEventListener("submit", (event) => {
    event.preventDefault();
    const url = resolveInput(bookmarkUrlInput.value);
    if (!url || !/^https?:\/\//.test(url)) {
      bookmarkUrlInput.focus();
      return;
    }
    void invoke<Library>("add_bookmark", {
      title: bookmarkTitleInput.value,
      url,
      onBar: bookmarkWhere.value === "bar",
    }).then((next) => {
      bookmarkTitleInput.value = "";
      bookmarkUrlInput.value = "";
      bookmarkForm.hidden = true;
      if (bookmarkWhere.value === "folder") {
        folderOpen = true;
      }
      applyLibrary(next);
    });
  });

  toolbar.addEventListener("submit", (event) => {
    event.preventDefault();
    const url = resolveInput(omnibox.value);
    if (url) {
      void invoke("navigate", { url });
      omnibox.blur();
    }
  });

  document.addEventListener("keydown", (event) => {
    const meta = event.metaKey || event.ctrlKey;
    if (meta && event.key.toLowerCase() === "t") {
      event.preventDefault();
      void invoke("create_tab");
    } else if (meta && event.key.toLowerCase() === "w") {
      event.preventDefault();
      if (snapshot.active != null) {
        void invoke("close_tab", { id: snapshot.active });
      }
    } else if (meta && event.key.toLowerCase() === "l") {
      event.preventDefault();
      omnibox.focus();
      omnibox.select();
    } else if (meta && event.key.toLowerCase() === "r") {
      event.preventDefault();
      void invoke("reload");
    } else if (meta && event.key.toLowerCase() === "d") {
      event.preventDefault();
      void toggleCurrentPageBookmark();
    } else if (meta && event.key === "Tab") {
      event.preventDefault();
      void invoke("cycle_tab", { delta: event.shiftKey ? -1 : 1 });
    } else if (event.altKey && event.key === "ArrowLeft") {
      event.preventDefault();
      void invoke("go_back");
    } else if (event.altKey && event.key === "ArrowRight") {
      event.preventDefault();
      void invoke("go_forward");
    } else if (event.key === "Escape" && isTypingTarget(event.target)) {
      omnibox.blur();
    }
  });

  await listen<Snapshot>("browser://snapshot", (event) => {
    void applySnapshot(event.payload);
  });
  await listen("browser://focus-omnibox", () => {
    omnibox.focus();
    omnibox.select();
  });
  await listen<LoadingEvt>("browser://loading", (event) => {
    if (event.payload.id === snapshot.active) {
      omnibox.classList.toggle("loading", event.payload.loading);
    }
  });
  await listen<Library>("browser://bookmarks", (event) => {
    applyLibrary(event.payload);
  });

  const initial = await invoke<Snapshot>("bootstrap");
  library = await invoke<Library>("list_bookmarks");
  await applySnapshot(initial);
  await reportChromeHeight();

  new ResizeObserver(() => {
    void reportChromeHeight();
  }).observe(chromeEl);
});
