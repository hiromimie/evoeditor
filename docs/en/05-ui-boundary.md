# 05. Boundary types (evo-ui)

[English](05-ui-boundary.md) | [日本語](../05-ui-boundary.md)

> This is an English translation of the Japanese document [../05-ui-boundary.md](../05-ui-boundary.md). If the two differ, the Japanese version is correct (ADR-0073).

This document defines the types exchanged between the core and the frontends (TUI, GUI). The boundary is defined neither by cells nor by pixels, but by a logical view model (ADR-0006). The core outputs "what to show", and the frontend decides "how to draw it". Frontends do not call the core directly; they go through `Host`, the entry point in evo-ui (ADR-0035).

Status legend: **Confirmed** / **Proposed** / **Not started**. Items in this document are **Proposed** unless stated otherwise.

## 1. Principles

| # | Principle |
|---|---|
| B1 | Boundary types contain no cell coordinates, pixels or color values. Positions are logical positions (byte positions in the document, or line and grapheme column), and appearance is expressed by semantic names (style IDs) |
| B2 | evo-ui depends on no external crates. serde is added as an optional feature (used for serialized tests, remote execution, and control from AI agents) |
| B3 | Boundary types have a contract version number `CONTRACT_VERSION`, split into major and minor. Major is raised for changes that break compatibility, minor for additions, and the paid version's nightly build detects breakage. Only the types for frontends (evo-ui) are covered; effects and events for services (evo-core) are not (ADR-0006, ADR-0002, ADR-0035, ADR-0037. Confirmed) |
| B4 | The core builds view models only for the visible range, on request from the frontend. It never builds a view model of the whole document |
| B5 | The same input sequence gives the same view model in the TUI, the GUI and headless (as long as the measurement trait is the same). This is checked by tests |
| B6 | Strings in the view model (text ranges, virtual text, shell text) contain no control characters (C0, C1, DEL). Control characters in the text are shown with virtual text and the `ControlChar` decoration (§4.4). evo-tui checks every character once more just before writing to the terminal (ADR-0031. Confirmed) |
| B7 | Frontends use only evo-ui's `Host` trait and do not know evo-core or evo-app. evo-app holds the implementation of `Host`, and assembly is done in bins (ADR-0035. Confirmed) |
| B8 | Boundary enums (`Event`, `Effect`, kinds of decorations, shell elements, and so on) carry `#[non_exhaustive]`. Frontends ignore kinds they do not know, or draw them with a default look. The public CI runs cargo-semver-checks (ADR-0040. Confirmed) |

## 2. How the core is called

### 2.1 Host (evo-ui)

**Confirmed** (ADR-0035). The entry point as seen from the frontend. evo-app implements it.

```rust
// Pseudocode showing the concept. Names are decided at implementation time.
// evo-ui
pub trait Host {
    /// Pass queued input together (an empty list is fine). The implementation first feeds
    /// job results and shell notifications into the Core, then input in order of arrival.
    /// Returns only effects for the frontend, with Redraw merged into one.
    fn handle(&mut self, events: Vec<Event>) -> Vec<Effect>;
    /// The view model for the visible range (§4).
    fn view(&mut self, request: &ViewRequest) -> ViewModel;
    /// The layout of the whole screen (§7).
    fn shell(&mut self) -> ShellModel;
}

/// Wakes the frontend's loop from evo-app's threads. The frontend creates it and passes it to bins.
pub trait Waker: Send + Sync {
    fn notify(&self);
}
```

- The frontend waits for input or `Waker::notify`, passes all queued input to `handle`, and then draws once if there is a `Redraw` (02 §3.2).
- Measurement (cell width for the TUI, actual font measurements for the GUI) is passed from the frontend to evo-app when bins assembles them. It is not an argument of `Host` (because evo-ui does not depend on evo-layout).
- `Host`, like the boundary types, is part of evo-ui's public API, and the paid version may use it (ADR-0040).

### 2.2 Core and Env (evo-core)

**Confirmed** (ADR-0028, ADR-0035). The `Env` and `LayoutQuery` traits are placed in evo-core (the measurement types are in evo-layout) and are not serialized with the boundary types. `LayoutQuery` is not registered with the core; evo-app puts it in `Env` and passes it every time.

```rust
// Pseudocode showing the concept. Names are decided at implementation time.
// evo-core
impl Core {
    fn new(settings: Settings, capabilities: Capabilities) -> Core;
    fn handle(&mut self, event: CoreEvent, env: &Env) -> Vec<CoreEffect>;
    fn view(&self, request: &ViewRequest, env: &Env) -> ViewModel;
    fn shell(&self) -> ShellModel;
}

enum CoreEvent  { Ui(evo_ui::Event), Service(ServiceEvent) }    // §3.1, §3.2
enum CoreEffect { Ui(evo_ui::Effect), Service(ServiceEffect) }  // §6.1, §6.2

struct Env<'a> {
    layout: &'a dyn LayoutQuery, // wrapping and display columns. evo-app builds it from evo-layout and the measurement
    now: Instant,                // time is also passed in from outside the core (to keep tests deterministic)
}
```

- The core has neither a loop nor threads. Only evo-app (evo-testkit in tests) calls `Core`.
- Operations that depend on display, such as moving up and down on screen or "go to start of display line", query `env.layout`.

### 2.3 Workspace, Document, View, focus

**Confirmed** (ADR-0035).

| Element | Content | Notes |
|---|---|---|
| Core | Holds one whole workspace | A Core is not created per document |
| `Document` (`DocumentId`) | Text, undo history, save state, the record from opening (04 §4), version number | Undo is per document. The version number increases monotonically with every edit (02 §3.3) |
| `View` (`ViewId`) | The ID of the document shown, selection and cursor, scroll anchor (§4.3), sticky column | When the same document is shown split, each view can have its own cursor |
| Focus | Where input goes (a view, an input field, a confirmation, a menu) | Key input resolves the keymap in the context of what has focus |

v0.1 uses one document and one view (ADR-0020). They are held by ID so that the types do not change with tabs and splits (v0.2). How v0.2 holds them is in §2.5.

### 2.4 Implementation of LayoutQuery and caching

| Item | Content | Grounds |
|---|---|---|
| Where it is implemented | evo-app. It wraps evo-layout's wrapping and the measurement received from the frontend | ADR-0035 |
| Cache | Wrap results may be cached. The key is the document, logical line, line version number (§4.2), width and display settings (tab width, ambiguous width). It is invalidated when the line version number changes | ADR-0040 |
| Limit | The cache holds up to a few screens, and the limit can be changed in the settings. For very long lines, wrap markers (ADR-0033) are used and only the visible range is computed | ADR-0039, ADR-0033 |
| Agreement | The frontend also splits into display lines with the same evo-layout and measurement, so the core's queries and the drawing agree (B5) | ADR-0006 |
| How the measurement is passed (v0.6.31. **Proposed**) | A function that makes a `LayoutQuery` from the settings (`LayoutFactory`) is passed in `layout` of `AppOptions`. If it is not passed, terminal cell widths are used. When the settings are reloaded, evo-app makes it again. When the font size or the screen scale changes, the side that runs the frontend calls `App::reset_layout`. Making it again also discards remembered widths (the column for moving up and down, the widths of table columns) | ADR-0114 |

### 2.5 Multiple documents, tabs, splits (v0.2)

**Confirmed** (ADR-0053). The types of §2.3 are used as they are, and state that was held once in the Core in v0.1 is split per document, view and pane.

#### 2.5.1 How the workspace is held

| Element | Content | Notes |
|---|---|---|
| Document table | `DocumentId` to `Document` | A document no longer referenced by any view is removed from the table at once and its memory returned (NFR-206) |
| View table | `ViewId` to `View` | One tab is one view. Views have a kind: a document view (§2.3) or a diff view (§2.6) |
| Pane (`PaneId`) | The order of tabs (a list of view IDs) and the front tab | A pane is a leaf of the split tree. The same document is never put in two tabs of the same pane (trying to open it brings that tab to the front) |
| Split tree | Nodes have an orientation (left-right / top-bottom) and a list of children; leaves are panes | No screen coordinates are held (B1). v0.2 only splits equally (§2.5.4), so no ratios are held. Ratios are added as integer per-mille values in the version that adds operations to change them (added in v0.6.9. §2.13) |
| Focus | The front pane and the view in it. If an input field, confirmation, menu or palette is open, that (§2.3) | |

- Opening the same document in two panes creates two views. Cursor and scroll are per view; text and undo are shared by the document (ADR-0035).
- View IDs are not reused. Events and job results that point to a closed view's ID are discarded.
- Adding the pane ID to `Resize`, panes and tabs in the shell model (§7.1), and the columns of the diff view (§2.6) change the boundary types for frontends. Boundary types stay 0.x until the GUI prototype (ADR-0048), so even changes that break compatibility raise the minor of `CONTRACT_VERSION` and are recorded (0.1 to 0.2; B3's major starts at 1.0). v0.3 adds the status bar language (§7.3) and the file tree (§2.7), so it becomes 0.3.

#### 2.5.2 Where state that was single in the Core in v0.1 goes

| State | v0.1 | Where in v0.2 | Reason |
|---|---|---|---|
| Screen size (rows and width) | One in the Core | **Per pane**. The frontend measures each pane's size and sends `Resize` per pane (§3.1) | The width of the tab bar and dividers differs between TUI and GUI, so the drawing side measures |
| Search conditions and replacement string | One in the Core | **One per workspace** (find next works with the same conditions in any document) | The same behavior as typical editors |
| Search matches and the counting job | One in the Core | **Per document** (shared by two views of the same document) | Matches are determined by the text and version number |
| Whether matches are highlighted, the starting point of search-as-you-type | One in the Core | **Per view** | Depends on the cursor position |
| Pending saves, the last load and save requests, saves waiting behind a save job | One in the Core | **Per document** | One save job per document (ADR-0029) |
| Purpose of jobs and timers | Some had no document | All carry the ID of their target document (or view) | So results return to the right document |
| The temporary diff view and the selection before opening it (`main_doc` and so on) | One in the Core | Removed. Diffs open in tabs as the diff view of §2.6 | You can use other tabs while looking at a diff |
| Input field, confirmation, menu, help, Notice | One in the Core | Still one per workspace. However, input fields and confirmations carry **the ID of their target view (or document)** | Only one is shown in front of the screen |
| Recovery candidates, exit request | One in the Core | Still one per workspace | |

#### 2.5.3 Tabs

| Situation | Behavior |
|---|---|
| Opening a file | Open it in a new tab to the right of the current tab in the front pane. If it is already open in that pane, bring that tab to the front. v0.1's "ask about saving before opening" is gone (04 §8.3) |
| Several files on the command line | Open all of them in tabs and bring the first file to the front (replaces "only the first one" in 04 §8.1) |
| New | Open a new unnamed document in a tab (`file.new`) |
| Closing a tab | If no other view shows that document and it has unsaved changes, ask "Save / Don't save / Cancel" (the same as 04 §8.6). If it is loading, cancel the load |
| Closing the last tab of a pane | Close the pane and remove it from the split tree. If it is the last tab of the last pane in the workspace, open one empty unnamed document (do not exit) |
| Tab names | The file name. When the same name appears more than once, add parent folder names until they can be told apart. Marks for unsaved and read-only are added |
| Documents with external changes (04 §5.6) | If in a background tab, only add a mark; the prompt is shown when that tab is brought to the front |

- On exit (`app.quit`), unsaved documents are brought to the front one by one and asked about (04 §8.6).
- The order of tabs and the list of files are not carried over to the next start (session restore is outside the v0.2 scope).
- The TUI shows a row of tabs above a pane only when the pane has two or more tabs, or when the screen is split. Tabs on the left and right are omitted so that the front tab fits. A one-column divider is placed between left and right panes. Mouse operations on tabs (click to switch) were added in v0.6.9 (§2.13).

#### 2.5.4 Splits

| Situation | Behavior |
|---|---|
| Splitting | Open the front view's document in a new view in a new pane. The orientation is left-right (`view.split_right`) or top-bottom (`view.split_down`). The new pane takes half of the current pane |
| Moving between panes | To the next or previous pane (`view.focus_next`, `view.focus_previous`). Moving by direction (up, down, left, right) needs position calculations, so it is not included in v0.2 |
| Pane sizes | Equal at first. Operations to change ratios (keys and mouse) were added in v0.6.9 (§2.13) |
| Closing a pane | `view.close_pane`. Closes its tabs one by one (with the same prompts as closing a tab) |

### 2.6 Diff view (composite view)

**Confirmed** (ADR-0040, ADR-0053). A side-by-side diff is expressed as one view with several source documents. The paid version's three-way merge can also be expressed with the same type with three source documents.

| Item | Content |
|---|---|
| Source documents | A list of document IDs (two in v0.2: left is the old side, right the new side). When comparing with the saved content, the saved content is made as **a read-only unnamed document**, discarded when the diff view is closed |
| Alignment | The result of the diff job (imara-diff) is held as a list of aligned lines (left line, right line, or a line where one side is blank). The result carries both version numbers it was based on. When it becomes stale, the diff job is issued again after editing stops (proposal: 300 ms) |
| Display form | Toggle between side-by-side (default) and inline (a single column as in v0.1) (`diff.toggle_layout`). The diff view does not wrap |
| Scroll anchor | The number of the aligned line. Left and right move together by the same line number. Horizontal scrolling is also aligned between left and right |
| Selection and cursor | Held per source document, and the view holds which side the cursor is on. Only sides that are not read-only can be edited (the right side when comparing with the saved content; both when comparing files) |
| In-line diff | For each pair of changed lines, compare by grapheme (one character at a time for Japanese. FR-503). A run of half-width letters, digits and `_` is compared as one word, and if it changed, the whole word is shown (v0.6.22. Confirmed, ADR-0104). Computed only for the visible range and shown with the `DiffInline` decoration. If a line exceeds the NFR-205 limit, no in-line diff is shown |
| Hunk operations | Move to the next and previous hunk (`diff.next_hunk`, `diff.previous_hunk`). Take the current hunk from left to right (`diff.apply_hunk`), or revert the right to match the left (`diff.revert_hunk`). Both are one edit to the editable side and can be undone |
| View model | The `ViewModel` of the diff view has columns (a list of lines per source document), and the lines of the columns are aligned by aligned lines. Blank lines are expressed as virtual lines (§4.2). Each column has its own line number gutter |

- **Scope of the v0.2 implementation** (2026-12-17, confirmed. On 2026-12-18 the user chose "defer to a later version"): of the table above, the following were made in v0.2: toggling between side-by-side (default) and inline (`diff.toggle_layout`), scrolling by aligned lines, in-line diff (by grapheme; computed in the diff job for pairs of lines up to 10,000 bytes), moving between hunks (F7, Shift+F7; context `diff`), and the operation that makes a hunk match the left. The following were deferred to a later version: direct editing inside the diff view and a cursor per source document (the v0.2 diff view is a read-only copy, and editing is done in the source document's tab), and automatic re-comparison after editing stops (comparison is redone after hunk operations).
- In v0.2's comparisons (with saved content, with a file that is not open), the left side cannot be edited, so `diff.apply_hunk` and `diff.revert_hunk` both mean "make the right hunk match the left". In the version that adds comparisons where the left is also editable (between open documents), `diff.apply_hunk` is split into taking from right to left.
- **Made in v0.4** (ADR-0056, confirmed): the two items deferred above are made.
  - Direct editing: on the editable side of the diff view, you can type directly. Edits go into the source document and appear at once in the source document's tab too (another view of the same document; the same treatment as splitting in §2.5.4). Cursor and selection are held per source document (as in the table above). Typing on a read-only side does nothing and reports it.
  - Automatic re-comparison: 300 ms after editing stops, compare again in a background job ("Alignment" in the table above). Until then, the previous result is mapped through change sets and shown. Documents over 2 MB (the same as ADR-0055) are not compared again automatically; use `diff.refresh`.
  - Add comparison between open documents (`diff.with_document`). Both sides are editable, so `diff.apply_hunk` is split into `diff.take_left` (take the left content into the right) and `diff.take_right` (take the right content into the left). In comparisons where only one side is editable, the existing `diff.apply_hunk` and `diff.revert_hunk` are used as they are.
  - Git diffs (§2.8) are also shown in the same view.
  - Details decided in implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18):
    - Edits that change the number of lines (typing a line ending, deleting lines, pasting, and so on) and undo and redo are compared again immediately, without waiting 300 ms. Edits that do not change the number of lines fix the copied lines immediately and are compared again in the background after 300 ms.
    - Typing on a line that is the same on both sides (an unchanged line) goes into the right document. Typing on a left line (a deleted line) is possible only when the left is also a document (`diff.with_document`).
    - In comparisons where only one side is editable, `diff.apply_hunk`, `diff.revert_hunk` and `diff.take_left` all mean "make the right hunk match the left". `diff.take_right` can be used only when the left is a document.
- The diff view opens as one of the tabs and can be closed like other tabs. v0.1's `view.close_diff` means the same as "close the diff tab".
- Choosing "Show diff" in the external change prompt (04 §5.1) opens this view. Swap recovery (04 §6) does too.

### 2.7 File tree (v0.3)

**Confirmed** (ADR-0054). Open one folder and show a tree in the left pane (FR-403). The tree's state is held by the Core's workspace, and reading and watching folder contents is done by evo-workspace and evo-platform (jobs and shell notifications).

| Item | Content |
|---|---|
| Root | One opened folder. Multiple roots are not supported. Opened with `evoeditor <folder>` (04 §8.3) or with the keyless command `file.open_folder` (argument `path`; asked in an input field if missing). Opening another folder replaces the root, and open tabs stay as they are |
| Display | A pane on the left of the screen. Placed outside the split tree (§2.5.1), fixed to the left of the editing panes. The width is the setting `tree.width` (default 30 columns). Ctrl+B (`tree.toggle`) shows and hides it. When shown, focus moves to the tree |
| Focus | Moving between panes with F6 and Shift+F6 includes the tree when shown (tree → editing panes). Esc returns from the tree to the previous editing pane |
| Reading | When a folder is expanded, only its contents are read by a job (not recursive). While reading, a "Loading" row is shown. If one folder has more than 10,000 items (proposal), the rest are put together in one "N more" row |
| Order | Folders first, then files. Names in case-insensitive order. Numbers are ordered by value |
| What is hidden | Names in the setting `tree.exclude` (default `[".git"]`). .gitignore is handled in v0.4 ("Delete, move, .gitignore, drive list" below) |
| Links | Symbolic links and junctions are shown with a mark. They can be expanded, but those pointing outside the root say so |
| OneDrive and the like | Told apart by attributes without opening the contents, so they do not trigger downloads on their own (06 §3.2) |
| Watching | Only expanded folders are watched, non-recursively (the same `Watcher` as 04 §5.6). In places that cannot be watched, they are reread when the tree gets focus and with `tree.refresh` |
| Opening | Enter opens in a tab of the front editing pane. If already open, that tab is brought to the front (§2.5.1) |
| New | `tree.new_file`, `tree.new_folder`. Created with a name asked in an input field, in the selected row's folder (the parent if it is a file). If the same name exists, nothing is created and this is reported. A new file is opened in a tab |
| Rename | `tree.rename` (F2 in the tree). Renaming the file of an open document also changes the document's path (unsaved changes are kept). Renaming a folder also changes the paths of documents under it |
| Revealing the front tab's file | `tree.reveal_active`. Expands down to the front document's file and selects it. Does nothing if it is outside the root |
| Delete and move | v0.4 ("Delete, move, .gitignore, drive list" below) |

- Tree rows are passed not as a view model but as elements of the shell model (§7.1). Only the visible rows are passed, and the frontend sends how many rows can be shown with `TreeResize` (§3.1). The control character rules of §4.4 also apply to row names.
- The key context of the tree is `tree` (§3.5). Ctrl, Alt and function key combinations without a binding in `tree` are resolved with the `editor` bindings (so Ctrl+S, F6, Ctrl+Q and the like work from the tree too). Typing, pasting and IME do nothing in the tree.
- Details decided in implementation (v0.3 implementation. **Confirmed**, checked by the user on 2026-12-18):
  - Ctrl+B: if the tree is not shown, show it and move focus to it; if shown without focus, move focus to it; if it has focus, hide it. If no folder has been opened yet, open the current directory at the time evoeditor was started as the root, without asking (v0.6.9. ADR-0088). Other folders are opened with `file.open_folder`. Only when the current directory is not known, ask in an input field as `file.open_folder` does.
  - When a file is opened with Enter in the tree, focus moves to the editing pane. It also moves when the editing pane is clicked with the mouse. Mouse operations in the tree are not included in v0.3.
  - Esc is `tree.leave` (return from the tree to the editing pane). Movement is `tree.up`, `tree.down`, `tree.page_up`, `tree.page_down`, `tree.home`, `tree.end`.
  - Watching happens only while the tree is shown.
  - When the path chosen with Ctrl+O is a folder, that folder also becomes the root. A tab that became empty then is closed if the pane has other tabs.
- Operations that change the root (added in v0.3.0. **Confirmed**, decided by the user on 2026-12-18):
  - `tree.parent` (Backspace and Alt+↑ in the tree): make the folder one level up the root, and select the row of the previous root folder. At the top of a drive (`D:\`, `/` on Linux), do nothing and report it. Also shown in the "View" menu.
  - Ctrl+O in the tree is `file.open_folder` (asks in an input field pre-filled with the root path). Entering `D:\` or the like makes another drive the root. Ctrl+O in an editing pane opens a file as before.
  - Backspace and Alt+↑ were chosen because Windows Terminal does not take them, and they can be pressed on a laptop without Fn. Choosing from a list of drives comes in v0.4.
  - `tree.set_root` (Alt+↓ in the tree. Added in v0.4.8, addendum to ADR-0065): make the selected row's folder (the parent if it is a file) the root. Whether the tree is shown and has focus stays as it is. Does nothing if it is the same as the current root. Does nothing while the drive list is shown (in the list, Enter makes a drive the root). Also shown in the "View" menu.
- Delete, move, .gitignore, drive list (v0.4. ADR-0056, **Confirmed**):
  - .gitignore: the ignore crate reads `.gitignore`, `.git/info/exclude`, Git's global excludes and `.ignore`. Matching items are not hidden but shown dimmed (style `tree.ignored`). Setting `tree.show_ignored` (default true) to false hides them. The decision is shared with project-wide search (04 §7.2). `tree.exclude` always hides, as before.
  - Delete: `tree.delete` (Delete in the tree). Ask once for confirmation, then send to the recycle bin (06 §6.7). In places without a recycle bin (network drives, removable drives, and so on), show "it will be deleted permanently" and confirm. Folders are sent with their contents. If the file of an open document is deleted, the tab is kept in a "file removed" state (the same as 04 §5.1; unsaved changes are not lost).
  - Move and copy: Ctrl+X (`tree.cut`), Ctrl+C (`tree.copy`) and Ctrl+V (`tree.paste`) in the tree. Pasting goes into the selected row's folder (the parent if it is a file). There is also `tree.move`, which takes a path. If the same name exists, nothing is overwritten and this is reported. Within the same volume, items are moved by renaming. Moving to another volume copies, compares size and hash (xxh3), and only when they match sends the original to the recycle bin. If it fails partway, the copy is deleted and the original kept. If the file of an open document is moved, the document's path is updated too (the same as rename).
  - When the terminal takes Ctrl+V first (v0.6.11. **Confirmed**, addendum to ADR-0090. The default of Windows Terminal): the key does not arrive; the text of the clipboard arrives as a paste. If the clipboard has no text, nothing arrives. So `tree.cut` and `tree.copy` also write the path to the clipboard (two or more are quoted and put on one line, up to 4,000 bytes), and when a paste of the same text arrives in the tree, it is treated as `tree.paste`. A different text is text copied elsewhere or a file dropped on the terminal, so nothing is pasted, and this is reported.
  - Details decided in implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18): rows matched by .gitignore are shown in gray. The input for `tree.move` is the destination path including the name (relative paths are from the source folder). Linked folders are refused rather than copied with their contents (so things outside the root are not copied).
  - Drive list: `tree.drives`. `tree.parent` at the top of a drive (Backspace, Alt+↑) also shows the list (replacing v0.3's "do nothing and report it"). The list is shown in the tree pane, and Enter makes that drive the root. On Windows, the drive letter and kind (fixed, removable, network, CD, and so on) are shown first, and labels are read by a background job (so drives that do not respond do not freeze the editor). Drives without media (an empty CD and the like) are shown dimmed. On Linux, `/`, `$HOME`, and the mounts under `/mnt` and `/media` are shown.

#### 2.7.1 File manager operations (v0.6.5)

**Confirmed** (ADR-0084). All new default keys work only in the context `tree`.

- Organizing so things are easy to find:
  - Context menu `tree.context_menu` (Ctrl+K ., Shift+F10, right mouse click). It shows only the items usable for the selected row (file, folder, drive list, two or more marks), each with its key on the right. Built as a floating element (§7.2).
  - Menu heading "Tree(T)" (§7.1.1).
  - When focused, a key guide on the tree's bottom row, similar to the list tabs (§2.8.1) (for example `Ctrl+K . Menu  F2 Rename  Delete Recycle`). What does not fit the width is left out.
  - New: Ctrl+N for `tree.new_file`, Ctrl+K N for `tree.new_folder`. Writing `a/b/c.txt` as the name (also `\` on Windows) creates the intermediate folders too. Ctrl+N outside the tree is still a new document.
  - Duplicate `tree.duplicate` (Ctrl+K D): copies into the same folder as "name (2).ext". If that exists, (3), (4), and so on. Never overwrites.
  - Copy path `tree.copy_path` (Ctrl+K C): shows a box to choose "full path", "path relative to the root", or "name only", and writes it to the clipboard (OSC 52 inside SSH. 06 §5). With marks, the entries are separated by newlines.
  - Display toggles: `tree.toggle_ignored` (toggles the setting `tree.show_ignored`), `tree.toggle_hidden` (names starting with `.` and items with the Windows hidden attribute. Setting `tree.show_hidden`, default true, the same as now). No keys; from the menu and the palette. The toggle is not written to the settings file and lasts only for that run.
  - F5 and Ctrl+K R for reload `tree.refresh`. Collapse all `tree.collapse_all` (Ctrl+K ←). Width `tree.wider`, `tree.narrower` (Ctrl+K Shift+→, Ctrl+K Shift+←. 4 columns at a time, from 16 to half the screen). The width is kept in the session (ADR-0063).
- Selecting and acting on many:
  - Marks: `tree.mark` (Space) toggles a mark on the row (the selection stays on that row). `tree.mark_up`, `tree.mark_down` (Shift+↑, Shift+↓) extend the marks. `tree.mark_all` (Ctrl+A) marks everything in the same folder as the selected row. Esc clears the marks first if there are any; otherwise it returns to the editor as before. Marked rows get `*` at the head and a color (`tree.marked`).
  - With marks, delete, cut, copy, copy path, move, Git stage, unstage, and discard changes, and compare (when two) act on all marked rows. Without marks, only the selected row. Changing the root clears the marks. Duplicate acts only on the selected row.
  - The bulk Git operations are `tree.git_stage`, `tree.git_unstage`, and `tree.git_discard` (no keys; from the context menu and the palette). A folder means everything under it. Discarding shows the count and the first 10 items and asks once, and discards only unstaged changes (untracked files go to the recycle bin, conflicts are left out, and the old content is kept in local history).
  - Bulk deletion shows the count and the names of the first 10 items and asks once.
  - Jump by first letters: typing letter keys moves to the next visible row whose name starts with the typed string (case and full-width/half-width alphanumerics are not distinguished). Typing more extends the string; after a 1-second pause it starts over. Characters committed by the Japanese input method are used too. If nothing matches, the status bar says so.
  - Open while staying in the tree `tree.peek`: → on a file row opens it and keeps the focus in the tree. Opening another file with → replaces the earlier tab opened by `tree.peek` if it has not been edited (so tabs do not pile up). Editing that tab or opening it again with Enter makes it a normal tab.
  - When the same name exists (paste, move): shows the first name and the number of clashing items, and asks once "keep with a new name (adds (2))", "overwrite (the old version goes to the recycle bin)", "skip", or "cancel". The chosen handling applies to all clashing items. Folders are not merged; the same question is asked. If the old version cannot be sent to the recycle bin, nothing is overwritten and this is reported.
  - Undo `tree.undo` (Ctrl+Z, only while the tree has focus): undoes one of the last rename, move, or new done in the tree. Up to the last 10 in a run. If something already exists at the place to restore, the item was changed outside, or a new file is not empty, it does not undo and says so. Delete and copy are not undone (restore deletions from the OS recycle bin).
  - Mouse: click to select, double-click to open, wheel to scroll, right-click for the context menu, clicking the marker at the head of a folder row to expand and collapse. Moving by drag is not added. Even where the terminal uses right-click for paste, the context menu can be opened with keys.
  - Showing focus (decided after trying it on a PC): when the tree has focus, the first line (root name) becomes a band, the background changes, and the selected row is bright. Without focus, the background is darker and the selected row is subdued. In the `terminal` theme (16 colors), the first line and the selected row are reversed with focus, and the selected row is underlined without focus. Styles: `ui.tree.focused`, `ui.tree.title.focused`, `ui.tree.selected.inactive` (§5.4). In v0.6.10, the fill is only on the selected row, and the root name becomes a light band (§5.5). In `terminal`, both are reversed as before.
- Order, progress, and stopping of operations (v0.6.11. **Confirmed**, ADR-0090):
  - File operations from the tree (create, rename, copy, move, overwrite, trash, delete permanently, undo) run one at a time, in the order requested. An operation on several items runs as one job.
  - When it takes longer than 0.3 seconds, the status bar shows it in the form `Copying 12/340 a.txt (Ctrl+K Q to stop)`. If operations are waiting behind it, their number is shown too. For large files (16 MB or more), the percentage is also shown. When there is only one item (such as copying one folder), the number of files copied so far is shown instead of the number of items.
  - Stop `tree.stop` (Ctrl+K Q. Also works outside the tree): stops the current operation at the next break, and discards the operations waiting behind it. Copying a large file stops partway too. Half-written files and folders are removed. Finished items stay as they are. For a move to another volume, everything from checking the copy to removing the source is one item, and if it is stopped partway the source is kept. When no operation is running, it says so.
  - Copying over an existing item, and moving over one on another volume, first copy to a temporary name, and then send the existing item to the trash and take its place. If it is stopped or fails partway, the existing item remains.
  - When items with the same name in different folders are pasted together into one place, the second and later ones get a number.
  - If "Wait, then quit" was chosen on exit and something failed or could not go to the trash, the editor does not exit and says so.
  - After an operation on several items, the number finished is reported once. If there are failures, the number of failures and the reason of the first one are shown. If some items cannot go to the trash, it asks once at the end, for all of them, whether to delete them permanently.
  - Folders are also reread only once after an operation on several items.
- Rename together `tree.rename_many` (v0.6.11. **Confirmed**, ADR-0090):
  - Used from F2 (`tree.rename`) with two or more marks, the context menu, the "Tree" menu, and the palette. With one mark or none, the input field for one name is shown as before.
  - Opens a tab with the names of the marked rows, one per line, in the order of the tree (key context `rename_list`). Only the names are shown, and the folders do not change. Every editing feature works (multiple cursors, replace, undo). It is not saved.
  - Ctrl+Enter or Ctrl+D (`tree.rename_apply`) confirms. To cancel, close the tab. Closing it does not ask about saving. The status bar shows these keys. In this tab, Ctrl+D confirms instead of adding the next match to the selection.
  - Checked before confirming: the number of lines is the same; names are not empty, do not contain `/`, `\`, or control characters, and are not `.` or `..`; they do not duplicate each other in the same folder, or the name of an item that does not change. On Windows, names that differ only in case also count as duplicates. If something does not fit, nothing is changed; the cursor moves to that line and the reason is shown. Spaces before and after a changed name are removed.
  - Only the changed lines are carried out, as one operation. Items are first given a temporary name and then the new one, so `a` and `b` can be swapped. If it fails partway, everything changed is put back. If something could not be put back, its place is shown. On failure the tab stays open and the cursor moves to the line that caused it. On success the tab closes and focus returns to the tree.
  - The paths of open documents are changed too. One `tree.undo` puts everything back.
  - Names with control characters such as line breaks, and names that cannot be turned into text (Linux), cannot be listed, so they are refused.
- Information and navigation:
  - Show in the OS file manager `tree.reveal_in_os` (Ctrl+K E): Explorer on Windows and Finder on macOS, with the row selected. On Linux, the default file manager opens the folder. Open with the default app `tree.open_with_default` (Ctrl+K O; on a folder row, the folder opens in the OS file manager). Both go through the child process gateway (06 §6.3). Where there is no display (inside SSH, or on Linux with neither `DISPLAY` nor `WAYLAND_DISPLAY`) they are dimmed and choosing them explains why. Executables and scripts (a fixed list of extensions, plus extensions in PATHEXT on Windows and files with the execute attribute on Linux and macOS) are refused, not opened. Both the Core and the shell check this.
  - File information `tree.info` (Ctrl+K I): a floating box shows the full path, kind, size, creation and modification times, attributes (read-only, hidden, link and target, cloud only), for text the guessed encoding and line endings (reads the first 64KB; cloud-only files are not read, to avoid downloading them), and the Git status. Times are local. For folders, the item count and total size are counted by a background job (links are not followed; it stops at 1,000,000 items). Pressing Esc in the box shown while counting stops it.
  - Sort `tree.sort`: shows a box to choose name (as now), kind (extension), modification time, or size (`tree.sort_name`, `tree.sort_kind`, `tree.sort_modified`, `tree.sort_size`, and `tree.sort_reverse` to swap ascending and descending). Folders always come first. For time and size, only the attributes of expanded levels are read. The default is the setting `tree.sort` (06 §6.4); an order changed with keys is kept in the session (ADR-0063).
  - Back and forward for the root `tree.back`, `tree.forward` (Ctrl+K [, Ctrl+K ]). Recorded whenever the root changes by parent, set root, choosing a drive or a favorite folder, or opening a folder (during a run, up to 50). Going back selects the row of the previous root.
  - Favorite folders `tree.bookmarks` (Ctrl+K J): in the same pane as the drive list, shows registered folders and recently used roots (10), and Enter makes one the root. `tree.add_bookmark` (the selected folder, or the parent of a file) and `tree.remove_bookmark` (in the list, the selected row; it can also remove a recent folder) are in the menu and the palette. evoeditor writes the registered and recent folders to `bookmarks.toml` in the settings folder (atomically, like the trust list).
- Comparing:
  - `tree.compare` (Ctrl+K =; also in the context menu and the palette): with two marked files, compares the two in the diff view (§2.6). In the visible order, the upper one is the left (older) side and the lower one the right. The right file is opened in a tab (or the open one is used), and once loaded it is compared with the left file (the same way as `diff.with_file`). Without marks and with a document in front, compares that document with the file of the selected row. When there are not exactly two marks, or a file is paired with a folder, this is reported.
  - With two marked folders, opens a list tab comparing the folders (context `folder_compare`). Rows are "left only", "right only", "different", and "same" ("same" is hidden by default; `H` shows it). It first compares size and modification time, and checks the content hash (xxh3) only for items with the same size and different times. Items matched by .gitignore and `tree.exclude` are left out. Only files are compared; empty folders are not shown. Upper and lower case follow the path comparison rules (ADR-0057). Enter (`tree.compare_open`) opens the diff view for a different or identical pair, and opens the file for an item on one side only. R or F5 (`tree.compare_refresh`) compares again. It only reads and never changes files. It stops and reports when the items on both sides exceed 100,000 in total. The comparison runs as a background job, which Esc (`tree.compare_stop`) can cancel. The first line of the list shows the keys, lines 2–3 the left and right folders, and line 4 the counts per kind.

### 2.8 Git (v0.4)

**Confirmed** (ADR-0056). Git status is computed by evo-vcs (gix) in background jobs and passed to the Core as shell notifications (04 §10). v0.4 does not call an external git.

| Item | Content |
|---|---|
| Changed lines (FR-501) | Show three kinds of marks next to line numbers: added, modified, removed (styles `diff.gutter.added`, `diff.gutter.modified`, `diff.gutter.removed`). Compares the unsaved buffer with the index (the staged content). Marks disappear when staged |
| Tree marks | Modified, added (staged), untracked and conflicted are shown by the color of the name and one character at the right edge. Folders only show that they contain changes |
| Status bar | The current branch name (a short hash for a detached HEAD). Not shown outside a Git repository |
| Change list | `git.changes` opens a list tab, split into "Staged changes" and "Unstaged changes". Enter opens the diff view (index vs. working tree for unstaged changes, HEAD vs. index for staged changes), and Space stages and unstages |
| By hunk | `git.stage_hunk` in the diff view (index vs. working tree), `git.unstage_hunk` in the diff view of HEAD vs. index |
| Commit | `git.commit` opens a temporary document for the message in a tab. Ctrl+Enter or Ctrl+D (`git.commit_confirm`; Ctrl+D from v0.4.9, ADR-0066) confirms and closes the tab. Refused when the message is empty or nothing is staged. Reports if there are unsaved documents that are not staged |
| Hooks | Not run. The guidance at the top of the commit document says "Hooks do not run" |
| Name and email | `user.name` and `user.email` in the Git configuration. If missing, refuse and explain how to set them |
| Not included | push, pull, fetch, switching branches, merge, stash (push and fetch come in v0.5) |

- The change list and the commit document can be closed like other tabs. The change list is reread on Git status changes (shell notifications).
- Documents over 2 MB get no changed-line marks (the same as ADR-0055).
- Details decided in implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18):
  - Changed-line marks are shown in one column to the right of the line number as `+` (added), `~` (modified) and `-` (removed; shown on the line after the removed lines). Colors are green, yellow and red, changeable with the theme's `diff.gutter.*`. The line number gutter of the diff view uses the same marks and colors.
  - The branch name in the status bar is shown on the right in the form `git:<name>`.
  - The repository is found by walking up from the opened folder (the tree root). When no folder is open, Git features are not shown (the commands appear dimmed).
  - Tree marks are the color of the name and one character at the right edge: `M` (modified, yellow), `A` (staged new file, green), `?` (untracked, green), `U` (conflicted, red), and `*` for folders (contains changes, yellow). The styles are `tree.git.modified`, `tree.git.added`, `tree.git.untracked`, `tree.git.conflicted`, `tree.git.contains`.
  - v0.6.2 (ADR-0081. Confirmed): Submodule folders show `S` (blue-green, `tree.git.submodule`), and `S*` (yellow, `tree.git.modified`) when their contents changed.
  - The change list tab shows heading rows ("Staged changes (count)", "Unstaged changes (count)") and rows of the form `  M  path` (the one-character kind is `M`, `A`, `D`, `?` or `U`; the path is from the top of the working tree). The key context is `changes` (§3.5). Enter (`git.open_change`) opens the diff, and Space (`git.stage`) stages (unstages on rows of staged changes). Enter on the row of a deleted file reports that it cannot be opened. A full-width space typed while Japanese input is on is treated the same as Space. Pressing Enter or Space on a heading or empty row reports "Choose a file row".
  - `git.stage` and `git.unstage` apply to the current row's file in the change list, and to the front document's file in other tabs.
  - The right side of the diff view between HEAD and the index is a read-only temporary document holding the index content, discarded when the diff view is closed.
  - The key context of the commit document is `commit` (§3.5). Guide lines starting with `# ` are put at the top (commit with Ctrl+Enter; hooks do not run), and lines starting with `#` are removed when committing. On terminals where Ctrl+Enter does not arrive (many Linux terminals, tmux), use Ctrl+D (v0.4.9, ADR-0066). `git.commit_confirm` can also be chosen from the palette.
  - After staging, unstaging or committing, the status, changed lines and Git diff views are re-read.

- **Changes in v0.5** (**Confirmed**, ADR-0069): Git status is obtained with the git on the PC (04 §10.6). The table and details above do not change, except for the following.
  - Hooks: they run. The guide at the top of the commit document says "hooks will run". To skip hooks, use `git.commit_no_verify`.
  - Signing (`commit.gpgsign`) follows the git settings.
  - Not included: pull, switching branches, merge, stash. fetch (`git.fetch`) and push (`git.push`) are added (no default keys; from the menu and palette). pull and the other items left out are added in v0.6 (§2.8.1, ADR-0074).
  - Status display: `git:<name> ↑2 ↓1`. Without git, `git:unsupported`; when not trusted, `git:restricted mode`.

### 2.8.1 Adding Git operations (v0.6)

**Confirmed** (ADR-0074–ADR-0076). The git commands are in 04 §10.7. All of them run only in trusted folders. They are used from the "Git" menu and the palette, and there are also entry keys (Ctrl+K G, Ctrl+Shift+G), letter keys in list tabs, and Ctrl+K digit for conflicts (ADR-0077, ADR-0078, ADR-0080. §3.3). List tabs, like the change list (§2.8), show heading rows and data rows, can be closed, and are reread on Git status changes.

| Item | Content | Version |
|---|---|---|
| "Git" menu | A new menu heading. Holds the change list, commit, fetch, pull, push, branches, stash, history, tags, remotes, and so on. The existing Git commands also move here | v0.6.0 |
| Branch list | `git.branches` opens a list tab. Clicking the branch name in the status bar also opens it. Split into "Local branches" and "Remote branches"; each row shows `*` (the current branch), the name, the difference from upstream `↑2 ↓1`, and the time and subject of the last commit. Context `branches`: Enter switches, F2 renames, Delete deletes, N creates, M merges, F fetches, P pulls (ADR-0077) | v0.6.0 |
| Create a branch | `git.branch_create`. Asks for the name in the input box, creates it, and switches. The start is the row selected in the branch list or the history list, otherwise HEAD | v0.6.0 |
| Switch | `git.switch` (choose in a box) and Enter in the list. For a remote branch, a local branch of the same name is created to track it | v0.6.0 |
| pull | `git.pull`. If local and remote have diverged and git has no setting, ask "Merge", "Rebase", or "Cancel" (04 §10.7.2) | v0.6.0 |
| Merge | `git.merge` always chooses a branch in a box, wherever it is used. M in the branch list (`git.merge_selected`; not shown in the palette) merges the branch on the cursor row into the current branch. The confirmation box says "Merge <branch> into <current branch>". The completion notice also names the branch (ADR-0077) | v0.6.0 |
| Operation in progress | Status bar `git:main|MERGING` and so on. A "Conflicts (count)" heading is added at the top of the change list, listing rows of kind `U`. `git.continue`, `git.abort`, `git.skip` | v0.6.0 |
| Conflict blocks | In the document of a file with conflicts, the marker lines and each side are colored. `conflict.take_ours`, `conflict.take_theirs`, `conflict.take_both`, `conflict.take_base`; F7 and Shift+F7 for the next and previous block (ADR-0076) | v0.6.0 |
| Conflict rows | On a conflict row of the change list, Enter opens the document and Space marks it resolved. `git.take_ours_file`, `git.take_theirs_file`, `git.compare_conflict` | v0.6.0 |
| stash | `git.stash` (asks for a message in the input box; may be empty), `git.stash_include_untracked` (includes untracked files). `git.stashes` opens a list tab. Context `stashes`: Enter shows the contents (the commit contents tab), Delete deletes, A applies, P pops, S stashes (ADR-0077). `git.stash_apply`, `git.stash_pop` | v0.6.0 |
| Discard changes | `git.discard` on a row of the change list (shows a confirmation box; on a staged row, "Unstage and discard"). `git.discard_all` discards all unstaged changes | v0.6.0 |
| amend | `git.commit_amend`. Opens a commit document with the HEAD message. Confirming works like the existing commit document | v0.6.0 |
| Force push | `git.push_force` (shows a confirmation box). When a normal push is refused because the remote is ahead, suggest pull or force push | v0.6.0 |
| Commit contents | A read-only tab. At the top, hash, author, time, parents, message; below, rows of changed files (`M`, `A`, `D`, `R`). Context `commit_view`: Enter on a file row opens a diff view between the parent and that commit (both sides read-only) | v0.6.0 |
| History list | `git.log` (whole repository), `git.log_file` (the current document's file). One row has the graph, short hash, time, author, subject, and ref names (branches and tags, colored). Context `log`: Enter opens the commit contents. On the selected row, `git.branch_create`, `git.tag_create`, `git.checkout_revision`, `git.cherry_pick`, `git.revert`, `git.reset`, and `git.rebase_interactive` (using that row as the base) work. Enter on the last row "… read more" reads the next 500. Keys are Enter, F, N, C, D, R (ADR-0079. Confirmed) | v0.6.1 |
| Compare with a past version | `git.diff_with_revision`. Compares the current document with the version of the chosen commit (chosen in the file history box, or entered as `HEAD~3`, `main`, and so on in the input box) in a diff view. The left is read-only; the right is the current document (editable). The input box starts with `HEAD`. Used on a file history row, it opens that file and compares (ADR-0079. Confirmed) | v0.6.1 |
| blame | `git.blame` shows or hides a column to the left of the line numbers in the current view. Each row shows the short hash, author, and date (only on the first of consecutive rows from the same commit). Uncommitted rows show "Uncommitted". The subject of the cursor row's commit is shown in the status bar. `git.blame_open_commit` opens that commit's contents. The column width is the setting `git.blame_width` (28 columns by default). The column shows "short hash, date, author" in that order, with style `ui.gutter.blame` (ADR-0079. Confirmed) | v0.6.1 |
| Tags | `git.tags` opens a list tab (name, commit, time, annotation message; annotated tags get `@`). `git.tag_create` (asks for a name and a message; with a message, an annotated tag); context `tags`: Enter opens the commit contents, N creates, H pushes, Delete deletes. `git.tag_push`, `git.tag_delete_remote` (asks first). Push and remote deletion use the upstream remote, else `origin`, else the first remote (ADR-0081. Confirmed) | v0.6.2 |
| Remotes | `git.remotes` opens a list tab (name, fetch and push URLs; passwords shown as `***`). `git.remote_add`, `git.remote_rename`, `git.remote_set_url` (the input starts empty); context `remotes`: N adds, E changes the URL, F2 renames, Delete deletes (asks first), F `git.fetch_all` (ADR-0081. Confirmed) | v0.6.2 |
| clone, init | `git.clone` (three fields: URL, parent folder, folder name), `git.init` (the folder selected in the tree, or the root when the tree is hidden; the confirmation box shows the full path; refused inside a repository). Both work without a repository, and "More" in the menu also opens without one (ADR-0081. Confirmed) | v0.6.2 |
| Submodules | Tree mark `S`, change list kind `S`. Enter on an S row in the list moves the tree root to the submodule. `git.submodule_update`, `git.submodule_add`. When the tree root is a submodule, the status bar shows `git:<submodule name>:<branch>` (ADR-0081. Confirmed) | v0.6.2 |
| rebase | `git.rebase` (choose the target branch in a box). `git.rebase_interactive` opens the plan list (context `rebase_todo`; from v0.6.4 a read-only list: P pick, R change the subject, E stop, S squash into the line above, F fixup into the line above (drop the message), D drop, Space cycle, Shift+↑↓ reorder, Ctrl+Z undo, Enter open the commit, Ctrl+D start, Esc cancel. ADR-0083. Confirmed). Outside the history list, the base is asked in an input field (default `@{upstream}` when there is an upstream, else `HEAD~3`). The reword subject is entered with R in the list, and is changed automatically where git stops, then the rebase continues (ADR-0082, ADR-0083) | v0.6.3 |
| cherry-pick, revert, reset | On a row of the history list, `git.cherry_pick`, `git.revert`, `git.reset` (choose `soft`, `mixed`, or `hard` in a confirmation box). `git.undo_last_commit` undoes the last commit and keeps its changes staged. Outside the history list, the commit is asked in an input field. Rewriting pushed commits asks first (ADR-0082. Confirmed) | v0.6.3 |
| Stage all, unstage all | `git.stage_all`, `git.unstage_all`. Pressing Space on a heading row of the change list also stages (unstages) everything under that heading (addendum to ADR-0074) | v0.6.0 |
| Remove untracked files at once | `git.clean`. The confirmation box shows the count and the first few files, which are sent to the recycle bin | v0.6.0 |
| Add to `.gitignore` | `git.ignore`. Works on a row of the change list, a row of the tree, or the current document. Choose "This file", "Same extension", or "This folder" in a box | v0.6.0 |
| Merge method | `git.merge_no_ff`, `git.merge_squash` (chosen the same way as `git.merge`) | v0.6.0 |
| Delete a remote branch | Delete on a remote row of the branch list (`git.branch_delete`; shows a confirmation box) | v0.6.0 |
| Compare ranges | `git.compare_revisions`. Asks for two versions (branch, tag, `HEAD~3`, and so on). Used on a row of the branch list, it compares that row with the current branch. The result is a tab in the same form as the commit contents. The first field may also hold `A..B` or `A...B` (from the fork point). Also works on a history row (ADR-0079. Confirmed) | v0.6.1 |
| Filter the history | `git.log_filter` in the history list tab. Asks for words for message, author, and path in the input box (empty fields are not used). While filtered, the conditions are shown in the tab title | v0.6.1 |
| Ignore whitespace | `diff.toggle_ignore_whitespace` in a diff view. While ignoring, the view title shows "Ignoring whitespace". Hunk and line staging are refused while ignoring (ADR-0079. Confirmed) | v0.6.1 |
| Line-level staging | Select lines in a Git diff view and use `git.stage_lines` (diff of index vs. working tree) or `git.unstage_lines` (diff of HEAD vs. index) | v0.6.1 |
| prune, name and email | Setting `git.fetch_prune`. `git.set_identity` sets the name and email | v0.6.2 |
| Reflog | `git.reflog`. A tab listing the movements of HEAD, newest first. Context `reflog`: Enter shows the contents, N creates a branch, C switches, X resets, T creates a tag. The last row "read more" loads the next 500 (ADR-0086. Confirmed) | v0.6.7 |
| Worktrees | `git.worktrees` opens a list tab (`*` is the current one; locked ones and ones without a folder are marked). Context `worktrees`: Enter moves the tree root there, N adds, Delete removes, L toggles the lock, P cleans up missing ones. Adding asks for the branch and folder in two fields, and then whether to open it. In the history and branch lists, W (adds from the selected row) (ADR-0086. Confirmed) | v0.6.7 |
| Bisect | `git.bisect` opens a tab with the candidates (`>` current, `x` bad, `?` skipped), the remaining count, and the estimated steps. Context `bisect`: N starts, G good, B bad, S skips, X finishes (asks first), Enter shows the contents. In the history, B (starts with that row as the good revision). While in progress, the status bar shows `git:main|BISECTING` (ADR-0086. Confirmed) | v0.6.7 |
| Create patches | `git.patch_create` (two fields: a commit or range, and the folder; E in the history). `git.patch_from_changes` (when there are both staged and unstaged changes, choose which to include) (ADR-0086. Confirmed) | v0.6.7 |
| Apply a patch | `git.patch_apply`. Uses the file selected in the tree or the current document if it is `.patch`, `.diff`, `.mbox`, or `.eml`; otherwise asks in an input box. The confirmation box offers "Apply as commits" and "Apply changes only". If it stops partway, the status bar shows `AM 1/3`, and continue, skip, and abort work (ADR-0086. Confirmed) | v0.6.7 |
| Partial clone | `git.clone_partial`. After the same three fields as clone, choose how much to fetch in a box. Works without a repository (ADR-0086. Confirmed) | v0.6.7 |
| Sparse checkout | `git.sparse` opens a tab listing folders (`[x]` checked out, `[-]` partly, `[ ]` not checked out). Context `sparse`: Space toggles, Enter expands or collapses, Ctrl+D or Ctrl+Enter applies (asks first), X goes back to everything, Esc closes. The working tree does not change until applied (ADR-0086. Confirmed) | v0.6.7 |
| Git LFS | `git.lfs` opens a tab listing tracked patterns and files (`-` means the contents are not local). Context `lfs`: Enter opens, L locks, U unlocks, R other people's locks, T adds a pattern, Delete removes a pattern, P fetches contents, I sets up this repository. `git.lfs_prune` is in the palette only (ADR-0086. Confirmed) | v0.6.7 |

- When Delete, F2, and so on are pressed on a heading or empty row of a list tab, report "Select a row" (same as the change list).
- The first line of a list tab (changes, branches, stashes) shows the keys that work in that context (for example: `Enter switch  N create  M merge  F2 rename  Del delete  F fetch  P pull`). It is made from the current key bindings. The end of the line adds "turn Japanese input off for letter keys". When the cursor is inside a conflict block, the left of the status bar shows `Conflict: Ctrl+K 1 current  Ctrl+K 2 incoming  Ctrl+K 3 both  Ctrl+K 4 base  F7 next` (ADR-0077, ADR-0080). In v0.6.10, `? Actions` is added at the start and F5 and Esc at the end (§3.6).
- When the choices of a confirmation box do not fit on one line, they wrap so that all are visible.
- Git commands that cannot be used now are shown dim in the palette and menus, and choosing one reports why. In an untrusted folder, the trust confirmation (§2.10) is shown (ADR-0077).
- The default button of confirmation boxes is "Cancel" (ADR-0075).
- Styles added: `conflict.marker`, `conflict.ours`, `conflict.base`, `conflict.theirs`, `git.blame`, `git.log.graph`, `git.ref.branch`, `git.ref.remote`, `git.ref.tag`, `tree.git.submodule`.

### 2.9 LSP (v0.5)

**Confirmed** (ADR-0068). Handling of language servers is in 04 §11.

| Item | Content |
|---|---|
| Diagnostic marks | In one column left of the line number, show the most severe diagnostic of the line as `E` (error, red), `W` (warning, yellow) or `i` (information and hint, gray). Underline the range in the text (styles `diagnostic.error`, `diagnostic.warning`, `diagnostic.info`). On terminals that cannot draw underlines, change the text color |
| Diagnostic at cursor | When the cursor is in a diagnostic's range, show its first line on the left of the status display |
| Diagnostic list | `lsp.diagnostics` lists, in a results tab, the diagnostics of open documents and of other files reported by language servers (from v0.6.17. 04 §11.3.3. Confirmed). Enter moves to it, and F5 asks again |
| Diagnostic counts | Shown in the status display as `E2 W5` (not shown when 0) |
| Completion | A floating list below the cursor (above if it does not fit). Up to 10 lines. It appears from the first character of a name (setting `lsp.auto_completion`). Choose with ↑↓, accept with Enter or Tab, close with Esc (it is then not shown automatically until that name is finished). Continuing to type narrows it locally. While the candidate equal to what was typed is selected, Enter is a line break (v0.6.13. 04 §11.3, ADR-0093). The context is `completion` |
| Hover | A floating frame below the cursor. Up to 20 lines. Scroll with PageUp and PageDown |
| Language server state | `lsp.status` shows running language servers, their roots and crash counts. Next to the language name in the status display, show `…` while starting and `!` when stopped |
| Rename list | A results tab of the same form as project-wide replace (`results` context) |

### 2.10 Trust confirmation, update and sign-in screens (v0.5)

**Confirmed** (ADR-0068, ADR-0070, ADR-0071).

- **Trust confirmation**: a confirmation frame in the middle of the screen (`confirm.*`). The heading is "Do you trust this folder?". The body shows the folder path and "If you trust it, git, language servers, tasks and external commands will run in this folder" (tasks and external commands since v0.6.16). The choices are "Trust this folder", "Trust the parent folder (<path>)", "Trust only this time" and "Do not trust". Esc means "Do not trust". When it is shown is in 06 §6.6.
- **Update**: `app.check_update` shows progress in the status display while checking. If there is a new version, the confirmation frame shows the current version, the new version, the first 10 lines of the release notes (as plain text; control characters are shown by the rules of §4), and "Update", "Open the release page" and "Cancel". While downloading it shows progress, and Esc stops it. When done it reports "vX.Y.Z will be used from the next start". If there is no new version, it reports "Up to date (vX.Y.Z)". When installed from a deb or rpm, "Update" is not shown, and the command to install the new package is shown on one line before the release notes (v0.6.12. Confirmed, ADR-0091). When installed with the Windows installer, the screens are the same as for the zip (v0.6.28. ADR-0110).
- **Sign-in**: `github.sign_in` shows the code (8 characters) and `https://github.com/login/device` in the confirmation frame. The code is also copied to the clipboard. It waits until authorized; Esc cancels. When done it reports "Signed in as <login>". `github.status` shows the current login.

### 2.11 Version information (v0.6.6)

**Confirmed** (ADR-0085). `help.about` adds a read-only tab "Version Information" to the editing area and shows the following. The first line is "evoeditor <version>" (the name comes from the product information). Lines are wrapped. If it is already open, that tab is brought to the front. Closing it does not ask to save, and it is not included in session restore (04 §8.7).

| Line | Contents |
|---|---|
| Commit | Short hash and date. "+ uncommitted changes" if there are any. "unknown" if it cannot be found |
| Build | `release` or `debug`, the target (such as `x86_64-pc-windows-msvc`), and the rustc version |
| OS | In the form `Windows 11 (10.0.26100)` or `Ubuntu 24.04 LTS (Linux 6.8.0)` (06 §2) |
| Terminal | The name of the terminal app and the number of colors. The name is looked up in the order `TERM_PROGRAM` (with `TERM_PROGRAM_VERSION`), `WT_SESSION` (Windows Terminal), `TERM` |
| License, repository | The name of the license, and the repository URL |
| Executable, settings folder, swap and log folder | Paths. They may contain the user's name, so they are put together after a blank line and the heading "Locations on this PC" |

Selecting and copying work as in other read-only documents.

The text is made by `about` of evo-app. The executable passes the build information and the "Terminal" line (v0.7.0. Proposed, ADR-0116).

### 2.12 Input fields, notices, the mouse, back and forward (v0.6.8)

**Confirmed** (ADR-0087).

- **Selection in input fields**: a field has one selection. A field with text opens with all of it selected, and typing, pasting, Backspace, and Delete replace it. ←, →, Home, and End clear it; ← goes to its start and → to its end. Ctrl+A selects all. Copy (Ctrl+C) and cut (Ctrl+X) take the selected part if there is one, otherwise the whole field. A field reached with Tab is also fully selected.
  - Path fields that end with a separator (`/`, `\`), and fields that hold `HEAD` to be continued like `HEAD~3`, are not selected and have the cursor at the end. Renaming in the tree selects up to the last extension (all of it for folders and names starting with `.`).
- **Titles of input fields**: a message for each situation is shown (go to line, rename, each Git operation, and so on).
- **Notices**: the latest 100 since startup are kept. `view.notices` lists them in the palette box, newest first. Enter shows that notice again in the panel at the bottom (long text is wrapped and can be read). The same notice in a row is kept as one.
  - If the next notice comes with no key, mouse, or paste input in between, they are considered overlapping. The more serious one stays on screen, followed by "(1 more: Ctrl+K W)". Hidden warnings and errors are counted, and so is information that could not be shown because of a more serious notice. Information replaced by the next information is not counted (notices during an operation often follow each other).
- **Wheel**: over the key list, it scrolls the list. While the palette is open, it moves the selection of candidates (stopping at the ends). The document behind does not move.
- **Number of clicks**: pressing the same place again within 0.5 seconds selects a word on the second click (the same boundaries as Ctrl+D in 04 §2.2; on characters that are not words, a run of the same kind of characters) and a line on the third (with its line ending). Dragging extends by that unit.
- **Past the edge of the screen**: dragging above or below the pane scrolls while selecting, at a speed depending on how many rows past the edge. It keeps scrolling even if the pointer is still, until the button is released or the pointer comes back into the pane. When the pane is at the very top of the screen, the pointer cannot go above it, so a drag that started on a lower row and reaches the top row counts as one row past the edge. It does not scroll sideways.
- **Back and forward**: `cursor.back` and `cursor.forward`. The positions remembered are those before going to a line, searching (in the input field and with F3; for repeated ones, only the starting position), opening by file name, opening a project search result, and going to a definition. Up to 50. Moving somewhere new after going back discards the forward positions.
- **Status text of the change list**: only "read-only", because the first row of the list has the key hints.

### 2.13 The rest of the screen operations (v0.6.9)

**Confirmed** (ADR-0088). Every mouse operation is another way into an operation that can be done with keys.

- **Editing in input fields and the palette**: the palette input can be edited in the same way as an input field (moving the cursor to the middle, selection, Ctrl+A, paste). Both get moving by word (Ctrl+←→), deleting by word (Ctrl+Backspace, Ctrl+Delete; the form that arrives everywhere is Backspace and Delete after Ctrl+K), and selecting with Shift+←→, Shift+Home, and Shift+End. In path fields, separators (`/`, `\`) are also word boundaries.
- **Completing paths**: pressing Tab in an input box with a single path field looks in the folder and completes the rest.
  - With one candidate, it is completed to the end, and a separator is added for a folder. With two or more, the common part is completed and the names of the candidates are listed (without the location of the folder). Choosing with ↑↓ puts it in the field. Pressing Tab again completes from the text in the field.
  - Upper and lower case are not distinguished on Windows and macOS. Names starting with `.` become candidates only when `.` was typed. In fields that choose a folder, only folders are candidates. Up to 200 candidates, in name order.
  - A background job looks in the folder. If the text in the field changes before the result arrives, the result is not used.
  - In input boxes with two or more fields, Tab moves to the next field as before.
- **Sizes of splits**: each split has the ratios of its children's sizes. The pane in front is made wider with Ctrl+K . and narrower with Ctrl+K , and taller with Ctrl+K PageUp and shorter with Ctrl+K PageDown. One press moves it by 5%. Ctrl+K = makes everything equal again. A pane is not made smaller than 10% of its split.
  - With the mouse, drag the line between left and right panes, or the empty part of the tab row of the lower pane of a top-bottom split. Dragging the line beside the tree changes the width of the tree (the same as Ctrl+K Shift+←→).
- **Tabs**: clicking a tab brings it to the front. When some tabs do not fit, the numbers of hidden ones are shown as `‹3` at the left end and `5›` at the right end of the row. Clicking there goes to the previous or next tab. Closing with the middle button is not included (some terminals use it to paste).
- **Menus, the palette, and confirmations**: clicking a heading opens it, and clicking an item uses it. Clicking outside closes a menu and the palette. A confirmation does not close when clicking outside (it would be a problem if it disappeared without a choice).
- **Status bar**: clicking the encoding shows a box to choose between reopening and changing the encoding to save with. Clicking the line ending shows the box for the kind of line ending, and clicking the language shows the box for the language. The same boxes are shown by `file.choose_encoding`, `file.set_eol`, and `view.set_language`.
- **Asking for the encoding** (v0.6.19. **Confirmed**, ADR-0099): when the encoding is not clear on opening, the confirmation lists each encoding with one line read in it, such as "EUC-JP: 氏名". Those that can be read as Japanese come first, and the last choice is "Don't open". Choose with a number, or ←→ and Enter. The rules for the choices are in 04 §4.2. When reloading changes the encoding, the Notice shows the new one.
- **The line with the cursor**: in the view in front, when there is no selection, the logical line with the cursor is shown faintly with the decoration `current_line`. The setting `display.current_line` turns it off. The `terminal` color scheme gives it no color (16 colors have no faint color).
- **Applying settings**: 06 §6.5.
- **Boundary**: `SplitModel::Node::weights` is a list of per-mille values that add up to 1000. `PaletteModel::selection` is the selected range of the input. The commands that only the mouse uses with arguments are as follows. `menu.open`, `menu.accept`, `palette.accept`, and `confirm.accept` with an argument (`index`) choose that item and then use it.
  - `tab.activate` {`view`}: brings that view to the front. With keys, `tab.next` and `tab.previous`.
  - `view.set_split` {`path`, `index`, `permille`}: moves boundary number `index` of the split reached from the root through `path` to `permille` (the per-mille position within that split). With keys, `view.pane_wider` and so on.
  - `tree.set_width` {`width`}: the width of the tree. With keys, `tree.wider` and `tree.narrower`.

### 2.14 The screen of the seven basic features for writing code (v0.6.14)

**Confirmed** (ADR-0094). For how they work see 04 §2.1.3, §2.3, §2.4 and §11.3.1.

| Item | Description |
|---|---|
| Function parameters | The form of the function is shown above the line with the cursor, on one line without a frame (below if it does not fit above). The current parameter is highlighted (style `ui.popup.active`). If there are several forms, `1/3` is put in front. If it is too long to fit, it is shifted so that the current parameter can be seen. When the completion list is above, it is shown above that |
| Code actions, symbols | Listed in a picker (the same as the command palette. §3.2.2). Typing narrows them down, Enter chooses, and Esc closes. For symbols, the kind and line number are shown faintly after the name; for the whole project, the kind and the file |
| Fold marks | In the one column between the line number and the text, a closed line shows `▸`, and the line with the cursor shows `▾` if it can be closed (style `ui.gutter.fold`). Clicking opens or closes it. After the text of a closed line, the number of hidden lines is shown in the form ` ⋯ +12` (style `fold.summary`). No column is added (the column left empty until now is used) |
| Column selection | The selected range has the same selection color as before. When it starts, how to extend and end it is reported. The status bar shows the number of lines in the form "12 cursors" |

- Added to the boundary types (contract 0.9. Additions only): `Gutter::fold` (`FoldMark::{Closed, Open}`), `ShellModel::signature` (`SignatureModel`. The view, the text of one line, the range of bytes to highlight, and the number of the current form and the count), and `PointerEvent::col` (the display column of the text where the pointer is. Counted from the left end of the visible text, also to the right of the end of the line. The core adds the horizontal scroll. `None` on the continuation of a wrapped line).
- The command for clicking a mark is `view.toggle_fold` with arguments {`line` (from 0), `view`}. With keys, it is `view.toggle_fold` without arguments, and applies to the line with the cursor.
- The `ScrollInfo` of a view with folds counts visible lines.

### 2.15 The three screens for Japanese and encodings (v0.6.15)

**Confirmed** (ADR-0095). For how they work see 04 §2.1.4, §2.5, §7.3 and §7.4.

| Item | Description |
|---|---|
| Table view | Each delimiter is drawn as spaces up to the next column and a vertical line `│` (decoration `table.separator`). The source range of the segment is still the delimiter, so selection and clicks work as before. Clicking the line or the spaces puts the cursor at the end of the cell to the left. A continuation line of a cell with a line ending starts with virtual spaces that have no source range, which align it with the cell's column |
| Heading row | When scrolled down, the heading row is put in as the first line of the display model, and one line fewer is shown below. The lines of the display model are not always consecutive (the same as folding). It is not kept when the pane has fewer than 4 rows |
| Status bar | "Col 3/12 Price". If there are rows with a different number of columns, "(2 irregular)" is added. Shown with the general item (`Job`) |
| Field for extracting lines | The same form as the search field. The title is "Extract Lines". "Not matching" is added as the first toggle (it reverses the result, so it is placed where it can be seen even on a narrow screen) |
| Character check | A list tab. Key hints on the first line (§3.6). A heading row looks like "[x] Half-width katakana (12)". If only some are marked, `[-]` |

- The boundary types do not change (contract 0.9).

### 2.16 Screens for the strengths in the terminal (v0.6.16)

**Confirmed** (ADR-0096). How they work is in 04 §2.6, §5.7, §8.9 and §12.

| Item | Details |
|---|---|
| Frame for choosing a task | The same frame as the command palette. After the name, the command and its source (`tasks.toml`, `Cargo.toml` and so on) are shown dim. Typing narrows the list, and Enter runs |
| Output tab | One of the list tabs (context `task_output`). Enter opens the place, F5 runs again, and Esc stops. If nothing is running, Esc closes it (§3.6) |
| Status display | "Running: cargo test" while running. The same form while passing through an external command. It uses the generic item (`Job`) and is visible from every tab |
| When it ends | If the output tab is not in front, the exit code is reported. If it is not 0, it is a warning |
| External command field | The same form as the name field, titled "Filter Through a Command". The field is named "Command" |
| Following the end | "Following the end" in the read-only place of the status display. If the beginning was omitted, that is shown too |
| Standard input | While reading, the status display shows the amount read and the key that stops it |

- The boundary types do not change (contract 0.9).

### 2.17 Screens for completion, snippets, and the error list (v0.6.17)

**Confirmed** (ADR-0097). How they work is in 04 §2.7, §9.6, §11.3.2 and §11.3.3.

| Item | Details |
|---|---|
| Word completion | The same list as completion from language servers (§2.9). To the right of a candidate, the file name is shown dim for a word from another document, and "Snippet" and its name for a snippet |
| Places to fill in | The current place is shown as the selection, and the remaining places are underlined (style `snippet.stop`). Empty places have no characters to underline, so they are not shown |
| Status display | "Tab for next (1/3)" inside a snippet. It uses the generic item (`Job`) |
| Frame for choosing a snippet | The same frame as the command palette. After the `prefix`, the name and the first line of the body are shown dim. Typing narrows the list, and Enter inserts |
| Diagnostic list | A results tab. The title shows the number of diagnostics and files |

- The boundary types do not change (contract 0.9).

### 2.18 Screens for recording and playing, the same name, and table columns (v0.6.21)

**Confirmed** (ADR-0103). How they work is in 04 §2.5, §2.8, §2.9 and §11.3.

| Item | Content |
|---|---|
| Recording, playing | "Recording (Shift+F9 to stop)" and "Playing 3/100" in the status bar. Shown with the general item (`Job`) |
| Field for the number of times | One field in the same form as the name field. It starts with 10 selected |
| Notice when it stops | In the form "Stopped after 12 times: Reached the edge of the document.", with the number of times it finished and the reason |
| The same name | Only the background color changes (decoration `word.match`). The color is a blue-green that each theme holds for this purpose. A test checks that it can be told from the text background, the line with the cursor, the selection and search matches. There is no underline, because it would be confused with those of diagnostics. In the 16-color theme, an underline |
| List of implementations and type definitions | The same results tab as when there are several definitions |

- The boundary types do not change (contract 0.9).

### 2.19 Boundary added for the GUI (v0.6.31)

**Proposed** (ADR-0114). Contract 0.10. The look and operation of the terminal screen do not change.

| Added | Content | Used for |
|---|---|---|
| `ImeEvent::Preedit::target` | The range (in bytes) of the clause being converted within the uncommitted text | Drawing a thick underline under the clause |
| `Decoration::PreeditTarget` | The clause being converted, among the segments of uncommitted text. The rest is `Preedit` as before | Same as above |
| `ViewModel::preedit`, `InputField::preedit`, `PaletteModel::preedit` | The uncommitted text (`Preedit { text, cursor, target }`). It is shown at the main cursor in the text, and at the cursor of the field in a field | The cursor within uncommitted text, the position of the candidate window, Japanese input in the search field |
| `ViewCursor::anchor` | The start of the selection. The same as `pos` if there is no selection | The direction of the selection, screen readers |
| `ScrollInfo::at_start`, `at_end` | Whether it cannot scroll further up or down | The ends when scrolling within a line |
| `ShellModel::key_target` | Where keys go (`KeyTarget`: confirmation, help, menu, palette, input field, tree, text) | The look of focus, screen readers |
| `ShellModel::text_input` | Whether typed text is accepted. False during a confirmation or a menu, after a prefix key (Ctrl+K), and in a read-only document. True in the tree, because typed characters search for a name | Turning off Japanese input |
| `ShellModel::key_prefix` | After a prefix key, how that key is shown | Showing guidance apart from the status bar |
| `Event::Select` | Sets the selection of a view by its start and cursor positions | Selection from screen readers and reconversion |
| `Host::text` | Part of the text of a view (`TextSlice`: version number, length of the document, the range returned, the text). Up to 1MB at a time. If a range cuts a character, it is shrunk to fit | Screen readers, reconversion |

- The content of `Decoration::Syntax`, `Diagnostic` and `Named` changes from `String` to `Cow<'static, str>` (breaks compatibility).
- Uncommitted text is also accepted in input fields and the palette. It goes away when committed or canceled, and also when the field or the screen changes.
- Choosing by number is done with the arguments of existing commands: `index` of `menu.open`, `menu.accept`, `palette.accept` and `confirm.accept`. There is no need to send keys many times.
- The unit of width is decided by the measurement the frontend passes. It can be columns in the terminal and pixels in the GUI. The space of tabs and indentation is a number of spaces in the text string, and is expressed in the unit of measurement as a width. When drawing, follow the `width` of the segment.

### 2.20 Parts shared by frontends (evo-front, v0.6.31)

**Proposed** (ADR-0114). It does not draw, and touches neither the terminal nor fonts. Lengths are received in the unit of measurement (columns in the terminal, pixels in the GUI). evo-tui uses it too.

| Part | What it does |
|---|---|
| `pump` | Passes input to `Host::handle` and handles the effects that come back. The result of reading the clipboard is passed on to the host. Returns whether a redraw is needed and whether to quit |
| `Fit::frame` | Receives the shell model, decides how panes are placed, tells the host if sizes changed, and gets the display models of the visible views. Returns what to draw as a `Frame` |
| `split`, `Rect`, `Gaps`, `Boundary` | Turn the split tree into a list of rectangles. Turn the position of a dragged boundary into a ratio |
| `Track`, `Thumb` | The place and size of the scroll bar thumb, the line at the place pressed, and where a drag goes |
| `SmoothScroll` | Scrolling within a line. Holds the fraction and sends only whole lines to the host. Discards the fraction at the ends (§4.3) |
| `column_of`, `caret_column`, `pos_at` | Convert between a text position and a horizontal position within a display line. The width of a segment's string is measured with a function the frontend passes |
| `status_text`, `tab_title`, `tab_window` | The text of the status bar, tab names, and the range of tabs that fits in the width |

- Using it is optional. Everything can still be drawn with the boundary (§2.1) alone.

### 2.21 Right click in the text (v0.7.0)

**Proposed** (ADR-0116). Pressing the right button on the text shows the list of operations for that place (`view.actions`. §3.6). The key is Shift+F10. The boundary types do not change: the frontend sends `Pointer` with the right button, as before.

- **Cursor**: when pressed inside a selected range, the selection is kept as it is. When pressed outside, the selection is cleared and the cursor moves to the place pressed. The same applies with two or more cursors. In list tabs, it moves to the row pressed.
- **Panes**: when pressed in a pane that is not in front, that pane is brought to the front (the same as the left button). Nothing happens while an input field, a menu or a confirmation is shown.
- **Items shown** (editing panes): only what can be used now, with the often used ones first. If the place has its own key bindings, such as inside a conflict, they come first.

| Item | Shown when |
|---|---|
| Cut, copy | There is a selection (cut only in editable documents) |
| Paste, toggle comment | The document is editable |
| Format the selection | There is a selection and a language server is running |
| Go to definition, references | There is a name at the cursor, and a language server is running or the document can be searched by name (04 §11.3.4) |
| Go to implementation, go to type definition, rename, show information | There is a name at the cursor and a language server is running |
| Code actions, format | The document is editable and a language server is running |
| Find, replace, select all, character information | Always (replace only in editable documents) |
| Diff with the saved content, diff with another file, local history | The document has a path (diff with another file is always shown) |
| Git log, blame | The document has a path and is in a repository. Also shown when the repository has not been looked for yet; it is looked for when the item is chosen (04 §10.1) |

- What is shown in lists, diff views and the tree does not change.
- **Pasting in the terminal**: even in terminals that paste with a right click, the right click reaches evoeditor while it receives the mouse. Before, nothing happened. To paste with the terminal, use what the terminal provides, such as a right click while holding Shift.

### 2.22 Submenus, and the boundary for window frontends (v0.7.1)

**Confirmed** (ADR-0117. The details of the added types are **proposed**). Contract 0.11.

| Added | Content | Use |
|---|---|---|
| `MenuItem::items` | The items of the submenu. If empty, the item runs when pressed. An item with a submenu has an empty `command` | Submenus |
| `MenuModel::child` | The open submenu (`MenuChild { selected }`). It is the submenu of the chosen item. When `selected` is `None`, it is only shown and keys go to the parent | The same. A window shows a submenu when the mouse only moves over it |
| `PaletteModel::actions` | True for a fixed list of operations (right click, Shift+F10, choosing the sort order and so on) | A window shows it as a menu at the place pressed |
| `PaletteModel::child`, `PaletteItem::items`, `PaletteItem::separator` | Submenus and separator lines of the list of operations. The meaning is the same as in menus | The same |
| `Event::FieldPointer` | The place pressed inside an input field or the palette's field (`field` is the number from the top, `pos` is the byte position in the text shown in the field). The kinds are those of `Pointer` | Moves the cursor to the place pressed. Dragging and Shift select. Two clicks select a word, three select everything |
| `Effect::Command` | A command registered by the frontend was chosen | The frontend runs it |

Commands for the mouse (the arguments are numbers; they are not shown in the key list):

| Command | Arguments | What it does |
|---|---|---|
| `menu.select`, `palette.select` | `index`, `child` | Only chooses, without running. If there is a submenu, opens it to show it |
| `menu.accept`, `palette.accept` | `index`, `child` | Chooses and runs. If there is a submenu, opens it and moves to its first item |
| `menu.back`, `palette.back` | None | From a submenu, goes back to the parent. From the parent, closes (Esc) |
| `input.accept` | `texts`, `replace` | With `texts`, replaces the text of the fields from the top before accepting. When `replace` is true, does not ask even if the file to save to exists (when the OS dialog has already asked) |
| `search.replace_one` | None | Replaces the current match and moves to the next |
| `search.find`, `search.replace` | As before | When called while the find or replace field is open, keeps the typed text and the place where the search started, and changes only the number of fields. If the text to find is already typed, the cursor moves to the field for the replacement. Inside the field, the same keys as in the text, Ctrl+F and Ctrl+H, call them (context `input`). Inside other input fields these keys do nothing |

**Commands of the frontend**: `commands` of `AppOptions` (`Startup`) lists the ID (`pro.*` and so on), the default keys with their contexts, and the place in the menu (the heading, the submenu, and which item it goes before). The name is looked up with the same `cmd-…` ID as other commands, from the messages added to the translation (`Translator::add`). When a default key is already a default of the public side, the public side's is kept and a message says so. The same list is passed to `cli::launch`, so that `--keys` shows these keys too.

### 2.23 Submenus of the list of operations (v0.7.1)

**Confirmed** (ADR-0117). The list shown by a right click or Shift+F10 is grouped as follows. When only one item would be in a submenu, it is placed there directly instead. Typing characters narrows the list, including the items in submenus.

| Place | Kept at the top | Submenus |
|---|---|---|
| A file in the tree | Open / Cut, Copy, Paste / Rename, Delete / Compare, Copy Path, Reveal in File Manager | Git (stage, unstage, discard changes), More (duplicate, move, info, open with the default app, new file, new folder, set as root, collapse all, refresh, more tree operations) |
| A folder in the tree | The same, with New File and New Folder after Open | The same. More also has adding to the bookmarked folders and converting the encoding and line endings of the folder |
| The text | Cut, Copy, Paste / Toggle comment / Go to definition, references, show information, rename / Find, replace, select all / Character information | Code (go to implementation, go to type definition, format, format the selection, code actions), Compare (saved content, another file, local history), Git (log of this file, blame) |

- When each item is shown is as in the table of §2.21. What is shown in list tabs, diff views and the list of drives does not change.

## 3. Input (Event)

### 3.1 Input from the frontend (evo-ui)

| Kind | Content | Notes |
|---|---|---|
| `Key` | Key, modifiers, typed character (if any) | The core resolves the keymap. The frontend does not interpret it |
| `Ime` | `Preedit { text, cursor, target }` (`target` from v0.6.31. §2.19), `Commit { text }`, `Cancel` | Uncommitted text is not put into the text; it is inserted as virtual characters in the display model and shown with the `Preedit` decoration (§4.2, FR-304). Committing makes one edit |
| `FieldPointer` (contract 0.11) | Kind, field number, position in the text of the field, modifiers | The place pressed inside an input field or the palette's field (§2.22) |
| `Paste` | String, source (bracketed paste, clipboard) | The source is distinguished so that a terminal paste is not mistaken for keystrokes one by one (ADR-0034). Line breaks follow the document's line breaks (ADR-0036) |
| `Pointer` | Press, release, move, button, modifiers, **hit logical position** | The frontend converts screen coordinates to logical positions using evo-layout. The core does not receive coordinates |
| `Scroll` | Amount (lines or pixels), direction | Pixels only in the GUI. The core keeps the scroll anchor as a logical position (§4.3) |
| `Resize` | Visible line count and width (in the units of the measurement trait) | From v0.2, sent per pane with the pane ID. The size in which text can be drawn, excluding the tab strip and dividers (§2.5.2) |
| `TreeResize` | Number of file tree rows | v0.3. The number of rows in which tree rows can be drawn, excluding the heading row. The core uses it to decide the visible rows and the amount of PageUp and PageDown (§2.7) |
| `Focus` | Gained, lost | Also a trigger for the external change check (NFR-106) |
| `Command` | Command ID and arguments, origin (ADR-0043), caller (key, palette, external, extension) | Menus, the palette and operations from AI agents all come in this form. Closing a GUI window also comes in as `app.quit`. There is only one command registry, in the core; extensions only register names and argument schemas, and running IDs registered by extensions is left to evo-app (ADR-0040, ADR-0045). The ID and type of `edit.apply`, which applies a change set from outside (it receives a change set and the version number it is based on, and refuses if the version is old), are reserved in v0.1 (ADR-0045). Arguments are expressed with a JSON-like value type (in evo-ui; it does not depend on serde_json) |
| `CapabilitiesChanged` | A new capability declaration (§8) | Sent only when capabilities change after startup |

### 3.2 Events from services (evo-core)

Not sent by the frontend; evo-app puts them into the core. Not covered by the boundary version number (B3).

| Kind | Content | Notes |
|---|---|---|
| `JobResult` | Job number, **the version number it is based on**, result | Results of loading, saving, swap, search, parsing, diff and so on. If the version number is old, the core maps positions with the change set or discards it (02 §3.3, ADR-0035) |
| `ShellEvent` (tentative name) | Shell notifications (external changes not requested): LSP diagnostics, file watching, Git status changes, job progress. Those containing document positions carry the version number they are based on. Different from `Notice` (§6.1), which is a display to the user | ADR-0040, ADR-0045. v0.1 uses only job progress (02 §3.5). v0.2 adds file watching: the content is only the path and the kind (changed, removed, renamed, watch overflowed) (04 §5.6) |
| `Timer` | Timer number | The time requested with `Timer` in §6.2 has come. Used for swap timing and so on |

### 3.2.1 Semantic queries (evo-core)

Separate from the display model, the core has read-only queries used by AI and external agents (ADR-0043). Results carry the version number. v0.1 includes only the types and three queries: text range, selection and open documents.

| Query | Returns |
|---|---|
| Text range | Given a document ID and range, its text and version number |
| Selection | The view's selections and cursors |
| Open documents | Document ID, path, encoding, whether unsaved |
| Diagnostics, symbols, project files | v0.5 and later (LSP, workspace. ADR-0052, ADR-0056) |

### 3.2.2 Command registry (evo-core)

The command registry (ADR-0040) holds each command's description and argument schema (JSON Schema), in a form that can be listed and run from outside. Key operations and external operations go through the same command path (ADR-0043). Extensions (ADR-0040) can also call these queries (ADR-0045). An external input source (extension point, 02 §5) passes commands to the core, receives the results (command results and query results) and wakes the core with `Waker::notify`. The loop for `--headless` lives in bins and does not use evo-tui (ADR-0045).

#### Shape of the registry in v0.2

**Confirmed** (ADR-0053). v0.1 kept command descriptions in the registry and ran them with a large branch. v0.2 also keeps the run function in the registry and removes the branch.

| Item | Content |
|---|---|
| ID | `namespace.name`. Only lowercase letters, digits and `_`. Namespaces are `app`, `file`, `edit`, `cursor`, `select`, `search`, `view`, `tab`, `diff`, `palette`, `help`, `menu`, `input`, `confirm`. The paid edition uses `pro.*`; AI and external operations use `ai.*`, `automation.*` (ADR-0043) |
| Name | A message ID shown in the palette, menus and help. Replace `.` in the ID with `-` and prefix `cmd-` (e.g. `cmd-file-save`). CI checks that every command has its message (i18n-keys in 09 §4) |
| Category | The namespace is used as the category. The palette shows the category name in front (e.g. "File: Save") |
| Menu | The heading it is placed under and its order (05 §7.1.1). Commands not shown in menus do not have this |
| Argument schema | A JSON Schema string (same as v0.1). If a required argument is missing, the run function asks for it in an input field |
| Enable condition | AND of the conditions below. Commands that do not meet it are shown dimmed in the menu and palette; when called from the menu, palette or outside they are not run and this is reported. When called by a key they are run, leaving it to checks inside the command (such as the read-only notice) (changed in the 2026-12-17 implementation, to keep v0.1's key-operation notices) |
| Shown in palette | Scene-specific commands such as `input.*`, `confirm.*`, `menu.*` are not shown |
| Run | Built-in commands are functions (taking the core, arguments and `Env`, returning a result). Commands registered by extensions only carry a mark meaning "pass to evo-app" (ADR-0045). Operations registered by the frontend are returned as `Effect::Command` (v0.7.1. §2.22) |
| Result | One of three: success, failure (message ID and arguments for the reason), condition not met. This result is returned to external callers (ADR-0043) |

Enable conditions (those used in v0.2; there is no expression language, only combinations of fixed conditions):

| Condition | Meaning |
|---|---|
| `has_document` | The front view shows a document |
| `editable` | That document is not read-only and is not loading |
| `has_selection` | There is a non-empty selection |
| `has_path` | The document has a name (path) |
| `in_diff` | The front view is a diff view |
| `has_split` | There are two or more panes |
| `searching` | A search condition has been entered |

- Run functions are functions inside the core and use v0.1's `cmd_*` as they are. Instead of the branch, the registry is looked up by ID and the function is called.
- The registry is a table in ID order (binary search). It is built once at startup and, in v0.2, does not grow while running (extension registration happens only at startup).
- Tests: tests check that every built-in command has a name message, an enable condition and a run function. Tests also find a command that is handled by a shared function but has no branch there (v0.6.12. ADR-0092). Menus and the F1 help are built from the registry as now.

#### Command palette (FR-404)

| Item | Content |
|---|---|
| Open | Ctrl+Shift+P (`palette.open`). Separate from the F1 help |
| Candidates | Commands shown in the palette that are enabled in the current context (disabled ones are not shown) |
| Filtering | Keep those where the typed characters appear in order in both the name (in the current display language) and the ID (fuzzy match). Full-width and half-width, and hiragana and katakana, are not distinguished (the same normalization as FR-203) |
| Order | By match quality, then by how recently it was used during this run. The usage record is not saved |
| Display | The name with its category, and the current key binding |
| Arguments | For commands with required arguments, ask for them in an input field after choosing |
| Context | While the palette is open, keys are resolved in the `palette` context (§3.5). By default Enter runs, Esc and Ctrl+Shift+P close, ↑↓ choose, and BackSpace deletes one character. Other characters go into the input |
| Name translation | The core has no messages, so at startup the frontend translates the message IDs the core asks for (command names `cmd-*` and category names `category-<namespace>`) into the current display language and passes them (`set_labels` in evo-app. The display language changes only on restart, so they are passed only once) |
| Matched characters | For each candidate, the indices of the matched characters in the name are passed. The TUI shows them in bold |

### 3.2.3 Open by file name (v0.4.4)

**Confirmed** (ADR-0061). Type part of a file name to open a file under the folder. It uses the same frame as the command palette (§3.2.2) and does not change the boundary types.

| Item | Content |
|---|---|
| Open | Ctrl+P (`file.find`). Also available from the "File" menu and the palette. Pressing it again while open closes it |
| Target folder | The tree root (§2.7). If no folder is open, the folder of the front document. If neither exists, report that it cannot be used |
| Target files | All files under the target folder (recursively). Those matched by .gitignore and the like and by `tree.exclude` are excluded (the same judgment as project-wide search, 04 §7.2). Folders and the inside of linked folders are not shown |
| Collection | Collected by a background job when opened. You can type while it is collecting, and candidates are shown from what has been collected. It stops at 100,000 entries and reports this with a Notice. The list is discarded when closed (ADR-0039) |
| Filtering | Fuzzy match on the path relative to the target folder (as in the palette, full-width and half-width, and hiragana and katakana, are not distinguished). `/` and `\` are treated the same. When separated by spaces, keep those that contain each part in order |
| Order | Match quality (matches in the file name part first, contiguous matches first), shorter path, name order. Among the top 200, when match quality is equal, files opened from here during this run (newest first) and files of open tabs come first. When the input is empty, those two first, then the rest. From v0.6.17, files opened in earlier runs (the list of recent files. 04 §8.8) also come first, newest first, after those opened in this run (ADR-0097. Confirmed). Up to 200 candidates are passed |
| Display | For each candidate, the file name and, dimmed, the relative path of its folder. Matched characters are bold |
| Choose | Enter opens it in a tab of the front pane. If already open, that tab is brought to the front (§2.5.1). From v0.4.6, adding `:line` or `:line:column` after the input opens it and moves to that line (ADR-0062) |
| Keys | The context is `palette` (§3.5). ↑↓ choose, Enter opens, Esc closes, BackSpace deletes one character |

- The control character rules of §4.4 apply to list rows (control characters in file names are not sent to the terminal).
- The name messages are passed as message IDs that take the file name and folder as arguments (`finder-item`, `finder-folder`). The truncation notice is `finder-truncated`.
- Filtering and sorting are done only when the input, the number collected, or the recent list changes, and the result is remembered (v0.6.12. **Confirmed**, ADR-0092). Moving the selected row alone does not sort again.

### 3.3 Default key bindings

**Confirmed** (ADR-0036). They follow common Windows editors. Key bindings can be changed in the settings (TOML), and context conditions can be written (ADR-0040). Command IDs are namespaced, and the paid edition uses `pro.*` (ADR-0040). The spelling of IDs is fixed in the registry before implementation.

Changed in v0.6.1 (**Confirmed**. ADR-0080): Every default key that includes Alt (Alt+letter, Alt+digit, Alt+arrows, Alt+Shift+…, Ctrl+Alt+…) has been removed. Alt keys still listed in the tables of this section are the defaults up to v0.6.0. Each operation can be used with a key that arrives everywhere (the ADR-0078 table below). Pressing and releasing Alt alone to open the menu, and Alt+click, stay. Alt keys can be added in `keymap.toml` (§3.5).

| Operation | Key | Command ID (draft) | Notes |
|---|---|---|---|
| Save | Ctrl+S | `file.save` | |
| Save as | Ctrl+Shift+S | `file.save_as` | |
| Open | Ctrl+O | `file.open` | Shows a path input field |
| undo | Ctrl+Z | `edit.undo` | |
| redo | Ctrl+Y, Ctrl+Shift+Z | `edit.redo` | |
| Find | Ctrl+F | `search.find` | |
| Replace | Ctrl+H | `search.replace` | |
| Next match | F3 | `search.next` | |
| Previous match | Shift+F3 | `search.previous` | |
| Select all | Ctrl+A | `edit.select_all` | |
| Copy | Ctrl+C | `edit.copy` | Does nothing when there is no selection |
| Cut | Ctrl+X | `edit.cut` | |
| Paste | Ctrl+V | `edit.paste` | |
| Menu | F10, Alt | `menu.open` | Whether the menu can be opened with the Alt key alone is checked on real hardware in M1. If not, only F10 (ADR-0046) |
| Help | F1 | `help.show` | |
| Quit | Ctrl+Q | `app.quit` | Asks for confirmation if there are unsaved documents (§6.1) |

Editing keys (addendum to ADR-0036):

| Operation | Key | Command ID (draft) |
|---|---|---|
| Move the cursor | Arrow keys, Home, End, PageUp, PageDown | `cursor.*` |
| Move by word | Ctrl+←, Ctrl+→ | `cursor.word_left`, `cursor.word_right` |
| Start and end of document | Ctrl+Home, Ctrl+End | `cursor.doc_start`, `cursor.doc_end` |
| Move while selecting | Each key above + Shift | `select.*` |
| Delete previous character | Backspace | `edit.delete_backward` |
| Delete next character | Delete | `edit.delete_forward` |
| Delete by word | Ctrl+Backspace, Ctrl+Delete | `edit.delete_word_*` |
| New line | Enter | `edit.newline` (inserts the document's line break, 04 §8.5) |
| Indent | Tab, Shift+Tab | `edit.indent`, `edit.outdent` |

Commands without keys (ADR-0046): the following commands have no default key. They can be used from the palette and menus, and any key can be bound to them in `keymap.toml` (§3.5).

| Operation | Command ID | Notes |
|---|---|---|
| Reopen with an encoding | `file.reopen_with_encoding` | The argument is the encoding. Re-reads the file (04 §4.5) |
| Change the save encoding | `file.set_save_encoding` | The arguments are the encoding and whether to use a BOM. The text does not change (04 §4.5) |
| Reload | `file.reload` | Re-reads external changes. Can be undone with one undo (04 §3) |
| Cancel loading | `file.cancel_load` | Cancels and closes a document that is loading (04 §4.4) |
| Change the line break kind | `file.set_eol` | The argument is `eol` (`crlf`, `lf` or `cr`; without it, a box asks). Unifies the line breaks of the whole file without asking, and changes the line break for new input too. It can be undone with one undo. "New Lines Only..." in the box, or the argument `align = false`, keeps the existing line breaks (04 §8.5, ADR-0048, and ADR-0100 in v0.6.19) |
| Enable editing | `file.enable_editing` | Makes a document that was opened read-only because of characters that cannot round-trip editable, at the user's judgment. Saving replaces the original file (04 §4.2) |
| Diff with saved | `diff.with_saved` | Shows a line-level diff in a read-only temporary view (04 §7.1) |
| Diff with another file | `diff.with_file` | The argument is a path. If missing, asked in an input field |
| Close diff | `view.close_diff` | Closes the diff view and returns to the original document |
| Replace all | `search.replace_all` | Alt+A and Ctrl+Alt+Enter in the replace input field. Can be undone with one undo (04 §7) |
| Character info at cursor | `view.char_info` | If there is a selection, the first character of the selection. Shows the character, code point, byte sequence in the save encoding (or that it cannot be represented) and screen width in the notice area (v0.4.7, ADR-0064) |
| Convert alphanumerics and symbols to half-width / full-width | `edit.to_halfwidth`, `edit.to_fullwidth` | Only the selected range. Katakana is not changed when converting to half-width. Spaces are also converted between full-width and half-width (v0.4.7, ADR-0064) |
| Half-width katakana to full-width | `edit.to_fullwidth_katakana` | Voiced and semi-voiced marks are combined with the previous character into one character (v0.4.7) |
| Swap hiragana and katakana | `edit.to_katakana`, `edit.to_hiragana` | Characters without a counterpart (ヷ–ヺ, the long vowel mark) are not changed (v0.4.7) |
| Next unsavable character | `search.next_unencodable` | Searches after the cursor, and from the top if none is found by the end. Selects the character found. Searches the whole document with a job (v0.4.7, ADR-0064) |
| Compare with local history | `file.history` | Shows the list of versions of the current file (time kept and size, newest first) in the palette frame, and opens a diff view between the chosen version and the current document. The history holds the file before saving replaced it (v0.4.8, ADR-0065) |
| Project-wide replace | `search.replace_in_project`, `search.replace_in_project_apply`, `search.toggle_replace_line` | Used in the results tab after a search finishes. Asks for the replacement string and lists `[x]` and the line after replacement (`->`) for each line. In the results tab, start with R, exclude a line with Space (`[ ]`), replace with Ctrl+Enter or Ctrl+D (v0.4.9, ADR-0066), cancel with Esc. Open documents have only their text rewritten (one undo per document); files that are not open are saved through the save procedure. Files that changed, would gain unrepresentable characters, or are read-only are skipped and reported. Up to 1,000 files (v0.4.8, ADR-0065) |
| Folder-wide batch conversion | `file.convert_folder` | Unifies the files under the folder chosen in the tree (its parent for a file, the root if the tree is not shown) to a chosen encoding (`keep` leaves it) and line break (`keep` / `crlf` / `lf`). Asks for the encoding, line break and filter (such as `*.txt`) in input fields; targets are the same as project-wide search (files matched by ignore rules, over 2MB, or not text are excluded). Lists `[x] path  now -> after` in a results tab; files with unrepresentable characters are marked `[!]` and not changed. Exclude a row with Space, convert with Ctrl+Enter or Ctrl+D, cancel with Esc. Saved through the save procedure, with the previous version kept in local history. Open documents with unsaved changes and files that changed after checking are skipped and reported. Up to 1,000 files. No default key; used from the "File" menu and the palette (v0.4.10, ADR-0067) |
| Compare with clipboard | `diff.with_clipboard` | A diff view with the clipboard content (read-only) on the left and the current document on the right. Line breaks are unified to the document's (v0.4.7, ADR-0064) |

Notes decided in the M1 implementation (draft):

- The argument of `file.open` and `diff.with_file` is `path` (asked in an input field if missing). `file.open` also takes `encoding`, through which the command line `--encoding` is passed (04 §8.1).
- Esc is `view.cancel` and clears the selection and search highlights.
- Keys inside input fields, confirmations and menus are bound to scene-specific commands (`input.*`, `confirm.*`, `menu.*`). They are not shown in the help or menus. In input fields, Enter accepts, Shift+Enter searches backward and accepts, Tab moves to the next field, ↑↓ show candidates (such as encoding names), and Alt+C, Alt+W and Alt+R toggle search conditions (case, word, regular expression). In confirmations, ←→ and Tab choose, Enter decides, Esc cancels, and number keys choose an option directly.
- Pressing Enter in the replace input field replaces the current match and moves to the next match (`search.replace_one`).

Commands and keys added in v0.2 (**Confirmed**, ADR-0053):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| New | Ctrl+N | `file.new` | Opens in a new tab |
| Close tab | Ctrl+W, Ctrl+F4 | `tab.close` | §2.5.3 |
| Next tab, previous tab | Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageDown, Ctrl+PageUp, Ctrl+F6, Ctrl+Shift+F6 | `tab.next`, `tab.previous` | Ctrl+Tab can be distinguished only on terminals where win32-input-mode arrives (ADR-0034). Windows Terminal by default uses Ctrl+Tab and Ctrl+Shift+Tab for its own tab switching, and on keyboards where PageUp is produced with Fn, Ctrl+PageUp arrives as Ctrl+↑. So Ctrl+F6 and Ctrl+Shift+F6 are also bound (2026-12-18, user decision) |
| Split left/right, split top/bottom | None | `view.split_right`, `view.split_down` | Used from menus and the palette |
| Next pane, previous pane | F6, Shift+F6 | `view.focus_next`, `view.focus_previous` | |
| Close pane | None | `view.close_pane` | |
| Toggle wrapping | Alt+Z | `view.toggle_wrap` | Only the front view. The default for new views is `display.wrap` (ADR-0052) |
| Toggle whitespace display | None | `view.toggle_whitespace` | The default is the setting `display.show_whitespace` (false) |
| Command palette | Ctrl+Shift+P | `palette.open` | |
| Next and previous hunk of the diff | F7, Shift+F7 (only inside diff views) | `diff.next_hunk`, `diff.previous_hunk` | |
| Apply, revert hunk | None | `diff.apply_hunk`, `diff.revert_hunk` | Used from the palette and from key bindings in the diff view context |
| Toggle side-by-side and inline | None | `diff.toggle_layout` | |
| Ignore full-width/half-width and similar differences | Alt+K in the search input field | `search.toggle_width_insensitive` | A toggle alongside Alt+C, Alt+W and Alt+R (FR-203) |

Commands and keys added in v0.3 (**Confirmed**, ADR-0054):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Show or hide the tree | Ctrl+B | `tree.toggle` | Inside tmux, Ctrl+B is taken by tmux, so move with F6 or change it in keymap.toml |
| Open folder | None | `file.open_folder` | §2.7 |
| Refresh the tree | None | `tree.refresh` | |
| Reveal the front tab's file | None | `tree.reveal_active` | |
| New file, new folder | None | `tree.new_file`, `tree.new_folder` | Used from menus and the palette in the tree context |
| Rename | F2 in the tree | `tree.rename` | |
| Move within the tree | ↑, ↓, PageUp, PageDown, Home, End | `tree.*` | |
| Expand, collapse | →, ← | `tree.expand`, `tree.collapse` | On a collapsed folder, ← moves to the parent |
| Open | Enter in the tree | `tree.open` | |
| Choose language | None | `view.set_language` | 04 §9.1 |
| Open settings | None | `settings.open` | Opens `config.toml` in a tab. Saving applies it (v0.6.9. 06 §6.5) |

- Windows Terminal by default uses Ctrl+Shift+P for its own command palette. Alt+P is added to `palette.open` (the existing key is kept. It also works on Linux terminals that cannot distinguish Ctrl+Shift+P).
- Many Linux terminals cannot send Ctrl+Shift+letter distinctly from Ctrl+letter (Ctrl+Shift+S, Ctrl+Shift+Z, Ctrl+Shift+P). If the terminal supports it, the extension that sends keys distinctly (the kitty protocol, supported by crossterm) is enabled (06 §9). On terminals that do not support it, use the menu for save as, Ctrl+Y for redo and Alt+P for the palette.

Commands and keys added in v0.4 (**Confirmed**, ADR-0056):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Trust, stop trusting the workspace | None | `workspace.trust`, `workspace.untrust` | 06 §6.6 |
| Delete | Delete in the tree | `tree.delete` | To the recycle bin (§2.7) |
| Cut, copy, paste | Ctrl+X, Ctrl+C, Ctrl+V in the tree | `tree.cut`, `tree.copy`, `tree.paste` | Bindings in the `tree` context win over `editor` |
| Move | None | `tree.move` | The argument is `path` |
| Drive list | None | `tree.drives` | Also Backspace and Alt+↑ at the top of a drive |
| Make the chosen folder the root | Alt+↓ in the tree | `tree.set_root` | Its parent for a file. §2.7. v0.4.8 |
| Project-wide search | Ctrl+Shift+F, Alt+Shift+F | `search.in_project` | Windows Terminal by default uses Ctrl+Shift+F for its own search, so Alt+Shift+F is also bound (checked on real hardware) |
| Re-compare the diff | None | `diff.refresh` | |
| Compare with an open document | None | `diff.with_document` | |
| Take left, take right | None | `diff.take_left`, `diff.take_right` | Only in diff views where both sides are editable |
| Change list | None | `git.changes` | §2.8 |
| Stage, unstage | Space in the change list | `git.stage`, `git.unstage` | |
| Stage, unstage hunk | None | `git.stage_hunk`, `git.unstage_hunk` | |
| Commit | None | `git.commit` | Confirm with Ctrl+Enter or Ctrl+D in the commit document (`git.commit_confirm`) |

Commands and keys added in v0.4.4–v0.4.6 (**Confirmed**, ADR-0061, ADR-0062, ADR-0063):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Open by file name | Ctrl+P | `file.find` | §3.2.3. v0.4.4 |
| Go to line | Ctrl+G | `cursor.goto_line` | The arguments are `line` and `column` (both from 1). If missing, asks for `line` or `line:column` in an input field. v0.4.5 |
| Toggle comment | Ctrl+/ | `edit.toggle_comment` | 04 §2.1. v0.4.5 |
| Move lines up, down | Alt+↑, Alt+↓ | `edit.move_lines_up`, `edit.move_lines_down` | 04 §2.1. In the tree, Alt+↑ remains `tree.parent` and Alt+↓ is `tree.set_root` (v0.4.8). v0.4.5 |
| Duplicate lines down, up | Alt+Shift+↓, Alt+Shift+↑ | `edit.duplicate_lines_down`, `edit.duplicate_lines_up` | 04 §2.1. v0.4.5 |

- Windows Terminal by default uses Alt+arrow to move focus between panes and Alt+Shift+arrow to resize panes. With a single pane these are expected to reach evoeditor; this is checked on real hardware. If they do not arrive, the keys are reviewed during implementation (ADR-0034).
- In traditional VT input, Ctrl+/ arrives as the same control character as Ctrl+_ (0x1F). evoeditor reads 0x1F as Ctrl+/. In win32-input-mode, the combination of the virtual key `VK_OEM_2` (the `/` key on US and JIS layouts) and Ctrl is read as Ctrl+/ (06 §4.2).

Commands and keys added in v0.5 (**Confirmed**, ADR-0068–ADR-0071. Before implementation, check that the keys arrive in Windows Terminal and Linux terminals):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Add next match to selection | Ctrl+D | `selection.add_next_match` | Context `editor`. Ctrl+D in `results` and `commit` stays as it is. 04 §2.2 |
| Select all matches | Ctrl+Shift+L | `selection.select_all_matches` | |
| Add cursor above, below | Ctrl+Alt+↑, Ctrl+Alt+↓ | `cursor.add_above`, `cursor.add_below` | On Linux desktops these may be taken for switching workspaces |
| Add, remove a cursor | Alt+click | — | |
| Completion | Ctrl+Space | `lsp.complete` | 04 §11.3 |
| Go to definition | F12 | `lsp.goto_definition` | |
| Go back to previous position | Alt+← | `cursor.back` | |
| References | Shift+F12 | `lsp.references` | |
| Hover | Ctrl+K | `lsp.hover` | |
| Rename | F2 | `lsp.rename` | F2 in the tree remains `tree.rename` |
| Inside the completion list | ↑, ↓, Enter, Tab, Esc | `lsp.completion_previous`, `lsp.completion_next`, `lsp.completion_accept`, `lsp.popup_close` | Context `completion` (only while the list is shown. Resolved in `editor` if there is no binding) |
| Inside hover | PageUp, PageDown, Esc | `lsp.hover_page_up`, `lsp.hover_page_down`, `lsp.popup_close` | Context `hover` (same as above. Decided in the v0.5 implementation) |
| Next diagnostic, previous diagnostic | F8, Shift+F8 | `lsp.next_diagnostic`, `lsp.previous_diagnostic` | |
| Diagnostic list, language server state, restart, stop | None | `lsp.diagnostics`, `lsp.status`, `lsp.restart`, `lsp.stop` | |
| fetch, push, cancel | F, H in the change list (ADR-0077) | `git.fetch`, `git.push`, `git.cancel` | |
| Commit skipping hooks | None | `git.commit_no_verify` | |
| Sign in to GitHub, sign out, status | None | `github.sign_in`, `github.sign_out`, `github.status` | |
| Check for updates | None | `app.check_update` | Also shown in the "Help" menu |
| Version information (v0.6.6) | None | `help.about` | Also shown in the "Help" menu. §2.11 (ADR-0085. Confirmed) |

Commands and keys added in v0.6 (**Confirmed**, ADR-0074–ADR-0076. Keys were added by ADR-0077. The rest are used from the "Git" menu and the palette and can be bound in `keymap.toml`):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Change list (entry) | Ctrl+K G, Ctrl+Shift+G | `git.changes` | ADR-0077, ADR-0078. From the menu: F10, G, Enter |
| Open a menu heading | F, E, S, V, G, H after the menu opens (F10, Ctrl+K M). Alt+F and the like were removed by ADR-0080 | `menu.open_file`, `menu.open_edit`, `menu.open_search`, `menu.open_view`, `menu.open_git`, `menu.open_help` | ADR-0077 |
| Other Git operations | None | `git.more` | Opens the palette filtered by `git`. Last item of the "Git" menu |
| Branch list, create, switch | None (Enter, N in the list) | `git.branches`, `git.branch_create`, `git.switch` | Context `branches`. v0.6.0 |
| Rename, delete a branch | F2, Delete in the list | `git.branch_rename`, `git.branch_delete` | |
| pull, merge | None (P, M in the list) | `git.pull`, `git.merge`, `git.merge_selected` | `git.merge_selected` only on rows of the branch list (not shown in the palette) |
| Continue, abort, skip | None | `git.continue`, `git.abort`, `git.skip` | |
| Choose in a conflict block | Ctrl+K 1, Ctrl+K 2, Ctrl+K 3, Ctrl+K 4 (Alt+1 to Alt+4 were removed by ADR-0080) | `conflict.take_ours`, `conflict.take_theirs`, `conflict.take_both`, `conflict.take_base` | |
| Next conflict, previous conflict | F7, Shift+F7 | `conflict.next`, `conflict.previous` | Context `conflict` (only documents with conflict blocks; falls back to `editor` when unbound) |
| Whole file to one side, compare | O, T on a conflict row of the change list | `git.take_ours_file`, `git.take_theirs_file`, `git.compare_conflict` | Conflict rows of the change list |
| stash, list, apply, pop | S in the change list. S, A, P, Enter, Delete in the stash list | `git.stash`, `git.stash_include_untracked`, `git.stashes`, `git.stash_apply`, `git.stash_pop`, `git.stash_drop` | Context `stashes`. Enter is `git.stash_show` (the contents tab; not shown in the palette) |
| Discard changes | D in the change list | `git.discard`, `git.discard_all` | |
| amend, force push | None | `git.commit_amend`, `git.push_force` | |
| History, file history | None (Enter in the list) | `git.log`, `git.log_file` | Context `log`; commit contents use `commit_view`. v0.6.1. Letter keys in the history list: Enter open, F filter (`git.log_filter`), N create a branch, C switch (`git.checkout_revision`), D compare (`git.diff_with_revision`), R compare ranges (`git.compare_revisions`) (ADR-0079. Confirmed). v0.6.3: P cherry-pick (`git.cherry_pick`), V revert (`git.revert`), X reset (`git.reset`), I interactive rebase (`git.rebase_interactive`) (ADR-0082. Confirmed) |
| Compare with a past version, switch to it | None | `git.diff_with_revision`, `git.checkout_revision` | |
| blame | None | `git.blame`, `git.blame_open_commit` | |
| Tags | None (Delete in the list) | `git.tags`, `git.tag_create`, `git.tag_delete`, `git.tag_push`, `git.tag_delete_remote` | Context `tags`. v0.6.2. Letter keys in the tag list: Enter open, N create, H push, Delete delete. T in the history list creates a tag (ADR-0081. Confirmed) |
| Remotes | None (Delete in the list) | `git.remotes`, `git.remote_add`, `git.remote_remove`, `git.remote_rename`, `git.remote_set_url`, `git.fetch_all` | Context `remotes`. N add, E change URL, F2 rename, Delete remove, F fetch from all (ADR-0081. Confirmed) |
| clone, init, submodules | None | `git.clone`, `git.init`, `git.submodule_update`, `git.submodule_add` | |
| rebase, interactive rebase | None | `git.rebase`, `git.rebase_interactive` | The plan list uses context `rebase_todo`. v0.6.3 (ADR-0082. Confirmed). Letter keys of the list in v0.6.4: P, R, E, S, F, D, Space, Shift+↑↓ (also Ctrl+K ↑↓), Ctrl+Z, Enter, Ctrl+D (also Ctrl+Enter), Esc (ADR-0083. Confirmed) |
| cherry-pick, revert, reset, undo the last commit | None | `git.cherry_pick`, `git.revert`, `git.reset`, `git.undo_last_commit` | |
| Reflog, worktrees | None | `git.reflog`, `git.worktrees`, `git.worktree_add`, `git.worktree_remove`, `git.worktree_lock`, `git.worktree_prune` | Contexts `reflog`, `worktrees`. v0.6.7. Enter is `git.log_open` and `git.worktree_open` (the latter is not shown in the palette). Letter keys are in §2.8.1 (ADR-0086. Confirmed) |
| Bisect | None (B in the history) | `git.bisect`, `git.bisect_start`, `git.bisect_good`, `git.bisect_bad`, `git.bisect_skip`, `git.bisect_reset` | Context `bisect`. v0.6.7 (ADR-0086. Confirmed) |
| Patches | None (E in the history) | `git.patch_create`, `git.patch_from_changes`, `git.patch_apply` | v0.6.7 (ADR-0086. Confirmed) |
| Partial clone, sparse checkout | None | `git.clone_partial`, `git.sparse`, `git.sparse_apply`, `git.sparse_disable` | Context `sparse`. v0.6.7. `git.sparse_toggle`, `git.sparse_expand`, and `git.sparse_cancel` work only in the list (ADR-0086. Confirmed) |
| Git LFS | None | `git.lfs`, `git.lfs_lock`, `git.lfs_unlock`, `git.lfs_locks`, `git.lfs_track`, `git.lfs_untrack`, `git.lfs_pull`, `git.lfs_install`, `git.lfs_prune` | Context `lfs`. v0.6.7. Enter is `git.lfs_open` (not shown in the palette) (ADR-0086. Confirmed) |
| Stage all, unstage all | A, U in the change list (also Space on a heading row) | `git.stage_all`, `git.unstage_all` | Addendum to ADR-0074. v0.6.0 |
| Remove untracked files at once, add to `.gitignore` | I in the change list (`.gitignore`) | `git.clean`, `git.ignore` | |
| Choose the merge method | None | `git.merge_no_ff`, `git.merge_squash` | |
| Compare ranges, filter the history | None | `git.compare_revisions`, `git.log_filter` | v0.6.1 |
| Ignore whitespace | None | `diff.toggle_ignore_whitespace` | Context `diff` |
| Line-level staging, unstaging | None | `git.stage_lines`, `git.unstage_lines` | Git diff views |
| Set the name and email | None | `git.set_identity` | v0.6.2 |

Commands and keys added in v0.6.8 (**Confirmed**. ADR-0087):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Delete lines | Ctrl+K X | `edit.delete_lines` | 04 §2.1.1 |
| Join lines | Ctrl+K J | `edit.join_lines` | 04 §2.1.1 |
| Sort lines (ascending, descending) | None | `edit.sort_lines_ascending`, `edit.sort_lines_descending` | 04 §2.1.1 |
| To upper case, to lower case | Ctrl+K U, Ctrl+K Shift+U | `edit.to_uppercase`, `edit.to_lowercase` | Selected ranges only |
| Forward | Ctrl+K Shift+B | `cursor.forward` | The reverse of back (Ctrl+K B). §2.12 |
| List of notices | Ctrl+K W | `view.notices` | §2.12 |
| Count characters | None | `view.count_characters` | 04 §2.1.1 |
| Choose the language | None | `view.set_language` | Without an argument, shows a box to choose from. In the "View" menu and the palette. 04 §9.1 |

Commands and keys added in v0.6.9 (**Confirmed**. ADR-0088):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Go to the matching bracket | Ctrl+K ] | `cursor.matching_bracket` | 04 §2.1.2 |
| Reopen a closed tab | Ctrl+K Shift+T | `tab.reopen_closed` | 04 §8.8 |
| Recent files | Ctrl+K R | `file.recent` | 04 §8.8 |
| Save all | Ctrl+K A | `file.save_all` | 04 §8.8 |
| Close other tabs | Ctrl+K O | `tab.close_others` | 04 §8.8 |
| Make the pane wider, narrower | Ctrl+K ., Ctrl+K , | `view.pane_wider`, `view.pane_narrower` | §2.13 |
| Make the pane taller, shorter | Ctrl+K PageUp, Ctrl+K PageDown | `view.pane_taller`, `view.pane_shorter` | §2.13 |
| Make the panes equal | Ctrl+K = | `view.equalize_panes` | §2.13 |
| Choose the encoding | None | `file.choose_encoding` | §2.13 |
| Reread the settings | None | `settings.reload` | 06 §6.5 |
| In the selection only | Ctrl+K S (context `input`) | `search.toggle_in_selection` | 04 §7 |
| Complete a path | Tab (context `input`) | `input.next_field` | Only in input boxes with a single path field |
| Move and delete by word in input fields and the palette | Ctrl+←→, Ctrl+Backspace, Ctrl+Delete, and ←→, Backspace, Delete after Ctrl+K | `input.word_left` and so on, `palette.word_left` and so on | §2.13 |

Commands and keys added and keys changed in v0.6.10 (**Confirmed**. ADR-0089. The idea is in §3.6):

| Operation | Key | Command ID | Notes |
|---|---|---|---|
| Choose a color scheme | Ctrl+K Y | `view.set_theme` | §5.6. The argument is `theme` (a name). Without it, a box for choosing is shown |
| List of operations for this place | Shift+F10. Also ? in lists and the tree. Also Ctrl+K . in lists | `view.actions` | §3.6. In the tree it is `tree.context_menu`. With the mouse, a right click (v0.7.0. §2.21) |
| Refresh the list | F5 (context `list`) | `list.refresh` | A list that cannot be obtained again reports this |
| Format, format the selection | Ctrl+K E, Ctrl+K Shift+E | `lsp.format`, `lsp.format_selection` | v0.6.14 (ADR-0094. Confirmed). 04 §11.3.1. The rows below in this table are the same |
| Suggested fixes | Ctrl+K C | `lsp.code_action` | |
| Organize imports | None | `lsp.organize_imports` | From the menu and the palette |
| Function parameters | Ctrl+K Shift+I | `lsp.signature_help` | Again for the next form |
| Symbols of the document, symbols of the project | Ctrl+K N, Ctrl+K Shift+N | `lsp.document_symbols`, `lsp.workspace_symbols` | |
| Character check | Ctrl+K Shift+C | `view.check_characters` | v0.6.15 (ADR-0095. **Confirmed**). 04 §7.4. The next 8 rows in this table are the same |
| Table view | Ctrl+K Shift+V | `view.toggle_table` | 04 §2.5. The argument is `delimiter` (one character) |
| Remove duplicate lines | Ctrl+K Shift+X | `edit.remove_duplicate_lines` | 04 §2.1.4 |
| Extract lines | Ctrl+K Shift+F | `search.extract_lines` | 04 §7.3 |
| Extract lines that do not match | Ctrl+K N (context `input`) | `search.toggle_invert` | Only in the field for extracting lines |
| Next cell, previous cell, cell below | Tab, Shift+Tab, Enter (context `table`) | `table.next_cell`, `table.previous_cell`, `table.cell_below` | |
| Add a row to the table | Ctrl+K Enter (context `table`) | `table.insert_row` | |
| To a row with a different number of columns | F7, Shift+F7 (context `table`) | `table.next_irregular`, `table.previous_irregular` | |
| Mark, go to, and fix in the character check list | Space, Enter, Ctrl+D or Ctrl+Enter (context `char_check`) | `chars.toggle`, `chars.open`, `chars.apply` | §3.6 |
| Run a task, run it again | Ctrl+K Shift+R, Ctrl+K Shift+A | `task.run`, `task.rerun` | v0.6.16 (ADR-0096. **Confirmed**). 04 §12. The next 8 rows in this table are the same. The argument of `task.run` is `name`. Without it, the frame is shown |
| Type a command to run, open `tasks.toml` | None | `task.run_command`, `task.edit` | From the menu, the palette and the task frame. The argument of `task.run_command` is `command` |
| Show the output of the task | Ctrl+K Shift+O | `task.show_output` | |
| Stop the task and the external command | Ctrl+K Shift+Q | `task.stop` | Also ends reading standard input at what has arrived |
| Next place, previous place in the output | F4, Shift+F4 | `task.next_result`, `task.previous_result` | From any tab |
| Open the place on a line of the output | Enter (context `task_output`) | `task.open_result` | |
| Pass through an external command | Ctrl+K Shift+P | `edit.filter_command` | 04 §2.6. The argument is `command`. Without it, the field is shown |
| Follow the end | Ctrl+K Shift+L | `view.toggle_follow` | 04 §5.7 |
| Choose and insert a snippet | Ctrl+K Shift+S | `snippet.insert` | v0.6.17 (ADR-0097. **Confirmed**). 04 §2.7. The next 4 rows in this table are the same. The argument is `prefix`. Without it, the frame is shown |
| Open `snippets.toml` | None | `snippet.edit` | From the menu and the palette |
| Next place to fill in, previous place, leave | Tab, Shift+Tab, Esc (context `snippet`) | `snippet.next`, `snippet.previous`, `snippet.end` | Only inside a snippet |
| Diagnostic list | Ctrl+K Shift+M | `lsp.diagnostics` | 04 §11.3.3 |
| Completion in documents without a language server | Ctrl+Space, Ctrl+K Space | `lsp.complete` | 04 §11.3.2 |
| Start or stop recording key operations | Ctrl+K Shift+K, Shift+F9 (contexts `editor` and `input`) | `macro.toggle_record` | v0.6.21 (ADR-0103. **Confirmed**). 04 §2.8. The next 6 rows in this table are the same |
| Play the recording | Ctrl+K Shift+G, F9 | `macro.play` | |
| Play a chosen number of times | Ctrl+K Shift+H | `macro.play_times` | The argument is `times`. Without it, the field is shown |
| Go to implementation | Ctrl+K Shift+J, Ctrl+F12 | `lsp.goto_implementation` | 04 §11.3 |
| Go to type definition | Ctrl+K Shift+Y | `lsp.goto_type_definition` | 04 §11.3 |
| Add a table column to the right, to the left | Ctrl+K + (context `table`), none | `table.insert_column_right`, `table.insert_column_left` | 04 §2.5 |
| Delete the table column | Ctrl+K - (context `table`) | `table.delete_column` | 04 §2.5 |
| Non-ASCII characters to `\uXXXX`, `\uXXXX` to characters | None | `edit.to_unicode_escape`, `edit.from_unicode_escape` | v0.6.22 (ADR-0104. **Confirmed**). 04 §2.10 |
| Go to definition, references | F12, Shift+F12 | `lsp.goto_definition`, `lsp.references` | From v0.6.22, searches by name when there is no language server (as above). 04 §11.3.4 |
| "Run" in the menu | R (after opening the menu) | `menu.open_run` | §7.1.1 |
| Column selection | Ctrl+K V | `selection.toggle_column` | 04 §2.3. With the mouse, drag while holding Alt |
| Fold, close all, open all | Ctrl+K [, Ctrl+K 0, Ctrl+K 9 | `view.toggle_fold`, `view.fold_all`, `view.unfold_all` | 04 §2.4 |
| Close the list | Esc (context `list`) | `list.close` | §3.6 |
| Search within the list | / (context `list`) | `search.find` | In history, filtering (`git.log_filter`); in the tree, open by file name (`file.find`) |
| fetch | F in the history list too | `git.fetch` | **Changed**: F in history was filtering. Filtering is / |
| Discard changes | Delete in the change list too | `git.discard` | D stays as it is |
| Stash, add an LFS pattern | N in each list too | `git.stash`, `git.lfs_track` | |
| Compare the diff again | F5 in the diff view | `diff.refresh` | |
| Move one page in the palette and completion | PageUp, PageDown | `palette.page_up`, `palette.page_down`, `lsp.completion_page_up`, `lsp.completion_page_down` | |
| Move to the ends in menus and confirmations | Home, End | `menu.first`, `menu.last`, `confirm.first`, `confirm.last` | |
| Menu and help from input fields and the palette | F10, Ctrl+K M, Ctrl+K H | `menu.open`, `help.show` | |
| Quit from the palette and menus | Ctrl+Q | `app.quit` | |

Keys reworked in v0.6.0 (**Confirmed**. ADR-0078):

- Every operation that has a default key gets at least one key that arrives on every OS and terminal (Ctrl+letter, F keys, arrows and the like with or without Shift, Enter, Tab, Esc, Backspace, Delete, Space, letters, keys after Ctrl+K). The other keys in the tables above stay as aliases.
- Menus, the palette, help and the hint lines of lists show the keys that arrive everywhere first (`KeySeq::portable`).
- Ctrl+K is a prefix key. The one key pressed after Ctrl+K decides the command. Ctrl may be held. Esc cancels. When Japanese input is on, letters do not arrive, and this is reported.

| Operation | Key that arrives everywhere | Command ID | Aliases (do not arrive in some terminals) |
|---|---|---|---|
| Command palette | F1, Ctrl+K P | `palette.open` | Ctrl+Shift+P |
| Help | Ctrl+K H | `help.show` | — (F1 goes to the palette) |
| List of keys in effect | Ctrl+K K | `help.keys` | — |
| Open the key settings | none | `settings.open_keymap` | — |
| Menu | F10, Ctrl+K M. Once open, F, E, S, V, G, H move to a heading | `menu.open`, `menu.open_*` | Alt (press and release) |
| Save as | Ctrl+K S | `file.save_as` | Ctrl+Shift+S |
| Redo | Ctrl+Y | `edit.redo` | Ctrl+Shift+Z |
| Search the whole project | Ctrl+K F | `search.in_project` | Ctrl+Shift+F |
| Change list | Ctrl+K G | `git.changes` | Ctrl+Shift+G |
| Next tab, previous tab | Ctrl+K Tab, Ctrl+K Shift+Tab | `tab.next`, `tab.previous` | Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageDown, Ctrl+PageUp, Ctrl+F6, Ctrl+Shift+F6 |
| Show or hide the tree | Ctrl+B, Ctrl+K T | `tree.toggle` | — |
| Wrap | Ctrl+K Z | `view.toggle_wrap` | — |
| Move by word | Ctrl+K Left, Ctrl+K Right | `cursor.word_left`, `cursor.word_right` | Ctrl+Left, Ctrl+Right |
| Select by word | Ctrl+K Shift+Left, Ctrl+K Shift+Right | `select.word_left`, `select.word_right` | Ctrl+Shift+Left, Ctrl+Shift+Right |
| Go to the start, end of the document | Ctrl+K Home, Ctrl+K End | `cursor.doc_start`, `cursor.doc_end` | Ctrl+Home, Ctrl+End |
| Select to the start, end of the document | Ctrl+K Shift+Home, Ctrl+K Shift+End | `select.doc_start`, `select.doc_end` | Ctrl+Shift+Home, Ctrl+Shift+End |
| Delete by word | Ctrl+K Backspace, Ctrl+K Delete | `edit.delete_word_backward`, `edit.delete_word_forward` | Ctrl+Backspace, Ctrl+Delete |
| Go back to the previous position | Ctrl+K B | `cursor.back` | — |
| Move lines up, down | Ctrl+K Up, Ctrl+K Down | `edit.move_lines_up`, `edit.move_lines_down` | — |
| Duplicate lines down, up | Ctrl+K D, Ctrl+K Shift+D | `edit.duplicate_lines_down`, `edit.duplicate_lines_up` | — |
| Toggle comment | Ctrl+K / | `edit.toggle_comment` | Ctrl+/ |
| Select all matches | Ctrl+K L | `selection.select_all_matches` | Ctrl+Shift+L |
| Add a cursor above, below | Ctrl+K Shift+Up, Ctrl+K Shift+Down | `cursor.add_above`, `cursor.add_below` | — |
| Completion | Ctrl+K Space | `lsp.complete` | Ctrl+Space |
| Hover | Ctrl+K I | `lsp.hover` | — (Ctrl+K is the prefix) |
| Choose a conflict block | Ctrl+K 1 to Ctrl+K 4 (context `conflict`) | `conflict.take_*` | — |
| Toggle search conditions | Ctrl+K C, W, K, R, I (context `input`) | `search.toggle_*` | — |
| Replace all | Ctrl+K A (context `input`) | `search.replace_all` | — |
| Confirm (commit, replacement, bulk conversion) | Ctrl+D | `git.commit_confirm` and others | Ctrl+Enter |
| In the tree, go to the parent, make the chosen folder the root | Backspace, Ctrl+K Up, Ctrl+K Down (context `tree`) | `tree.parent`, `tree.set_root` | — |
| Tree context menu, new folder, duplicate, copy path, reload, collapse all, width | Ctrl+K ., Ctrl+K N, Ctrl+K D, Ctrl+K C, Ctrl+K R, Ctrl+K ←, Ctrl+K Shift+←→ (context `tree`. v0.6.5) | `tree.context_menu` and others (§2.7.1) | Shift+F10, F5 |
| Tree: OS file manager, default app, info, root back and forward, favorite folders | Ctrl+K E, Ctrl+K O, Ctrl+K I, Ctrl+K [, Ctrl+K ], Ctrl+K J (context `tree`. v0.6.5) | `tree.reveal_in_os` and others (§2.7.1) | — |
| Stop file operations, rename together | Ctrl+K Q, F2 with two or more marks (context `tree`), Ctrl+Enter, Ctrl+D (context `rename_list`. v0.6.11. **Confirmed**) | `tree.stop`, `tree.rename_many`, `tree.rename_apply` (§2.7.1) | ADR-0090 |
| Tree compare, folder comparison list | Ctrl+K = (context `tree`), Enter, H, R, F5, Esc (context `folder_compare`. v0.6.5) | `tree.compare`, `tree.compare_open` and others (§2.7.1) | — |

Keys taken by each OS and terminal (the ADR-0078 survey, from each terminal's default settings and official documentation. Only Windows Terminal was checked on real hardware):

| Environment | Keys taken or not arriving |
|---|---|
| Windows Terminal | Ctrl+Shift+P, Ctrl+Shift+F, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+Shift+Home/End. With two or more panes, Alt+arrows and Alt+Shift+arrows |
| GNOME Terminal | Does not tell Ctrl+Shift+letter from Ctrl+letter (Ctrl+Shift+Z becomes Ctrl+Z). Ctrl+Shift+F, Ctrl+Shift+G, Ctrl+PageUp/PageDown, Alt+1 to Alt+9 |
| Konsole | Does not tell Ctrl+Shift+letter apart. F3, Shift+F3, Ctrl+Shift+F, Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+Left/Right, Alt+digits, Ctrl+Tab, Ctrl+PageUp/PageDown |
| kitty | Ctrl+Shift+S, F, G, Z, P, Ctrl+Shift+Left/Right, Ctrl+Shift+Home/End, Ctrl+Tab |
| WezTerm | Ctrl+Shift+F, P, Z, Ctrl+Shift+Left/Right, Ctrl+Tab, Ctrl+PageUp/PageDown |
| Alacritty | Ctrl+Shift+F |
| tmux | Ctrl+B. By default Ctrl+Enter and Shift+Enter become Enter |
| GNOME desktop | Ctrl+Alt+Up/Down |
| macOS | Ctrl+Space, Ctrl+Up/Down, Ctrl+Left/Right (Spaces). F keys need Fn. Depending on the terminal settings, Option may not arrive as Alt. Cmd is used by the terminal app. Terminal.app may use Home, End, PageUp and PageDown without Shift to scroll the screen (not checked) |
| Other apps | Chrome's Gemini takes Alt+G |

Some key combinations cannot be distinguished on some terminals (such as Ctrl+H and Backspace in VT input), so they are checked on real hardware in M1, and the default bindings are reviewed if they cannot be distinguished (ADR-0034, 09 §6.1).

### 3.4 How the capability declaration is passed

**Confirmed**. The frontend declares its capabilities (§8) at startup, and bins passes them to `Core::new` through evo-app. When they change after startup (a change of GUI font or DPI, switching terminals and so on), this is reported with `CapabilitiesChanged`. The core does not receive capabilities as an argument every time.

### 3.5 Key binding settings (keymap.toml)

**Confirmed** (ADR-0046). User bindings are written in `evoeditor-config\keymap.toml` and layered over the default bindings (§3.3). The format is a list of `[[bind]]` entries with the following keys.

| Key | Content |
|---|---|
| `key` | The key combination. Example: `"ctrl+s"` |
| `command` | The command ID. The empty string `""` removes the default binding of that key |
| `when` | The context (`editor` if omitted). The four below |
| `args` | Command arguments (optional. A JSON-like value type, §3.1) |

There are four contexts: `editor`, `input`, `confirm` and `menu`. They correspond to where the focus is (§2.3), and a key is resolved only with the bindings of that context.

v0.2 adds two contexts (**Confirmed**, ADR-0053). `palette` is while the palette is open. `diff` is when a diff view has focus; if `diff` has no binding, it is resolved with the `editor` bindings (`diff` is a context inside `editor`).

v0.3 adds one context (**Confirmed**, ADR-0054). `tree` is when the file tree has focus.

**Confirmed** (v0.5.1, ADR-0072). When the editor has focus, contexts are resolved in order of priority: the completion and hover lists (v0.5), the diff view (`diff`), the results tab (`results`), the Git change list or commit document (`changes`, `commit`), then `editor`; the first one where a binding is found is used. For the tree (`tree`), after `tree`, `editor` is consulted only for combinations with Ctrl, Alt and function keys. This order is decided in one function in the core, and only that function is changed when contexts are added. The `view.actions` box (§3.6) uses the same function, so the places where a key works and the places where it is listed as an action agree (v0.6.12. ADR-0092).

v0.4 adds three contexts (**Confirmed**, checked by the user on 2026-12-18; decided in the v0.4 implementation). `results` is the results tab of project-wide search, `changes` is the Git change list tab, and `commit` is the Git commit message document. All are contexts inside `editor`, resolved with the `editor` bindings if there is no binding. v0.4.8 adds R (`search.replace_in_project`), Space (`search.toggle_replace_line`) and Ctrl+Enter (`search.replace_in_project_apply`) to `results` (ADR-0065). v0.4.9 also binds Ctrl+D in `results` and `commit` to confirm (for terminals where Ctrl+Enter does not arrive, ADR-0066). In v0.4.10, the list of folder-wide batch conversion (`file.convert_folder`) also opens in the `results` context, and Space, Ctrl+Enter, Ctrl+D and Esc are used with the same meaning as for replace (ADR-0067).

```toml
[[bind]]
key = "ctrl+shift+e"
command = "file.reopen_with_encoding"
args = { encoding = "shift_jis" }

[[bind]]
key = "ctrl+y"
command = ""
```

When the same pair of `key` and `when` overlaps, the user's binding wins over the default. Unknown command IDs and unreadable keys are warned about and ignored. From v0.6.9, saving in evoeditor rereads them (06 §6.5. Confirmed).

Widened in v0.6.0 (**Confirmed**. ADR-0078):

| Key | Contents |
|---|---|
| `key` | Two keys pressed in sequence can be written, separated by a space (`"ctrl+k g"`). Only a key with Ctrl or Alt can be a prefix. If the second key is pressed with `ctrl+` and has no binding, the binding without `ctrl+` is used |
| `os` | The OSes the binding is used on: `"windows"`, `"linux"`, `"macos"`, or an array of them. When omitted, every OS. An unknown name is warned about, and the binding is not used |
| `when` | Every context can be written: `editor`, `input`, `confirm`, `menu`, `palette`, `diff`, `tree`, `results`, `changes`, `commit`, `completion`, `hover`, `branches`, `stashes`, `commit_view`, `conflict`, `log` (v0.6.1), `tags`, `remotes` (v0.6.2), `rebase_todo` (v0.6.3), `folder_compare` (v0.6.5), `reflog`, `worktrees`, `bisect`, `lfs`, `sparse` (v0.6.7), `rename_list` (v0.6.11), `snippet` (v0.6.17. Looked at after the completion list), `list` (v0.6.10. Common to all list tabs. Looked at after the context of each list and before `editor`) |

- When a sequence starts with a key, the prefix wins over a binding of that key alone (in the same context).
- `help.keys` (Ctrl+K K) shows the keys in effect in a new tab, in a form that can be pasted into `keymap.toml` as is (`bind = [ { key = …, command = …, when = … }, … ]`). Keys that do not arrive in some terminals get a marker comment at the end of the line. `evoeditor --keys` writes the same to standard output from a terminal.
- `settings.open_keymap` opens `keymap.toml` in a tab ("File" menu). On the first start, a template with only explanations is written.

```toml
[[bind]]
key = "ctrl+k e"
command = "file.reopen_with_encoding"
args = { encoding = "shift_jis" }

[[bind]]
key = "ctrl+t"
command = "tab.next"
os = ["linux", "macos"]
```

### 3.6 Unified operations (v0.6.10)

**Confirmed** (ADR-0089). The same key is used everywhere for the same action. When adding a key, first match it to this table.

| Key | Action | Examples |
|---|---|---|
| Enter | Open, decide | The diff of a change, the contents of a commit, a file in the tree |
| Space | Mark, unmark | Staging, folders to check out, selection in the tree |
| N | Create, add | Branch, tag, remote, working tree, stash |
| F2 | Rename | Branch, remote, tree |
| Delete | Delete, discard (confirmed first) | Branch, stash, change, a file in the tree |
| F | fetch | Git lists |
| F5 | Refresh | Every list, the tree, the diff view |
| / | Search, filter | Every list, history filtering, the tree |
| Esc | Go back one step | Close a box, clear highlighting, close a list |
| ? | List of operations for this place | Every list, the tree |
| Ctrl+D (Ctrl+Enter too) | Run with what was written | Commit, replace, batch conversion, rebase plan |

- A **list** is search results, a Git list (changes, branches, stashes, history, commit contents, tags, remotes, reflog, working trees, bisect, LFS, folders to check out), a folder comparison, the character check (v0.6.15), or the output of a task (v0.6.16) tab.
- The guide on the first line of a list adds `? Actions` at the start and F5 and Esc at the end. When the width is not enough, the right side is cut off, so `?` is put first.
- `list.close` (Esc) stops a running search or comparison if there is one. Next, it clears the selection and match highlighting if there is any. If there is neither, it closes the tab. In the plan list (rebase) and the list of folders to check out, their own "Cancel" takes effect first.
- `list.refresh` (F5) runs search and comparison again with the same conditions, and rereads a Git list. For something that does not change, such as commit contents, it reports that.
- The `view.actions` box lists the key bindings of the place in the same order as the guide line (the often used ones first), with the keys on the right. Typing characters narrows the list. In editing panes, it lists the often used editing operations, such as cut, copy, go to definition, and search, that can be used now (from v0.7.0, unusable ones are not shown. §2.21).
- The keys of lists and the tree also work with the full-width letters, digits and symbols (`？`, `Ｎ`, and so on) typed with Japanese input left on.
- Every list opened from the tree moves focus to the list. Only search results had been left with focus on the tree, and this was fixed.
- In the list for renaming together and in the commit message, `view.actions` also shows the actions of that place (v0.6.12. **Confirmed**, ADR-0092).

## 4. Display model (ViewModel)

### 4.1 Request

The frontend asks for the display model of the visible range with `ViewRequest { view_id, anchor, rows }`. `anchor` is the scroll anchor of §4.3.

### 4.2 Content

| Element | Content |
|---|---|
| Line (`DisplayLine`) | Logical line number, **byte range within the logical line** (for very long lines only part is passed, ADR-0033), **line version number** (used to invalidate caches, ADR-0040), the list of text spans (`Span { range, style }`), virtual characters (IME uncommitted text, control character notation (§4.4), future inlay hints), virtual lines (blank lines for diff alignment). IME uncommitted text is inserted as virtual characters and its range is shown with the `Preedit` decoration |
| Blocks between lines | Generic elements inserted between lines (§7.2). Details are decided before v0.2 (ADR-0040) |
| Wrapping | The core does not wrap. The frontend splits logical lines into display lines with evo-layout. For long lines, computation starts at an intermediate position from wrap markers (ADR-0033) |
| Selections and cursors | List of ranges, primary cursor, cursor shape (insert, overwrite), secondary cursors |
| Decorations | §5 |
| Gutter | Line numbers, diff marks, diagnostic marks, blame column text (v0.6.1. `Gutter::blame`. The column width is `ViewModel::blame_width`, included in `gutter_digits`. ADR-0079. Confirmed) |
| Scroll information | Total line count (an estimate is fine), current position. Used for the scrollbar (how the TUI draws it is in §4.7) |

- The line version number only needs to be "a value that changes when the line's content or a display setting affecting the line changes". How it is computed (the document version number at which the line last changed, a hash of the line content, etc.) is decided before implementation.
- The display model is built only for the visible range, and caches hold at most a few screens (ADR-0039).

### 4.3 Scroll anchor

**Confirmed** (ADR-0033). The scroll position is held as "the logical line visible at the top" + "a byte position within that line". The display line containing that byte position is shown at the top of the screen. Fractions in pixel units in the GUI are held by the frontend; the core does not know them.

- Because it is held as a byte position rather than a display line number, the place being viewed does not shift when the wrap width changes.
- Even for a file with a single 100MB line, display can start from a position in the middle of the line. evo-layout starts computation from wrap markers (pairs of display line number and byte position at fixed byte intervals) (ADR-0033).
- The v0.1 implementation holds the top logical line and horizontal scroll (in measurement units). At the start of v0.2, the view anchor is changed to "logical line + byte position within the line" (ADR-0052). Horizontal scroll is used only in views that do not wrap. Diff views hold aligned line numbers (§2.6).
- v0.2 implementation: wrapping views hold "logical line + byte position within the line" and, before use, adjust it to the start of the display line containing that position (so it stays near the place being viewed even if the width or text changes). Non-wrapping views keep the top logical line and horizontal scroll.
- The calculation that turns fractions into a number of lines uses `SmoothScroll` of evo-front (v0.6.31. ADR-0114). `ScrollInfo` tells whether an end was reached. The GUI asks for one more line than is visible, and draws the cut lines at the top and bottom.

### 4.4 Display column rules

**Confirmed** (ADR-0031). This defines how text characters are represented in the display model. Notations are inserted as virtual characters, and no control characters are left in text spans (B6). Display columns are counted by evo-layout with the measurement trait. Values marked "draft" are draft defaults of settings.

| Target | Display | Decoration | Display columns |
|---|---|---|---|
| Tab (U+0009) | Space up to the next tab stop. TAB is not sent to the terminal; it is drawn with spaces | `Whitespace` if whitespace display is on | Up to the next tab stop. The tab width is a setting (default 4 draft, ADR-0036) |
| Line breaks (CRLF, LF, CR) | Not shown as characters. They separate lines | `Whitespace` if display is on (kinds distinguished, FR-107) | 0 |
| C0 control characters (U+0000–U+001F except tab and line breaks) and DEL (U+007F) | Virtual characters of the form `^@`–`^_`, `^?` (e.g. ESC is `^[`) | `ControlChar` | Number of characters of the notation (2) |
| C1 control characters (U+0080–U+009F) | Virtual characters of the form `<U+0085>` | `ControlChar` | Number of characters of the notation |
| Bidirectional text control characters (U+061C, U+200E, U+200F, U+202A–U+202E, U+2066–U+2069) | Shown by default in the form `<U+202E>`. Can be hidden by a setting (even when hidden, direction control does not take effect) | `ControlChar` (Trojan Source, CVE-2021-42574) | Number of characters of the notation |
| Standalone zero-width characters (U+200B, U+2060, U+FEFF inside text, etc.) | Shown by default in the form `<U+200B>`. Can be hidden by a setting | `ControlChar` | Number of characters of the notation |
| ZWJ, ZWNJ and variation selectors inside a grapheme | Drawn as they are as part of the grapheme (emoji ZWJ sequences and variants are not broken) | None | Included in the grapheme width |
| Zero-width characters (combining characters, etc.) | Drawn as one grapheme with the previous character | None | 0 |
| Invalid graphemes (combining characters without a preceding base: at line start or right after a control character notation) | Drawn with a dotted circle (U+25CC) supplied | `ControlChar` | Width of the supplied character |
| Noncharacters (U+FFFE, U+FFFF, etc.) | Shown in the form `<U+FFFE>` | `ControlChar` | Number of characters of the notation |
| East Asian ambiguous-width characters | Drawn as they are | None | Setting (default half-width. Symbols such as ① and ※ are always 2. FR-303, 06 §4.5) |
| Ideographic space (U+3000) | Drawn as it is | `Whitespace` if display is on | 2 |

- Only CR, LF and CRLF are treated as line breaks (04 §1.1). U+000B, U+000C, U+0085, U+2028 and U+2029 are not line breaks and are shown according to the table above.
- File names, OS error messages, search field strings, and future LSP and Git messages also have the same rules applied before being put into the display model (ADR-0031).
- A cursor inside a control character notation treats the whole notation as one grapheme (it is not placed in the middle).

### 4.5 Wrapping and line-breaking rules

**Confirmed** (ADR-0052). Whether to wrap is toggled per view (`view.toggle_wrap`, Ctrl+K Z. ADR-0078, ADR-0080), and the default for new views is `display.wrap` (false). A view created by splitting follows the original view.

| Item | Rule |
|---|---|
| Width | Wrap at the text width of the pane (the width of `Resize`) |
| Break points | After spaces and tabs, before and after full-width characters. Not inside runs of half-width alphanumerics and symbols (in the middle of a word). When one word exceeds the width, break in the middle |
| Trailing spaces | Spaces and tabs that go past the width stay on the previous display line (no space is shown at the start of the next display line). A cursor after them is shown at the right edge |
| Line-breaking rules (`display.kinsoku`, default true) | Enforced only by pushing out. When a character that must not start a line (table below) comes at the start of a display line, or a character that must not end a line comes at the end of a display line, it is sent to the next display line together with the previous character. If enforcing would leave no place to break, it is not enforced. No hanging punctuation |
| Indent of continued lines (`display.wrap_indent`, default true) | Continued display lines are drawn indented by the width of the spaces at the start of the logical line (spaces, tabs and full-width spaces). They wrap at the width minus the indent. If the indent is more than half the text width, there is no indent. The indent is space that is not in the text; clicking it puts the cursor at the start of that display line (v0.6.22. Confirmed, ADR-0104) |
| Tabs | Aligned to tab stops counted from the start of the display line (including the indent on an indented line) |
| Line numbers | Shown only on the first display line of a logical line |
| Cursor at a boundary | A position at a display line boundary is shown at the start of the following display line |
| Up/down movement, Page Up/Down, wheel | Move by display lines. Up/down movement keeps the display column within the display line. Home and End go to the start and end of the logical line (same as v0.1) |
| Very long lines | A display line always breaks at fixed positions every 16KB (wrap markers, ADR-0033). The start of a display line can be found just by counting from that marker, so it can be computed quickly regardless of line length |

| Kind | Characters |
|---|---|
| Must not start a line | `、。，．・：；？！‼⁇⁈⁉）］｝」』】〕〉》〙〗〟’”｠»ゝゞヽヾ々` and half-width `,.:;?!)]}` |
| Must not end a line | `（［｛「『【〔〈《〘〖〝‘“｟«` and half-width `([{` |

- Small kana (ぁ, っ, ャ, etc.) and the long vowel mark (ー) are not covered (weak rules. Adding them by a setting is for a later version).

### 4.6 Whitespace and line break display

**Confirmed** (ADR-0053). Whether to show them is toggled per view (`view.toggle_whitespace`), and the default for new views is `display.show_whitespace` (false).

- The core adds the `Whitespace` decoration to spans of spaces, ideographic spaces and tabs. The text strings do not change (B6). For a line break, `Whitespace(CrLf / Lf / Cr)` is added as a zero-width virtual span (whose text span is the line break bytes) after the last display line of the logical line. It is not added when the line continues off to the right and is not visible.
- The frontend decides the symbols. The TUI draws spaces as `·`, ideographic spaces as `□`, tabs as `→`, and line breaks as `↵` (CRLF), `↓` (LF), `←` (CR), in a dim color. Symbols that do not take one column when ambiguous width is counted as full-width are replaced with `.`, `>` and `$`. The line break symbol is shown in one column after the line.

### 4.7 Vertical scrollbar (TUI)

**Confirmed** (ADR-0060. On 2026-12-19 the user decided to include it in the same version as the color scheme). Details are **Proposed** (to be confirmed after checking on real hardware).

- A vertical scrollbar is shown in the rightmost column of the editing pane. The text width becomes narrower by that amount. In side-by-side diff views, only one is shown at the right edge of the pane.
- It is not shown when the pane is narrow (the text is less than 10 columns).
- Position and length are computed from the scroll information of the display model (§4.2: total line count and top logical line). The thumb length is the ratio "text lines ÷ total lines" (minimum 1 line), and the position is the ratio "top line ÷ (total lines − text lines)". When everything fits on the screen, the thumb fills the whole bar. When wrapping, it counts logical lines, so it is approximate.
- It is shown even when the document fits on the screen (so that the text width does not change as it appears and disappears).
- Colors are decided by the theme's `ui.scrollbar` (track) and `ui.scrollbar.thumb` (thumb) (§5.4). In `terminal`, the track is not drawn and the thumb is drawn in reverse video.
- The mouse wheel works over the bar as before, as long as it is over the pane.
- Pressing the bar scrolls to the line that brings the middle of the thumb there. Moving while pressed makes it follow. Pressing on the thumb itself does not move it. The cursor does not move (the same as the wheel). The side-by-side diff view works the same (v0.6.9. Confirmed, ADR-0088).

## 5. Decorations and styles

All decorations are expressed as ranges of logical positions and kinds, and the frontend decides colors with the theme. The enumeration of kinds has `#[non_exhaustive]` (B8).

| Kind | Use |
|---|---|
| `Selection`, `Cursor` | Selections and cursors |
| `SearchMatch`, `SearchCurrent` | Search matches and the current match |
| `Preedit` | The range of IME uncommitted text inserted as virtual characters (underline, etc.) |
| `Whitespace` | Display of spaces, ideographic spaces, tabs and line breaks (FR-107). Line break kinds (CRLF, LF, CR) are also distinguished |
| `ControlChar(kind)` | Notation of control characters, bidirectional text control characters, zero-width characters and invalid graphemes (§4.4). Kinds (C0 and DEL, C1, bidirectional, zero-width, invalid) are distinguished, and bidirectional ones get a conspicuous look (ADR-0031, Confirmed) |
| `Syntax(name)` | Syntax highlighting. Names are semantic names such as `keyword` and `string` |
| `Diagnostic(severity)` | LSP diagnostics |
| `DiffLine(kind)`, `DiffInline(kind)` | Diff lines and intra-line differences (added, removed, changed) (FR-502, FR-503). v0.1 uses only `DiffLine` (§5.2) |
| `Suggestion` | A range inserted as virtual characters as a completion candidate (dim color, etc.). Candidates carry the version number they are based on and are discarded if old. Not used in v0.1, but the type is included (ADR-0043) |
| `Named(name)` | A generic named decoration. The name is a style name (e.g. `pro.merge.conflict`). The paid edition and future extensions express things with this instead of adding new kinds to the public side. If the theme does not have the name, it is drawn with the default look (ADR-0040, Confirmed) |

Styles are expressed as a hierarchy of semantic names (e.g. `diff.added`, `syntax.keyword`, `control.bidi`), and theme files map names to colors and typefaces. The theme format is in §5.3 (OQ-13, confirmed in ADR-0054).

### 5.1 Default colors

**Confirmed** (ADR-0046). The default look is made with only the terminal's 16 colors (it follows the terminal's color scheme, so it is readable on both light and dark terminals). 24-bit color is used only when the terminal supports it (capability declaration, §8). The theme format (OQ-13) is decided in v0.3 (§5.3). In v0.1, the mapping from style names to colors is built into the implementation.

**Confirmed** (revised by ADR-0059). The default theme `default` is a calm dark color scheme in 24-bit color (§5.4). The 16-color-only look of this section is kept as the built-in theme `terminal`. Terminals that can use only 16 colors use `terminal`.

### 5.2 How diffs are shown in v0.1

**Confirmed** (ADR-0046). Diff results are shown in a read-only temporary view. Each line gets a `DiffLine` decoration (added, removed, changed) and is shown line by line. Intra-line differences (`DiffInline`), hunk operations and side-by-side display are in v0.2. The scope details are in 04 §7.1.

### 5.3 Syntax colors and themes (v0.3)

**Confirmed** (ADR-0054, OQ-13).

Syntax highlighting (04 §9) is passed as `Syntax(name)` decorations. Names are tree-sitter capture names unified into about 20: `keyword`, `keyword.control`, `keyword.operator`, `string`, `string.escape`, `character`, `number`, `constant`, `constant.builtin`, `comment`, `comment.doc`, `function`, `function.builtin`, `function.macro`, `type`, `type.builtin`, `variable.builtin`, `variable.parameter`, `property`, `attribute`, `label`, `tag`, `operator`, `punctuation`, `markup.heading`, `markup.link`. Style names are prefixed with `syntax.` (`syntax.keyword`, etc.).

Theme format:

| Item | Content |
|---|---|
| Location | `themes\<name>.toml` in the settings location (06 §6.1). Chosen with the setting `display.theme` (default `"default"`) |
| Built-in | `default`, `midnight`, `forest`, `graphite`, `light`, `paper`, `mist`, `contrast-dark`, `contrast-light` (§5.4), and `terminal` (only the terminal's 16 colors, §5.1). If a file with the same name exists, the file wins. Following `inherits` stops at a built-in name, which is placed at the bottom (ADR-0059) |
| Format | `version` (1), `inherits` (optional; the name of the theme it is based on), and a `[styles]` table. The table's keys are style names, and values are tables with `fg`, `bg`, `bold`, `italic`, `underline` |
| Colors | Names of the terminal's 16 colors (`black`, `red`, …, `bright_white`), `#rrggbb`, `default` (the terminal's color) |
| Name lookup | If a name is missing, look for the name with the part after the last `.` removed (`syntax.keyword.control` → `syntax.keyword` → `syntax`). If none is found, the default look |
| Terminals without 24-bit color | `#rrggbb` is replaced with the nearest color available according to the capability declaration (§8). With 256 colors, it is chosen by how close it looks (OKLab distance) (v0.6.10. ADR-0089) |
| Errors | Unknown style names and unreadable colors are warned about and ignored. If the theme cannot be read, a warning is given and `default` is used. A cycle in `inherits` is an error |

```toml
version = 1
inherits = "default"

[styles]
"syntax.keyword" = { fg = "blue", bold = true }
"syntax.string" = { fg = "#a0c070" }
"syntax.comment" = { fg = "bright_black", italic = true }
```

- Decoration style names: `selection`, `search.match`, `search.current`, `preedit`, `preedit.target` (the clause being converted. v0.6.31), `whitespace`, `control`, `control.bidi`, `diff.added`, `diff.removed`, `diff.changed`, `diff.inline.added` and so on, `diagnostic.<severity>`, `diagnostic.unencodable` (characters that cannot be represented in the save encoding. v0.4.7. Red underline in terminal colors), `suggestion`, `syntax.<name>`, and `Named` names. The built-in `terminal` has only `syntax.*`; the others keep the look of §5.1. `default` also has the names of §5.4. If the theme has a name, only that item is overridden. Items with a background (`bg`) are drawn in that color instead of reverse video (ADR-0059). Selections and search matches are layered over syntax colors.
- The theme color rules (NFR-403, §5.4.2) are checked on all built-in themes except `terminal`. User themes are not checked.
- Themes are read at startup. From v0.6.9, they are also read when the settings are reread (06 §6.5. Confirmed).

### 5.4 Built-in color schemes (ADR-0059, ADR-0089)

**Confirmed** (ADR-0059): The default theme `default` is a calm dark color scheme in 24-bit color, shifted toward purple. The division into roles and the color values below are also **Confirmed** (v0.6.10. ADR-0089).

A theme decides only the colors of the following roles. The assignment to style names is the same in every theme. The implementation (`theme/palette.rs`) is the source of truth for the values, and the values below are those of `default`.

#### 5.4.1 Roles and assignment

| Role | `default` | Where used (style names) |
|---|---|---|
| Ground | `#231f2c` | The focused editing pane (`ui.text`) and tree (`ui.tree.focused`), the front tab, the field being typed in (`ui.field.active`) |
| Back surface | `#130f1a` | An editing pane (`ui.text.inactive`) and the tree (`ui.tree`) without focus |
| Front surface | `#2c2735` | The tab band, menus, the palette, completion and hover, the surface of input fields and notices (`ui.panel`), the scrollbar track |
| Surface further in front | `#363141` | The status display, fields not being typed in (`ui.field`), selected rows in places without focus (`*.inactive`), the root name of the focused tree |
| Line with the cursor, selection | `#292532`, `#423855` | `current_line`; `selection` and `bracket.match` |
| Text | `#d5d2dc` | `ui.text`, `syntax.property` |
| Auxiliary text | `#a39fad` | Guidance (`ui.hint`), tabs that are not in front, blame |
| Unobtrusive text | `#7d7987`, `#494553` | Line numbers, `suggestion`, items that cannot be used now (`ui.disabled`). Whitespace symbols, `~`, separators |
| Accent | `#c1a9ed` | Key names (`ui.key`), the root name, the line number of the cursor line, Markdown headings |
| Focus fill | `#8064af` (text on it is `#fdfdfe`, bold) | Only the places in §5.5 |
| Syntax | `#c9abec`, `#99bbf8`, `#94cb95`, `#e5ae78`, `#68cecd` | Keywords and tags; functions; strings; numbers and constants; types, attributes and labels |
| Comments | `#948f9e`, italic | `syntax.comment` |
| Errors and removals, additions, warnings and changes | `#e88384`, `#8bd0a3`, `#e9ca80` | `diagnostic.*`, `diff.*`, `tree.git.*`, `ui.notice.*` |
| The pale ground of each, and a pale blue ground | `#53282a`, `#24463b`, `#443922`, `#263a4e` | Diffs within a line, characters that cannot be saved, conflict blocks, the replacement range |
| Search matches, the current match | `#5d4a29`, `#edbb64` (text on it is `#201a10`) | `search.match`, `search.current` |
| Scrollbar thumb | `#5d5769` | `ui.scrollbar.thumb` |

The style names of the screen parts are as follows (v0.6.21 adds the decoration `word.match`. v0.6.17 adds the decoration `snippet.stop`. v0.6.15 adds the decoration `table.separator`. v0.6.14 adds `ui.popup.active` and `ui.gutter.fold`, plus the decoration `fold.summary`. v0.6.10 adds `ui.text.inactive`, `ui.tab.focused`, `ui.panel`, `ui.title`, `ui.disabled`, `ui.field.active` and `ui.field.label`, plus the decorations `list.current`, `list.current.inactive` and `tree.marked`): `ui.text`, `ui.text.inactive`, `ui.gutter`, `ui.gutter.current`, `ui.gutter.blame`, `ui.gutter.fold`, `ui.nontext`, `ui.separator`, `ui.tabbar`, `ui.tab.active`, `ui.tab.focused`, `ui.statusbar`, `ui.menubar`, `ui.menubar.open`, `ui.menu`, `ui.menu.selected`, `ui.palette`, `ui.palette.selected`, `ui.popup`, `ui.popup.selected`, `ui.popup.active`, `ui.popup.detail`, `ui.popup.code`, `ui.tree`, `ui.tree.focused`, `ui.tree.title`, `ui.tree.title.focused`, `ui.tree.selected`, `ui.tree.selected.inactive`, `ui.tree.dim`, `ui.panel`, `ui.title`, `ui.hint`, `ui.key`, `ui.disabled`, `ui.field`, `ui.field.active`, `ui.field.label`, `ui.choice.selected`, `ui.notice.error`, `ui.notice.warning`, `ui.scrollbar`, `ui.scrollbar.thumb`, `ui.cursor.secondary`.

`terminal` does not have the `ui.*` names and draws with the look of §5.1 (reverse video, underline, the terminal's 16 colors).

#### 5.4.2 Color rules

**Confirmed** (ADR-0089). The built-in themes except `terminal` satisfy the following. All are checked by tests.

| Rule | Value |
|---|---|
| Contrast of text and syntax (also on the ground, surfaces without focus, the selection and pale grounds) | 4.5 or more. 7 or more for high contrast |
| Contrast of line numbers and auxiliary displays | 3 or more. 4.5 or more for high contrast. Whitespace symbols, `~` and separators are excluded |
| Contrast between the focus fill and the surrounding surfaces | 3 or more. 4.5 or more for text on the fill |
| Surfaces with and without focus | A difference in perceived lightness (L in OKLab) of 0.055 or more. They are also different colors in 256 colors |
| Eye strain and blur | An upper limit is put on the saturation of grounds and text. Pure black and pure white are not used for grounds (except only the white of `contrast-light`). Complementary colors are not used on large adjacent surfaces |
| Number of colors | At most five for syntax (plus the gray of comments). One color for the focus fill |
| Color vision | Even when converted to how type 1 and type 2 color vision see them, the colors of added, removed and changed are far from each other |
| Not relying on color alone | Diffs have `+`, `-`, `~`; diagnostics have underlines and marks; the selection can be told by bold or underline too |
| 256 colors | Even after replacement, the text contrast is 7 or more, the contrast between the focus fill and the ground is 3 or more, and text on the fill is 3.5 or more. Surface colors do not turn into another tint |

### 5.5 How focus is shown (v0.6.10)

**Confirmed** (ADR-0089). The focus fill is put only where keys go now. Looking for the fill shows where the next key press will take effect.

| Where focus is | What gets the fill |
|---|---|
| Editing pane | The name of the front tab (`ui.tab.focused`). When split, only in the focused pane |
| List tab | The tab name and the selected row (`list.current`. The whole row including the line number column) |
| Tree | The selected row (`ui.tree.selected`). The root name is a light band |
| Input field | The label of the field being typed in (`ui.field.label`). The field's ground is one step deeper and underlined |
| Menu, palette, completion, confirmation | The selected item (`*.selected`, `ui.choice.selected`) |
| Help | The title row (`ui.title`) |

- **Surface colors** (**Confirmed**. Decided by the user on 2026-12-22): Of the tree and the editing panes, the side with focus uses the "ground" color and the side without focus uses the "back surface" color. The same applies between split panes. Before this, only the tree side changed, and with a single tab the editing side had no cue.
  - In dark themes the focused side is lighter, and in light themes it is close to white. Only in `contrast-dark`, whose ground is almost black, the side without focus is raised to gray instead.
  - The surface colors do not change when a menu, the palette or an input field is on top, so that they keep showing the side to return to. The ground of the text also stays visible while the box for choosing a theme is open.
  - In a user theme that changes only the background of `ui.text`, the surface of the editing panes does not change unless `ui.text.inactive` is written.
- Selected rows in places without focus remain with a faint surface and an underline (`*.inactive`). This is so that the position is known when coming back.
- While a menu, palette, input field, confirmation or help is on top, the fill of the panes and the tree below is removed.
- In `terminal`, the surface colors do not change. Reverse video is shown instead of the fill, and places without focus are shown with an underline.

### 5.6 Switching themes (v0.6.10)

**Confirmed** (ADR-0089).

| Name | Look |
|---|---|
| `default` | Dark, purple |
| `midnight` | Dark, blue |
| `forest` | Dark, green |
| `graphite` | Dark, gray (little tint) |
| `light` | Light, gray |
| `paper` | Light, paper (little blue) |
| `mist` | Light, blue |
| `contrast-dark`, `contrast-light` | High contrast |
| `terminal` | Terminal's 16 colors |

- `view.set_theme` (Ctrl+K Y, first in the "View" menu, the palette) lists the built-in themes and those in `themes\`. It starts at the current theme and shows "in use". The list can be narrowed by name or by description.
- While choosing, the whole screen is shown in that theme. Enter decides, and Esc restores the previous one. However the box is closed, the previous theme is restored unless a decision was made.
- Once decided, only `display.theme` of the user settings is rewritten. If there is none, it is added under `[display]` (the finer rules since v0.7.2 are in 06 §6.5.1). If there is no file, it is made from the template. Comments, other lines, the kind of line ending, and the BOM do not change.
- The content after writing is read first, and the file is replaced when only `display.theme` changes. When the way it is written does not allow that (such as `display = { … }` without the item), the settings cannot be read, or the location cannot be written, the settings are left untouched and this is reported. The chosen theme takes effect only for that run.
- When the settings of the open folder decide another theme, it is reported that that one will be used the next time it is opened.
- On 16-color terminals, every theme comes out as `terminal`. This is reported when the box is opened.
- It is not switched automatically by asking the terminal whether it is light or dark (startup would be slower in terminals that do not answer. ADR-0088).

## 6. Effects (Effect)

What `handle` returns as "things to be done outside". They are split into those for the frontend (evo-ui) and those for services (evo-core) (ADR-0035, Confirmed). The boundary version number protects only those for the frontend (B3).

### 6.1 For the frontend (evo-ui)

Returned by `Host::handle` and executed by the frontend.

| Kind | Content |
|---|---|
| `Redraw` | The ranges whose display needs updating (per view). evo-app combines them within one `handle`, and the frontend draws only once per frame (ADR-0035) |
| `Clipboard` | Requests to write and read. The result of a read is returned as `Paste` (source: clipboard) |
| `Notice` | A display to the user (message ID and arguments. The frontend translates, ADR-0012). Argument strings have the rules of §4.4 applied |
| `Command` (contract 0.11) | The ID of an operation registered by the frontend. The frontend runs it (v0.7.1. §2.22) |
| `Quit` | Quit. If there are unsaved documents, the core first shows a confirmation (Save / Don't save / Cancel), and does not issue `Quit` if saving fails. `Quit` is issued only after the confirmation (ADR-0036) |

### 6.2 For services (evo-core)

Executed by evo-app; results come back as the events of §3.2. They are not passed to the frontend.

| Kind | Content |
|---|---|
| `Job` | Job requests: loading, saving (04 §5), writing swap, search (including building the change set for replace all), parsing, diff, LSP and so on. Carries a number, the target document, the **version number** and an immutable copy of the text (an O(1) clone of ropey) (ADR-0035, ADR-0030) |
| `CancelJob` | Job number. Cancels a job that is no longer needed |
| `Timer` | Number and time. Asks to be woken with a `Timer` event at that time (swap timing, input pauses, etc.). The core has no clock, so it learns about elapsed time through this |

The end of a job (v0.6.11. **Confirmed**, ADR-0090): for each `Job`, exactly one `JobResult` is always returned, also when it was canceled. When it crashed partway or its thread could not be started, the failure of that kind (could not load, could not save, and so on) is returned. For kinds whose result cannot express a failure, a Notice is sent instead.

Jobs of extension points (ADR-0040) are issued in the same `Job` form and passed to evo-app's extensions. Extension points also include external input sources and decoration providers (which pass named decorations, virtual characters and blocks between lines) (ADR-0045, 02 §5).

## 7. Shell model (ShellModel)

The composition of the whole screen is passed as a tree of "what to display". v0.1 uses only one editing area, status, input fields (search, replace, path), confirmations, Notice and menus. The enumeration of elements has `#[non_exhaustive]` (B8).

### 7.1 Elements in v0.1

| Element | Content | Version |
|---|---|---|
| Editing area | View number. In v0.2 it is replaced by "panes and tabs" below | v0.1 |
| Status | List of items (§7.3) | v0.1 |
| Input field | Kind (search, replace, path), string, cursor, candidates | v0.1 |
| Confirmation | Message ID, arguments, options (pairs of message ID and command ID). Used for the quit confirmation (ADR-0036), the choice when there are unsavable characters (NFR-104), the external change confirmation (NFR-106) and so on | v0.1 |
| Notice | A display to the user. Message ID, arguments, severity | v0.1 |
| Menu | A tree of message IDs and command IDs (ADR-0012) | v0.1 |
| Panes and tabs | The split tree (§2.5.1). For each leaf, the list of tabs (name, unsaved mark, read-only mark, external change mark), the front tab, and its view number. The frontend uses this to measure pane sizes and returns them with `Resize` (§3.1) | v0.2 (ADR-0053) |
| Palette | The input string, the list of candidates (name with category, key display, positions of matched characters), the chosen candidate (§3.2.2) | v0.2 (ADR-0053) |
| File tree | The root folder name and the list of visible rows (depth, name, kind, expanded or not, loading, chosen or not). Whether it is shown, and its width. §2.7 | v0.3 (confirmed in ADR-0054) |

### 7.1.1 Menu composition

**Confirmed** (ADR-0046). There are five menus: File / Edit / Search / View / Help (six with "Git", added in v0.6. ADR-0075). Items are listed as pairs of IDs from the command registry (§3.2.2) and message IDs, and key displays are made from the current key bindings (§3.3, §3.5). Commands without keys (§3.3) can also be used from here. The F1 help is generated from the same registry and key bindings (no hand-written list is kept). Whether the menu can be opened with the Alt key alone is checked in M1 (§3.3).

Added in v0.6.0 (ADR-0077. Confirmed): Alt+F, Alt+E, Alt+S, Alt+V, Alt+G, and Alt+H open each heading directly. Separators can be placed inside a heading (moving up and down skips them). "Git" is narrowed to this order: change list, commit, amend / fetch, pull, push / branch list, create, switch, merge / stash, stash list / continue, abort / Other Git operations… (`git.more`). Removed operations are used from the palette.

Added in v0.6.1 (ADR-0079. Confirmed): "History" (`git.log`) in "Git", before "Branch list" (after a separator). "Toggle Ignore Whitespace in Diff" (`diff.toggle_ignore_whitespace`) in "View".

Changed in v0.6.1 (ADR-0080. Confirmed): The Alt+F to Alt+H default keys that open a heading directly are removed. Pressing and releasing Alt alone still opens the menu. Help, menus and the palette show the keys of the heading commands as "F10 → G" and "Ctrl+K M → G".

Added in v0.6.0 (ADR-0078. Confirmed): After the menu is opened (F10, Ctrl+K M, Alt), the first letters F, E, S, V, G and H move to that heading (Alt does not need to be held). Full-width letters from Japanese input and Caps Lock capitals count the same (v0.6.2). Headings show the letter, as in `File (F)`. F1 opens the palette instead of help. Help is opened with Ctrl+K H and from the "Help" menu.

Added in v0.6.5 (ADR-0084): a heading "Tree(T)" to the right of "View" (seven headings; T moves to it after the menu is opened). Its items, in order: Show/Hide Tree, Reveal Current File / New File, New Folder, Rename, Move to Recycle Bin, Move…, Duplicate, Copy Path / Open Folder, Parent, Set Selected Folder as Root, Drive List / Show Ignored Files, Show Hidden Files, Collapse All, Reload / Other Tree Commands… (the palette filtered by `Tree:`). Marks, undo, information, sort, back and forward, favorites, and compare are also placed here. The tree items in "File" and "View" move here. "Open Folder" and "Convert Encoding and Line Endings of Folder" also stay in "File".

What v0.6.11 adds (ADR-0090. **Confirmed**): in "Tree", "Rename Several" after "Rename", and "Stop File Operation" after "Undo".
Added in v0.6.16 (ADR-0096. Confirmed): a heading "Run (R)" to the left of "Git" (eight headings; R moves to it after the menu is opened). On a narrow screen the gaps between headings are closed, and if they still do not fit, the letters such as `(F)` are left out. Its items, in order: Run Task, Run a Command, Run Again, Stop / Task Output, Next Place, Previous Place / Open `tasks.toml`. "Filter Through a Command" is added to "Edit", and "Follow the End" to "View".

Added in v0.6.17 (ADR-0097. **Confirmed**): "Insert Snippet" and "Open Snippet Settings (snippets.toml)" in "Edit", and "List Diagnostics" in "View".

Added in v0.6.21 (ADR-0103. **Confirmed**): "Start/Stop Recording Macro", "Play Macro" and "Play Macro Multiple Times" in "Edit", and "Insert Table Column Right", "Insert Table Column Left", "Delete Table Column", "Go to Implementation" and "Go to Type Definition" in "View".

Added in v0.6.22 (ADR-0104. **Confirmed**): "Convert to \uXXXX" and "Convert \uXXXX to Characters" in "Edit".

Changed in v0.7.1 (ADR-0117. **Confirmed**): the contents of each heading are grouped into submenus, and one list holds at most 15 items. The orders written for each version above are replaced by the following tables. `/` is a separator line and ▸ is a submenu.

| Heading | Order |
|---|---|
| File (F) | New, Open, Open Folder, Go to File, Recent Files / Save, Save As, Save All / ▸ Compare, ▸ Encoding and Line Endings, ▸ Reload and Editing / ▸ Settings, ▸ Trust and Sign-in / Close Tab, Quit |
| Edit (E) | Undo, Redo / Cut, Copy, Paste, Select All / ▸ Selection and Cursors, ▸ Lines, ▸ Convert Characters, Toggle Comment / ▸ Code, ▸ Macro, Insert Snippet, Filter Through a Command |
| Search and Go (S) | Find, Replace, Find Next, Find Previous, Replace All / Find in Project, ▸ Project Search Results, Extract Matching Lines / Go to Line, Go to Matching Bracket, Go back, Go forward / ▸ Definitions and References, ▸ Diagnostics |
| View (V) | Command Palette, Show Messages / Toggle Word Wrap, Toggle Whitespace, Follow the End of the File On/Off, Set Language / ▸ Folding, ▸ Table (CSV, TSV), ▸ Diff, ▸ Characters / ▸ Tabs, ▸ Splits and Panes |
| Tree (T) | Toggle File Tree, Reveal Active File / New File, New Folder, Rename, Delete (to Recycle Bin), Undo File Operation / ▸ Move and Copy, ▸ Marks, ▸ Inspect and Open Outside / ▸ Root Folder, ▸ View Options, Other Tree Commands… |
| Run (R) | Run Task, Run a Command, Run Again, Stop the Running Task or Command / Task Output, Go to Next Place in Output, Go to Previous Place in Output / Open Tasks File (tasks.toml) |
| Git (G) | Git Changes, Commit, Amend Last Commit / Fetch, Pull, Push / History, ▸ Branches, ▸ Stash / Continue Operation, Abort Operation / Other Git operations… |
| Help (H) | Key Bindings, Export Key Bindings / Check for Updates, Version Information |

| Submenu | Order |
|---|---|
| File ▸ Compare | Compare with Saved, Compare with Local History / Compare with File, Compare with Open Document, Compare with Clipboard |
| File ▸ Encoding and Line Endings | Reopen with Encoding, Change Save Encoding, Change Line Ending / Convert Encoding and Line Endings in Folder |
| File ▸ Reload and Editing | Reload, Cancel Loading, Enable Editing |
| File ▸ Settings | Choose Color Theme / Open Settings File (config.toml), Open Key Bindings File (keymap.toml), Open Snippets File (snippets.toml), Open Tasks File (tasks.toml) / Reload Settings |
| File ▸ Trust and Sign-in | Trust This Folder, Stop Trusting This Folder / Sign In to GitHub, Sign Out of GitHub |
| Edit ▸ Selection and Cursors | Add Next Match to Selection, Select All Matches / Add Cursor Above, Add Cursor Below / Toggle Column Selection |
| Edit ▸ Lines | Indent, Outdent / Move Lines Up, Move Lines Down, Duplicate Lines Up, Duplicate Lines Down / Delete Lines, Join Lines, Remove Duplicate Lines / Sort Lines Ascending, Sort Lines Descending |
| Edit ▸ Convert Characters | Convert to Uppercase, Convert to Lowercase / Convert to Halfwidth Alphanumerics, Convert to Fullwidth Alphanumerics, Convert Halfwidth Katakana to Fullwidth / Convert Hiragana to Katakana, Convert Katakana to Hiragana / Convert to \uXXXX, Convert \uXXXX to Characters |
| Edit ▸ Code | Show completions, Rename symbol / Format document, Format selection / Code Actions, Organize imports |
| Edit ▸ Macro | Start/Stop Recording Macro, Play Macro, Play Macro Multiple Times |
| Search and Go ▸ Project Search Results | Replace in Project, Apply Replace in Project, Stop Find in Project |
| Search and Go ▸ Definitions and References | Go to definition, Go to Implementation, Go to Type Definition, Find references / Symbols in this document, Search symbols in the project / Show hover information, Show function parameters |
| Search and Go ▸ Diagnostics | Go to Next Diagnostic, Go to Previous Diagnostic, List Diagnostics |
| View ▸ Folding | Toggle Fold, Fold All, Unfold All |
| View ▸ Table (CSV, TSV) | Toggle Table View / Insert Table Row Below, Insert Table Column Right, Insert Table Column Left, Delete Table Column / Next Row with a Different Column Count, Previous Row with a Different Column Count |
| View ▸ Diff | Next Change, Previous Change / Take This Change, Revert This Change, Take Left into Right, Take Right into Left / Toggle Side-by-Side / Inline, Toggle Ignore Whitespace, Compare Again, Close Comparison |
| View ▸ Characters | Character Info, Check Characters, Count Characters / Next Unencodable Character |
| View ▸ Tabs | Next Tab, Previous Tab / Close Other Tabs, Reopen Closed Tab |
| View ▸ Splits and Panes | Split Right, Split Down / Next Pane, Previous Pane, Close Pane / Make Pane Wider, Make Pane Narrower, Make Pane Taller, Make Pane Shorter, Equalize Pane Sizes |
| Tree ▸ Move and Copy | Cut, Copy, Paste / Move, Duplicate, Rename Several / Stop File Operation |
| Tree ▸ Marks | Toggle Mark, Mark All in Folder, Clear Marks |
| Tree ▸ Inspect and Open Outside | Copy Path…, File Info, Compare / Reveal in File Manager, Open with Default App |
| Tree ▸ Root Folder | Open Folder, Parent Folder, Set Selected Folder as Root, Drives / Bookmarked Folders, Add Folder to Bookmarks / Back to Previous Root, Forward to Next Root |
| Tree ▸ View Options | Sort, Show/Hide Ignored Files, Show/Hide Hidden Files / Collapse All, Refresh |
| Git ▸ Branches | Branches, Create Branch, Switch Branch, Merge Branch |
| Git ▸ Stash | Stash, Stashes |

- **Keys**: ↑↓ to choose. On an item with a submenu, → or Enter opens it and moves to its first item. ← or Esc goes back to the parent. → on an item without a submenu, and → inside a submenu, move to the next heading; ← in the parent moves to the previous heading. The initials F, E, S and so on move to the heading from inside a submenu too.
- **Terminal screen**: a submenu is shown to the right of its parent; if it does not fit there, to the left; if it does not fit there either, over the parent, below or above the parent's row. It also opens with the mouse. In the list of operations, a submenu is shown indented under its item.
- **Items that cannot be used**: shown dimmed, as before. When nothing in a submenu can be used, its name is dimmed too (it can still be opened).

### 7.2 Generic elements

The paid edition's screens and future extensions are expressed only with the following generic elements, without adding dedicated types to the public side (ADR-0040, Confirmed). The content is worked out before v0.2 (Not started).

| Element | Example uses |
|---|---|
| Panel | A named area. Holds display model views or lists of items (PR review list, Git change list) |
| Floating element | A small window whose position is given as a logical position (completion candidates, hover descriptions) |
| Block between lines | An area inserted between logical lines (review comments, three-way merge operations). Placed in the display model (§4.2) |

### 7.3 Status items

| Item | Content | Version |
|---|---|---|
| Encoding | Name and whether there is a BOM | v0.1 |
| Line break | The kind of line break for new input (CRLF, LF, CR). Also indicates if they are mixed | v0.1 |
| Cursor position | Line and column (columns in graphemes, 04 §1.2) | v0.1 |
| Modified | Whether there are unsaved changes | v0.1 |
| Read-only | When the round-trip check failed, or while loading (ADR-0032) | v0.1 |
| Job progress | Progress of loading or search (`ShellEvent` in §3.2) | v0.1 |
| Language | The name of the syntax highlighting language. Not shown when not highlighting. Indicates when parsing was cut off (04 §9). For basic highlighting of documents over 2MB, "(basic)" (「(簡易)」 in the Japanese display) is appended to the name (04 §9.5, v0.4.2, ADR-0058) | v0.3 (confirmed in ADR-0054) |
| Restricted mode | The opened folder is not trusted (06 §6.6) | v0.4 |
| Branch | Git branch name (`git:<name>`, §2.8) | v0.4 |
| Difference from upstream | In the form `↑2 ↓1`. Indicates when there is no git or the folder is not trusted (§2.8) | v0.5 |
| Cursor count | "3 places" when there are two or more (04 §2.2) | v0.5 |
| Diagnostic counts | In the form `E2 W5` (§2.9) | v0.5 |
| Blame row commit | While the blame column is shown, the cursor row's short hash and subject (§2.8.1. ADR-0079. Confirmed) | v0.6.1 |
| Table column | In table view, the column number and heading, and the number of rows with a different number of columns (§2.15. ADR-0095. Confirmed) | v0.6.15 |
| Running | The task or external command that is running (§2.16. ADR-0096. Confirmed) | v0.6.16 |
| Recording, playing | Recording or playing key operations (§2.18. ADR-0103. Confirmed) | v0.6.21 |

The status display (ADR-0046) shows the items above in this form: file name ("New" if it has no name), modified, encoding and BOM, line break, read-only or loading, a warning when the confidence of encoding detection is low (04 §4.2), and the cursor position.

The settings location is not shown in the status. It is shown with `--version` and in the help (ADR-0041).

## 8. Capability declaration (Capabilities)

At startup, the frontend declares what it can do. bins passes it to `Core::new` through evo-app, and changes after startup are reported with `CapabilitiesChanged` (§3.4). The core adapts the display model accordingly (e.g. fewer decorations on terminals with few colors).

| Capability | TUI | GUI |
|---|---|---|
| Proportional fonts | No | Yes |
| Pixel-level scrolling | No | Yes |
| Number of colors | Depends on the terminal (16 / 256 / full color) | Full color |
| Show IME uncommitted text in place | Depends on the terminal (in Windows Terminal, the terminal shows it, 06 §4.2) | Yes |
| Mouse | Depends on the terminal | Yes |

## 9. Accessibility

The display model and shell model include the semantic information screen readers need (role, name, cursor position, selection). The GUI converts it into an AccessKit tree (NFR-402).

## 10. Tests

- Feed sequences of input through evo-testkit's headless frontend and compare the display model with JSON snapshots.
- Use fixed-width measurement to make results deterministic.
- Run the same scenarios on the TUI and GUI and check that the display models are the same (B5).
- Include tests that deliver results with old version numbers later, and check the rules for mapping or discarding (§3.2).
- Check with property tests and fuzzing that no control characters appear in display models built from arbitrary text or in the bytes evo-tui writes to the terminal (B6, §4.4).

## 11. Open questions

| Number | Subject |
|---|---|
| ~~OQ-13~~ | Theme format → confirmed in ADR-0054 (§5.3) |
