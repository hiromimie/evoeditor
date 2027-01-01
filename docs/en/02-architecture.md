# 02. Architecture

[English](02-architecture.md) | [日本語](../02-architecture.md)

> This is an English translation of the Japanese document [../02-architecture.md](../02-architecture.md). If the two differ, the Japanese version is correct (ADR-0073).

The core is a state machine without a loop, and the TUI and GUI are treated from the start as two equal frontends (ADR-0006). The boundary between the core and the screen is defined not by cells but by a logical view model. Frontends do not call the core directly; they go only through `Host`, the entry point in evo-ui (ADR-0035).

Status legend: **Confirmed** / **Proposed** / **Not started**.

## 1. Repositories and crate structure

The crates built first are limited to seven: evo-text, evo-ui, evo-core, evo-tui, evo-platform and evo-testkit, plus evo-app. The rest are split out when they are needed (ADR-0035, ADR-0045, confirmed). evo-app is a separate crate from M1. evo-platform is a separate crate from the start so that the rule of keeping crossterm and windows-sys inside evo-platform (06 §2) is kept from day one.

```
hiromimie/evoeditor (to be published, MIT OR Apache-2.0)
  crates/
    evo-text       Rope, position conversion, graphemes, change sets, selections
    evo-ui         Boundary types (input, view model, effects for the frontend, capabilities,
                   IME uncommitted text, diff decorations) and `Host`, the trait the frontend
                   sees as its entry point
    evo-core       Core (the whole workspace), Document and View (held by ID), input focus,
                   undo / redo, multiple cursors, search, command registry, keymap, settings model,
                   the `Env` and `LayoutQuery` traits, effects and events for services (jobs and their results)
    evo-tui        Terminal frontend (cell buffer, diff output, checking characters before sending to the terminal)
    evo-platform   Saving, watching, clipboard, terminal, starting processes (the only OS-dependent part)
    evo-testkit    Headless frontend, fake file system and clock, fixed-width measurement
    evo-app        The `Host` implementation, job and swap threads, the `LayoutQuery` implementation,
                   extension points (commands, views, jobs, shell regions, external input sources,
                   decoration providers). Has no loop
    evo-layout     Wrapping and display columns (through a measurement trait), wrap markers  ← the rest are added when needed
    evo-diff       Diff computation (no I/O)
    evo-encoding   Encoding detection and conversion (no I/O)
    evo-i18n       Resolving strings with Fluent. The string files are here too (v0.6.27. ADR-0109)
    evo-theme      Building themes, the built-in themes, and the color type (v0.6.27. ADR-0109)
    evo-front      Screen rules that are the same for every frontend (v0.6.31. ADR-0114)
    evo-workspace  Projects, file tree
    evo-syntax     tree-sitter
    evo-lsp        LSP client
    evo-vcs        Git (the PC's git from v0.5. ADR-0069) and GitHub communication
    evo-api        Entry point for the public API that the paid version, evo-ai and evo-automation may
                   use (v0.7.0. ADR-0045, ADR-0116). Re-exports are split into `front`, for building a
                   screen, and `app`, for assembly. The extension points, the change sets of evo-text,
                   evo-diff and evo-vcs are added when the extension points are made
  bins/evoeditor   The TUI executable. Assembles the platform, evo-app and evo-tui.

hiromimie/evoeditor-pro (private)
  crates/
    evo-gui        GUI frontend (GPUI. ADR-0115). Uses only `Host`
    evo-pro-*      Paid-only features (three-way merge, PR review, issues, and so on). Depend only on evo-api and register with the evo-app extension points
    evo-ai         (candidate) AI connection targets and mediation of completion and generation. Depends only on evo-api (ADR-0102)
    evo-automation (candidate) Entry point, permissions and JSON-RPC for external control. Depends only on evo-api (ADR-0102)
  bins/evoeditor-pro  The paid executable. Does the assembly and registers extensions
                      The loop for `--headless` also lives here (it uses no screen. ADR-0102)
```

### 1.1 Role of each crate

| Crate | Role | Grounds |
|---|---|---|
| evo-ui | Boundary types and the `Host` trait (`handle`, `view`, `shell`). Effects for the frontend (redraw, clipboard, Notice, quit) are here too. A JSON-like value type for command arguments is also here (no dependency on serde_json). Depends on no external crates | ADR-0035, 05 §2, §6 |
| evo-core | Core holds one whole workspace. It holds `Document` (text, undo, save state, version number) and `View` (selection, scroll anchor, sticky column) separately by ID, and also holds input focus. It defines the `Env` and `LayoutQuery` traits (the measurement types are in evo-layout) and the effects for services (jobs and their results). It has no I/O and no threads | ADR-0006, ADR-0028, ADR-0035 |
| evo-app | Implements `Host`. Holds the Core, builds `Env` and calls the Core. Runs service effects on threads and returns results and shell notifications to the Core. Holds the evo-app extension points (a list of traits) and takes on running the command IDs registered by extensions (there is one registry, in the Core. §5). Has no loop. It also holds the part of the startup procedure that does not depend on how the screen is built (v0.6.27. 04 §8.2). It also holds how the display language, the theme and the character widths are decided, and applying them again when the settings are reloaded (v0.6.31). It also holds reading the startup arguments, the calls that show no screen, and the text of the version information (v0.7.0) | ADR-0035, ADR-0040, ADR-0109, ADR-0114, ADR-0116 |
| evo-i18n, evo-theme | Strings and themes, used by every frontend. They do not hold the way of drawing (writing out terminal color codes, fonts) (v0.6.27) | ADR-0012, ADR-0109 |
| evo-front | Screen rules needed by both the terminal and the GUI: handling effects in one pass of the loop, how split panes are placed and how their sizes are reported, computing the scroll bar thumb, the fraction when scrolling within a line, converting between screen positions and text positions, and the text of the status bar and tab names. It does not draw, and touches neither the terminal nor fonts. Lengths are received in the unit of measurement, so it works with both columns and pixels (v0.6.31) | ADR-0114 |
| evo-tui, evo-gui | Have the loop, collect input and pass it to `Host`, and draw the view model. They do not know evo-core or evo-app | ADR-0035 |
| evo-platform | Traits for OS-dependent processing and their implementations (06 §2). The traits for listening for external connections (named pipes, stdio) are here too | ADR-0009, ADR-0019, ADR-0045 |
| evo-api | The entry point that re-exports the public API that the paid version, evo-ai and evo-automation may use. These crates depend only on evo-api. It is split into `front` (the side that builds a screen) and `app` (assembly of the executable). The compatibility check targets the crates it re-exports (§5. Proposed) (v0.7.0) | ADR-0045, ADR-0040, ADR-0115, ADR-0116 |
| bins | Only assemble: connect the product information (name, version, where to check for updates, and so on. v0.6.27, ADR-0109), the platform implementation, the frontend's measurement and capabilities, evo-app and the registrations to extension points, and start the loop. The loop for `--headless` is in bins/evoeditor-pro (it does not use evo-tui) | ADR-0035, ADR-0045 |
| evo-testkit | Used only in tests. Headless frontend, fake evo-platform implementation, fixed-width measurement | 09 §2 |

### 1.2 Where things live before they are split out

Crates not yet split out start as modules in the following places (proposed). evo-app is a separate crate from M1, so it is not in this table (ADR-0045). The places are chosen so that the direction of dependencies (§4) is kept.

| Crate | Where it lives until split out | Reason |
|---|---|---|
| evo-layout | The `layout` module of evo-text | Used by both evo-core and evo-tui. evo-tui cannot depend on evo-core, so it is placed below both |
| evo-diff, evo-encoding | Modules of evo-core | They have no I/O, and in v0.1 they are used mainly by evo-core and evo-app |
| evo-i18n, evo-theme | Modules of evo-tui up to v0.6.26. Split out in v0.6.27 (ADR-0109) | Translation and coloring are done by the frontend (ADR-0012). The terminal and the GUI use the same ones |
| (Settings and argument parsing) | Types, defaults and parsing of key strings are in evo-core. Reading TOML, warnings and writing the template are in evo-app. The command line is in bins (lexopt). From v0.7.0 it is in `cli` of evo-app (ADR-0116) | No new crate is made (confirmed, ADR-0048) |
| (Where strings live) | `locales/ja/*.ftl` and `locales/en/*.ftl` in evo-i18n | Embedded in the executable. String IDs are `area-item-detail`. Falls back to English if not found. bins decides the language (the setting `ui.language`; if `auto`, the OS language from `Locale`) and passes it to evo-tui. `--help` is shown in the OS language. CI checks that the Japanese and English keys match (09 §4, ADR-0046) |
| evo-workspace, evo-syntax, evo-lsp, evo-vcs | Separate crates from the start. evo-syntax and evo-workspace in v0.3 (ADR-0054), evo-vcs in v0.4, evo-lsp in v0.5 (ADR-0056) | Outside the v0.1 scope (ADR-0020) |
| evo-api, evo-ai, evo-automation | Made before starting the paid version or AI integration. Separate crates from the start. evo-api was made in v0.7.0 (ADR-0116) | Outside the v0.1 scope (ADR-0043, ADR-0045) |

## 2. Design pillars

| # | Pillar | Status |
|---|---|---|
| 1 | The core is a `handle(event) -> Vec<Effect>` state machine. I/O and threads are outside the core | Confirmed |
| 2 | The boundary is a logical view model. The core does not output cell coordinates. The view model is passed on request, only for the visible range | Confirmed |
| 3 | Wrapping and display columns are computed by evo-layout using a measurement trait (cell width for the TUI, actual font measurements for the GUI). Tests use fixed-width measurement to be deterministic | Confirmed |
| 4 | IME uncommitted text is in the boundary types from the start | Confirmed |
| 5 | The shell (tree, tabs, splits, palette, status) is passed as a tree of "what to show", and the frontend decides how to draw it | Confirmed |
| 6 | Services (parsing, LSP, Git, watching) are placed behind traits defined by the core. C dependencies (tree-sitter) are kept inside their crate | Confirmed |
| 7 | Asynchronous work uses threads and channels, not tokio. Jobs run on evo-app's threads, and the frontend only provides a `Waker` (ADR-0035). The `Waker` signal is called `notify` (ADR-0045) | Confirmed |
| 8 | Boundary types can be serialized with serde (optional feature) and have a contract version number. `Env` and `LayoutQuery` are not serialized | Confirmed (ADR-0035) |
| 9 | Paid features register with the evo-app extension points (depending only on evo-api). No branches for the paid version go into the core | Confirmed |
| 10 | Frontends drive the core only through `Host` in evo-ui. Assembly is done in bins | Confirmed (ADR-0035) |
| 11 | Jobs and swap receive an immutable snapshot of the text (ropey's O(1) clone), and results are matched by the version number they were based on | Confirmed (ADR-0035) |
| 12 | Memory is kept as small as possible while meeting the speed targets, and every cache has a limit | Confirmed (ADR-0039) |

## 3. Data flow

**Confirmed** (ADR-0035). Details marked "proposed" are worked out before implementation.

### 3.1 Overall diagram

```
[Frontend (evo-tui / evo-gui)]  has the loop
   terminal/window ──input──▶ input queue
   (1) take out all queued input and call Host::handle(events) once
   (5) run the returned effects (Clipboard, Notice, Quit)
   (6) if there is a Redraw, get Host::view and Host::shell and draw (once per frame)
        │ Host::handle / view / shell         ▲ Vec<Effect> (frontend effects only)
        ▼                                     │ Waker::notify (a result arrived)
[evo-app (Host implementation)]  has no loop
   (2) feed the result queue into the Core first
   (3) feed input into Core::handle(event, &env) in order of arrival
   (4) sort effects: for services → start jobs / for the frontend → return them together
        │ Core::handle / view / shell        ▲ job results, shell notifications
        │ (Env passed every time)            │ (all with the version number they were based on)
        │                       result queue ◀── job threads (load, save, search …)
        │                                    ◀── swap thread
        │                                    ◀── sources of shell notifications (LSP, watching, Git, progress)
        ▼
[evo-core (Core)]  has no I/O and no threads
   Workspace: Document (text, undo, save state, version number) × n
              View (selection, scroll anchor, sticky column) × n
              focus, command registry, keymap, settings
```

### 3.2 One pass of the loop

| Step | Processing | Where | Grounds |
|---|---|---|---|
| 1 | Wait for input (key, paste, IME, mouse, resize) or `Waker::notify` from evo-app. When one comes, take out all the input queued at that moment | Frontend | ADR-0035 |
| 2 | Pass the taken input to `Host::handle` in one call. If woken with no input, pass an empty list | Frontend | ADR-0035 |
| 3 | Feed the result queue (job results, shell notifications) into the Core first, then the input in order of arrival. Build `Env` (measurement and current time) and pass it on every call | evo-app | ADR-0028, ADR-0035, ADR-0040 |
| 4 | Sort the effects the Core returned. Effects for services (jobs, cancellation, timers) are run by evo-app, and only frontend effects are returned. `Redraw` is merged into one | evo-app | ADR-0035 |
| 5 | Run clipboard, Notice (display to the user) and quit. The result of reading the clipboard comes back in the next pass as `Paste` input | Frontend | 05 §6 |
| 6 | If there is a `Redraw`, get the view model of the visible range with `Host::view` and the shell with `Host::shell`, and draw. Redraw at most once per frame. The TUI writes only the differences, in one synchronized output | Frontend | ADR-0035, ADR-0040 |

- The TUI runs its own loop in the order above. Terminal input enters the queue from the input thread of evo-platform's `Terminal`.
- The GUI does the same inside the framework's event loop. The `Waker` posts work to the loop through GPUI's mechanism.
- A rough breakdown of the 16 ms (proposal): core 4 ms, wrapping 3 ms, diff and output 5 ms (ADR-0040).

### 3.3 Jobs and version numbers

| Item | Content | Grounds |
|---|---|---|
| Version number | A document has a monotonically increasing version number. It increases with every edit, and with undo and redo too (it never goes back to an old number). The save state is held separately as a position in the undo history (04 §3) | ADR-0035 |
| Text snapshot | A job receives an immutable snapshot of the text at that moment (ropey's O(1) clone, which shares the tree) and the version number. No full copy of the text is made | ADR-0035, ADR-0039 |
| Result | A result carries the version number it was based on | ADR-0035 |
| Old results | If a result's version number is older than the current one, the Core maps positions through the change sets in between, or discards the result. Results that only hold positions (search matches, syntax ranges, diagnostics) are mapped. Results that change the text (change sets) are applied only when the version numbers match; otherwise they are discarded and made again (proposed) | ADR-0035 |
| Replace all | The change set is made by the search job. The Core only applies it as one transaction | ADR-0035, 04 §7 |
| Cancellation | Jobs are numbered, and the Core can cancel jobs that are no longer needed (05 §6) | 05 §6 |
| How results return | Results go through a channel into evo-app's result queue, and `Waker` wakes the frontend's loop. They enter the Core in the next `Host::handle` | ADR-0035 |

### 3.4 Swap

| Item | Content | Grounds |
|---|---|---|
| Timing | When a fixed time has passed since editing stopped, the Core issues a swap job. The passage of time is requested from evo-app as a timer effect, and judged by the time in `Env` when woken | ADR-0030, NFR-105 |
| Writing | evo-app has one swap thread and passes it the text snapshot to write. If the version number has not changed since the last write, nothing is written. Deleting the swap is also requested from the same thread, in order with the writes (never delete while writing, never write an old version after deleting). The swap is deleted only when the saved version is the same as or newer than the swap's version | ADR-0030, ADR-0044 |
| Names and multiple processes | The swap name includes a per-process identifier (process ID and creation time). Swap files of living processes are excluded from the recovery candidates at startup. If two processes open the same file, the one that opened it later becomes read-only (04 §6). Unnamed documents get a random name | ADR-0044 |
| Encryption and failure to write | If the original file is EFS-encrypted, the swap is also created as an EFS-encrypted file (not DPAPI). If it cannot be written, this is reported in the status bar | ADR-0044 |
| On failure | On panic or when the console is closed, only finish writing the snapshot already handed to the swap thread. Do not read the Core's possibly broken state | ADR-0030 |
| Large files | Beyond the NFR-205 limit, lengthen the write interval | ADR-0030, ADR-0033 |

### 3.5 Shell notifications (external changes nobody asked for)

LSP diagnostics, file watching, changes in Git status and job progress are not results the Core asked for; they are passed to the Core as events arriving from outside (ADR-0040). They arrive by the same route as job results (evo-app's result queue → `Waker::notify` → the next `Host::handle`). Display to the user (Notice), the signal that wakes the Core (`Waker`'s notify) and these shell notifications are kept distinct (ADR-0045). Notifications that contain document positions carry the version number they were based on, and are mapped or discarded by the same rules as §3.3. In v0.1, only job progress (loading, search) is used.

### 3.6 From input to display (example: typing one character)

1. A key arrives from the terminal. evo-tui turns it into `Event::Key` and puts it in the queue.
2. The loop empties the queue and calls `Host::handle(events)`.
3. evo-app builds `Env` and calls `Core::handle`. The Core applies the keymap to the focused view, edits the document and raises the version number. It returns effects for services (resetting the swap timer, updating search in the visible range, and so on) and `Redraw`.
4. evo-app sets the timer and returns `Redraw` to the frontend.
5. evo-tui gets the view model of the visible lines with `Host::view`, splits them into display lines with evo-layout, and writes only the differences from the previous frame to the terminal.

## 4. Dependency rules

**Confirmed** (ADR-0035). The allowed directions of dependencies between crates are checked in CI (09 §4; xtask reads `cargo metadata`). Dependencies on crates not yet split out are checked from the moment they are split out (until then, the same directions are kept between the modules in the places in §1.2).

### 4.1 Layers

Dependencies point only to lower layers. No dependencies are made between crates in the same layer (if one becomes needed, this table is changed).

| Layer | Crate | evo-* it may depend on | Main external crates | Must not depend on |
|---|---|---|---|---|
| 0 | evo-text | none | ropey, unicode-segmentation | any other evo-* |
| 0 | evo-ui | none | none (serde optional) | any other evo-*, screen and OS crates |
| 0 | evo-platform | none | windows-sys, crossterm, keyring-core (Linux), security-framework (macOS), notify, sys-locale, xxhash-rust | any other evo-* (especially evo-core) |
| 1 | evo-layout | evo-text | unicode-segmentation, unicode-width | evo-core, OS and screen crates |
| 1 | evo-diff | evo-text | imara-diff | evo-core, I/O |
| 1 | evo-encoding | evo-text | encoding_rs, chardetng | evo-core, I/O |
| 1 | evo-i18n | evo-ui | fluent-bundle, unic-langid | evo-core, OS crates (the default language is received from evo-platform's `Locale`) |
| 1 | evo-theme | evo-ui | none | evo-core, OS and screen crates |
| 2 | evo-front | evo-ui, evo-i18n | unicode-segmentation | evo-core, evo-platform, evo-app, screen crates |
| 2 | evo-core | evo-text, evo-ui, evo-layout, evo-diff, evo-encoding | regex, regex-cursor | evo-platform, layer 3 and above, OS and screen crates |
| 3 | evo-workspace, evo-syntax, evo-lsp, evo-vcs | layers 0–2 (evo-platform only through its traits) | tree-sitter, lsp-types, gix, ureq, rustls | evo-app, frontends |
| 4 | evo-app | all of layers 0–3 | serde, toml, toml_edit (reading and writing settings; toml_edit only when keeping comments during migration), lexopt (arguments. From v0.7.0), log | evo-tui, evo-gui, screen frameworks |
| 5 | evo-api | evo-app, and the re-exported evo-ui, evo-text, evo-diff, evo-vcs, evo-platform, evo-layout, evo-i18n, evo-theme, evo-front. Re-exports only; no implementation | — | internals of evo-core, evo-tui, evo-gui |
| 6 | evo-ai, evo-automation (candidates) | evo-api only | — | every evo-* other than evo-api, screen and OS crates |
| 7 | evo-tui | evo-ui, evo-layout, evo-platform, evo-i18n, evo-theme, evo-front | none (crossterm and windows-sys only through evo-platform) | evo-core, evo-app, layer 3 |
| 7 | evo-gui (paid version) | only the frontend crates re-exported by evo-api (evo-ui, evo-layout, evo-platform, evo-i18n, evo-theme, evo-front). Does not use the evo-app extension points | gpui | evo-core, evo-app, layer 3 |
| 7 | evo-pro-* (paid version) | evo-api only (§5) | — | evo-tui, evo-gui, internals of evo-core |
| 8 | bins/evoeditor | evo-app, evo-tui, evo-platform | log | evo-gui |
| 8 | bins/evoeditor-pro | evo-api (also its part for assembly. ADR-0115. Proposed), evo-gui, evo-pro-*, evo-ai, evo-automation | — | Public crates other than evo-api |
| Tests | evo-testkit | layers 0–4 | proptest, insta | evo-tui, evo-gui. Not used as a normal dependency (`[dependencies]`); only in `[dev-dependencies]` |

### 4.2 Key points

- evo-tui and evo-gui use only `Host` (evo-ui), evo-layout, evo-i18n, evo-theme, evo-front and evo-platform, and do not depend on evo-core or evo-app. evo-app does not depend on evo-tui. The two meet only in bins (ADR-0035).
- evo-platform does not depend on evo-core. evo-tui depends on evo-platform, so a dependency there would make evo-tui depend on evo-core indirectly.
- evo-core does not depend on evo-platform. It receives the time and measurement through `Env` (ADR-0028), and requests I/O from evo-app as service effects.
- evo-i18n is among the frontend's dependencies because translation is done by the frontend (ADR-0012, 05 §6). evo-i18n does not depend on evo-core, so ADR-0035's "does not depend on evo-core or evo-app" is kept.
- At first evo-testkit drives the Core directly and runs the service effects synchronously with a fake evo-platform implementation (so tests can decide the order in which job results arrive). evo-app is a separate crate from M1, so tests that go through `Host` can also be added early (ADR-0045).

### 4.3 Checking that there are no cycles

- Layer 0 crates depend on no evo-*, every other arrow points to a lower-numbered layer, and there are no arrows within a layer. So normal dependencies have no cycles.
- The only exception is tests: if evo-core's `tests/` use evo-testkit, you get `evo-core → (dev) evo-testkit → evo-core`. Cargo allows this form in `[dev-dependencies]`. However, unit tests inside the evo-core crate (`#[cfg(test)]`) do not use evo-testkit (because evo-core would appear as two different types). The xtask check covers only `[dependencies]`, and for `[dev-dependencies]` only checks that "no upper layer other than evo-testkit is used".

## 5. Boundary between the free and paid versions

| Item | Content | Status |
|---|---|---|
| Form of dependency | evoeditor-pro uses the public crates pinned by a git tag (`vX.Y.Z`). The versions of the public crates are kept in step (ADR-0002, ADR-0037) | Confirmed |
| Public API that may be used | Only what is re-exported from the entry-point crate evo-api (for what is in v0.7.0, see ADR-0116. The extension points and others are added later). Its content is the boundary types of evo-ui, the extension points of evo-app, the change sets of evo-text, evo-diff, evo-vcs, the traits of evo-platform, evo-layout, evo-i18n, evo-theme, evo-front and so on. The paid version, evo-ai and evo-automation depend only on evo-api. The paid GUI (evo-gui) uses only the frontend parts of these (evo-ui, evo-layout, evo-platform, evo-i18n, evo-theme, evo-front). No other public items are used (ADR-0040, ADR-0045) | Confirmed |
| Extension points | Paid features register with the evo-app extension points (traits for commands, views, jobs, shell regions, external input sources and decoration providers) in bins/evoeditor-pro. An external input source passes input (commands) to the Core, receives results (command results, query results), and wakes the Core with `Waker`'s notify. A decoration provider passes named decorations, virtual text and blocks between lines. Extensions can call semantic queries (05 §3.2.1) (ADR-0040, ADR-0045) | Confirmed |
| Command registry | There is only one registry, in the Core. Extensions only register names and argument schemas in it, and running the IDs registered by extensions is left to evo-app. A command has an origin and a caller (key, palette, external, extension). The ID and type of `edit.apply`, which applies a change set from outside, are reserved in v0.1 (ADR-0045, 05 §3.1) | Confirmed |
| How screens are expressed | The paid version's screens are expressed only with the public side's generic elements (named decorations, panels, floating elements, blocks between lines). Paid-version concepts (merge, PRs, and so on) are not put into the public types (ADR-0040, 05 §5, §7) | Confirmed |
| Namespace | The paid version's command IDs and settings keys are `pro.*`. The free version does not warn about `pro.*` settings keys (ADR-0040) | Confirmed |
| Values of `pro.*` settings | evo-app does not interpret them; it passes only the values in the user settings to the caller. The free version does not use them. Values in a folder's settings are not passed (v0.6.27. ADR-0109, 06 §6.4) | Proposed |
| Product information | The executable passes evo-app the name, the version, where to check for updates and the public key, and the names used for the GitHub sign-in. They are not written in the public crates (v0.6.27. ADR-0109) | Confirmed |
| Boundary compatibility | The contract version number `CONTRACT_VERSION` is split into major and minor; major is raised for changes that break compatibility, minor for additions (ADR-0037). Only the boundary types for frontends are covered (ADR-0035) | Confirmed |
| Compatibility checks | Boundary enums carry `#[non_exhaustive]`. The public CI (09 §4) runs cargo-semver-checks, and the paid version's nightly build detects breakage (ADR-0040). It targets the crates that evo-api re-exports (evo-ui, evo-front, evo-theme, evo-i18n), not evo-api itself, and compares them with the newest release tag. Breaking changes go only into a version that raises the minor number of the product (v0.7.0. ADR-0115, ADR-0116. Proposed) | Confirmed |
| AI and external control | The features are separate crates (candidates: evo-ai, evo-automation) built in through the evo-app extension points. They depend only on evo-api (like the paid version). The loop for `--headless` is in bins/evoeditor-pro, the listening traits in evo-platform, and the value type for command arguments in evo-ui (ADR-0045). All of them go only into the paid version and are not built into the free executable (ADR-0102). The crates are placed only in the evoeditor-pro repository | Confirmed |
| Settings location | The paid version uses `evoeditor-pro-config\` next to the executable. The form of the installed version is decided when the paid version is released, based on that of the free version (ADR-0110) (ADR-0038) | Confirmed |
| License key | Checked only in the paid executable. In a form that can be verified offline | Proposed |

## 6. Main dependency crates

All licenses were checked against the crates.io registry (2026-12-13 to 15. The versions of the v0.1 dependencies were checked on 2026-12-15 and are in 07 §3.4). The policy is ADR-0007.

| Area | Crate | License | Where |
|---|---|---|---|
| Rope | ropey 1.6 | MIT | evo-text |
| Encodings | encoding_rs, chardetng | MIT/Apache family | evo-encoding |
| Regular expressions | regex, regex-cursor | MIT OR Apache-2.0 | evo-core |
| diff | imara-diff 0.2 | Apache-2.0 | evo-diff |
| Parsing | tree-sitter 0.27 and the grammars for each language (04 §9.1) | MIT | evo-syntax |
| LSP | lsp-types and our own JSON-RPC | MIT | evo-lsp |
| Git | gix (up to v0.4). From v0.5, the PC's git is called as a child process (ADR-0069) | MIT OR Apache-2.0 | evo-vcs |
| HTTP and TLS | ureq, rustls (ring), rustls-platform-verifier (v0.5. ADR-0071) | MIT/Apache family (ring is Apache-2.0 AND ISC). webpki-roots is not included | evo-platform |
| Win32 API | windows-sys | MIT OR Apache-2.0 | evo-platform |
| Credentials | keyring-core, zbus-secret-service-keyring-store (Linux. windows-sys on Windows), security-framework (macOS) | MIT OR Apache-2.0 | evo-platform |
| File watching | notify | CC0-1.0 | evo-platform |
| Clipboard (Linux, macOS) | arboard | MIT OR Apache-2.0 | evo-platform |
| Localization | fluent-bundle, unic-langid (evo-i18n), sys-locale (evo-platform's Locale) | Apache-2.0 OR MIT | evo-i18n, evo-platform |
| Command-line arguments | lexopt | MIT | evo-app (bins up to v0.6.31) |
| Logging | log (output is our own file output; only with `--log`) | MIT OR Apache-2.0 | evo-app, bins |
| Settings | toml, toml_edit (only when keeping comments during migration), serde | MIT OR Apache-2.0 | evo-app |
| Character boundaries and width | unicode-segmentation, unicode-width | MIT OR Apache-2.0 | evo-text, evo-layout |
| Terminal | crossterm | MIT | evo-platform (implementation of the Terminal trait) |
| GUI (paid version) | gpui 0.3 (crates.io version) | Apache-2.0 | evo-gui |
| Hashing | xxhash-rust (xxh3) | BSL-1.0 | evo-platform |
| Memory allocator | The standard one (`System`). mimalloc or similar only if measurement shows it is needed (ADR-0039) | — | bins |
| Benchmarks | divan | MIT OR Apache-2.0 | development |
| Tests | proptest, insta, cargo-fuzz | MIT OR Apache-2.0 (insta is Apache-2.0) | development (09 §7) |
| API compatibility checks | cargo-semver-checks | Apache-2.0 OR MIT | development (public CI. ADR-0040) |

## 7. What to check with prototypes

1. Build minimal versions of evo-text, evo-ui and evo-core, and a headless frontend.
2. Build TUI and GUI prototypes at the same time, and draw the same view model in both through `Host` (the GUI may be thrown away. It is kept outside the public workspace. ADR-0045).
3. Fix what was missing at the boundary, then stabilize the boundary types.
4. Check GPUI's stability, Windows IME and accessibility (OQ-05). The GUI in step 2 and step 4 are done after v0.1, before starting the paid version (ADR-0048). Finished on 2026-12-31, and GPUI was chosen (ADR-0115).
5. Measure whether processing queued input together in the loop of §3 stays within NFR-202 (16 ms) (ADR-0026, ADR-0040).

## 8. Open questions

| Number | Subject |
|---|---|
| ~~OQ-05~~ | Check GPUI's stability, Windows IME and accessibility with prototypes (§7) → GPUI chosen in ADR-0115 |
| ~~OQ-21~~ | How to split AI integration and external control → confirmed in ADR-0102 (all in the paid version only. §5) |
| ~~OQ-18~~ | Root certificates for rustls → decided in ADR-0071: the OS certificate store (rustls-platform-verifier) |
