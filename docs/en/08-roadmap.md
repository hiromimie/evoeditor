# 08. Roadmap

[English](08-roadmap.md) | [日本語](../08-roadmap.md)

> This is an English translation of the Japanese document [../08-roadmap.md](../08-roadmap.md). If the two differ, the Japanese version is correct (ADR-0073).

This document summarizes what each version reaches and the open questions to decide before it. Development is done by one person, so there are no dates; progress is judged by the "exit criteria" of each stage.

The scope of v0.1 is confirmed (ADR-0020). The scope of v0.2 is confirmed too (ADR-0052). The scope of v0.3 was confirmed in ADR-0054. The split between v0.4 and v0.5 was confirmed in ADR-0056. The split of v0.6 was confirmed in ADR-0074. The split and order of the other stages are **Proposed**.

## 1. Overall flow

| Stage | Content | Exit criteria | Status |
|---|---|---|---|
| M0 Preparation | First drafts of the specifications, the base of the repository and CI | §2 | Proposed |
| M1 Prototype | Build a minimal core and boundary, and draw the same view model in the TUI and a throwaway GUI | §3 | Proposed |
| M2 v0.1 features | Implement the requirements of ADR-0020 | §4 | Proposed |
| M3 v0.1 finishing | Safety and speed checks, pre-publication checks, the first release | §5 | Proposed |
| v0.2 | Layout of the editing screen (ADR-0052) | §6 | Confirmed |
| v0.3 | Syntax highlighting, file tree, Linux (ADR-0054) | §6 | Confirmed |
| v0.4 | Workspace settings and trust, delete and move in the tree, project-wide search, editing in the diff view, local Git operations (ADR-0056) | §6 | Confirmed |
| v0.4.1 | Internal rework as the base for v0.5. No change in behavior (ADR-0057) | §6.6.1 | Confirmed |
| v0.5 | LSP, sign-in to GitHub, push and fetch, multiple cursors (ADR-0056) | §6 | Confirmed |
| v0.6 | The rest of the Git features (branches and integration, history, managing repositories, rewriting history. ADR-0074) | §6.10 | Confirmed |
| v0.6.5 | The tree as a file manager (ADR-0084) | §6.10.1 | Confirmed |
| v0.6.6 | Version information in the Help menu (ADR-0085) | 05 §2.11 | Confirmed |
| v0.6.7 | The remaining Git features (ADR-0086) | §6.10.2 | Confirmed |
| v0.6.8 | Fixing defects and small editing improvements (ADR-0087) | §6.10.3 | Confirmed |
| v0.6.9 | The remaining small improvements to editing and the screen (ADR-0088) | §6.10.4 | Confirmed |
| v0.6.10 | Unifying operations, reviewing focus and colors, switching themes (ADR-0089) | §6.10.5 | Confirmed |
| v0.6.11 | Rework of background work and file operations, and renaming together (ADR-0090) | §6.10.6 | Confirmed |
| v0.6.12 | Distributing deb and rpm packages for Linux (ADR-0091) | §6.10.7 | Confirmed |
| v0.6.12 | Fixing defects, slow places, and duplication found in a full review (ADR-0092) | §6.10.8 | Confirmed |
| v0.6.13 | Go, Java and PHP, and faster completion (ADR-0093) | §6.10.9 | Confirmed |
| v0.6.14 | Seven basic features for writing code (ADR-0094) | §6.10.10 | Confirmed |
| v0.6.15 | Strengths in Japanese and encodings: character check, table view of CSV and TSV, removing duplicate lines and extracting lines (ADR-0095) | §6.10.11 | Confirmed |
| v0.6.16 | Strengths in the terminal: running tasks and going from the results, passing through an external command, opening from standard input, following the end of a log (ADR-0096) | §6.10.12 | Confirmed |
| v0.6.17 | Word completion without a language server, snippets, a list of the diagnostics of the whole project, highlighting for SQL and others, and keeping the order in Ctrl+P across runs (ADR-0097) | §6.10.13 | Confirmed |
| v0.6.18 | Fixes that put weight on efficient memory use, a lighter program, speed and safety (ADR-0098) | §6.10.14 | Confirmed |
| v0.6.19 | Fixes that remove garbled text in files that contain Japanese. The line break kind applies to the whole file (ADR-0099, ADR-0100) | §6.10.15 | Confirmed |
| v0.6.20 | Trial version for Mac (ADR-0101) | §6.10.16 | Confirmed |
| v0.6.21 | Editing Shift_JIS with vendor-specific characters, CSV columns, recording and playing key operations, marking the same name, going to implementations and type definitions (ADR-0103) | §6.10.17 | Confirmed |
| v0.6.22 | The cursor after formatting, faster project search, in-line diff, going by name, indent of wrapped lines, converting `\uXXXX` (ADR-0104) | §6.10.18 | Confirmed |
| v0.6.23 | Fixes for the problems found in the full review (ADR-0105) | §6.10.19 | Confirmed |
| v0.6.24 | Fix for the crash when opening a conflicted file with Japanese text (ADR-0106) | §6.10.20 | Confirmed |
| v0.6.25 | An icon for the Windows executable (ADR-0107) | §6.10.21 | Confirmed |
| v0.6.26 | Fixes for vulnerabilities in zbus and zvariant in the Linux version (addendum to ADR-0105) | §6.10.22 | Confirmed |
| v0.6.27 | Restructuring so that the paid version can use the same parts. Appearance and behavior do not change (ADR-0109) | §6.10.23 | Confirmed |
| v0.6.28 | Installed version for Windows (ADR-0110) | §6.10.24 | Confirmed |
| v0.6.29 | Raise the Rust used for building to 1.101. Appearance and behavior do not change (ADR-0112) | §6.10.25 | Confirmed |
| v0.6.30 | Update dependencies and use new features of Rust 1.101. Leave no build paths in the executable. Prevent leftover child processes on Windows (ADR-0113) | §6.10.26 | Confirmed |
| v0.6.31 | Fixes with the paid version in view. Speed of drawing, wrapping, menus, and many lines and cursors. Memory of large paste and copy. The boundary the GUI lacks, and a shared crate for screen rules (ADR-0114) | §6.10.27 | Confirmed |
| v0.7.0 | The six fixes left before the paid version. The entry-point crate evo-api, news of reloaded settings, right click in the text, shared startup arguments, the product name in messages, and the compatibility check (ADR-0116) | §6.10.28 | Confirmed (how to fix is proposed) |
| v0.7.1 | Group the menus and the list of operations into submenus. What the boundary lacks for window frontends (ADR-0117) | §6.10.29 | Confirmed (details are proposed) |
| v0.7.2 | A way to change settings one at a time. The screen of the free version does not change (ADR-0118) | §6.10.30 | Confirmed (details are proposed) |
| First paid version | The GUI, with the same editing features as the free version | §7 | Confirmed |

## 2. M0 Preparation

- Complete the first drafts of specifications 01 to 09 (ADR-0017).
- OQ-01, 03, 09 and 12, the open questions to decide before implementing v0.1, have been decided (ADR-0019, 0026 to 0028). For OQ-11 (whether to allow editing while a large file is loading), after measurement we decided that v0.1 stays read-only (ADR-0046, ADR-0051).
- Create the Cargo workspace and place empty skeletons of the first seven crates (evo-text, evo-ui, evo-core, evo-app, evo-tui, evo-platform, evo-testkit) and bins/evoeditor (02 §1, ADR-0035). Keep the rule of confining crossterm and windows-sys to evo-platform from day one. evo-app is a separate crate from M1 (ADR-0045).
- Version numbers are kept in step across the workspace crates (ADR-0037). Until v0.1 is published, commit directly to main, and at milestone boundaries add unpublished marker tags `v0.1.0-alpha.N` (ADR-0047).
- Pin the Rust toolchain to 1.97 with `rust-toolchain.toml` (1.101 from v0.6.29. ADR-0112). The MSRV is 1.88 or later (required by encoding_rs and proptest. ADR-0046). From v0.3, 1.91 or later (ADR-0054). From v0.4, 1.95 or later (ADR-0056). From v0.6.30, 1.101 or later (ADR-0113).
- Set up the local working environment: create `tmp\` at the same level as the project, and point the build output and working data there with `.cargo\config.toml` outside the repository. Keep only the minimum files and a minimal `.gitignore` in the repository (ADR-0042).
- Build the base of CI. The items follow 09 §4 (ADR-0046). Add BSL-1.0 (xxhash-rust) to the allow list in deny.toml (07 §3).

**Exit criteria**: The open questions above are decided, and the empty workspace passes CI.

## 3. M1 Prototype

Check whether the boundary is sufficient, following the steps in 02 §7.

0. First, check on a real machine whether crossterm can receive bracketed paste in Windows Terminal. If it cannot, evo-platform gets its own implementation that interprets VT input with `ENABLE_VIRTUAL_TERMINAL_INPUT` (06 §4.2, ADR-0034).
1. Build minimal versions of evo-text, evo-ui and evo-core, and a headless frontend (evo-testkit).
2. Draw the view model with evo-tui.
3. Place a throwaway GUI prototype (GPUI) outside the public workspace, and draw the same view model (ADR-0045). Check Windows IME, accessibility and stability (OQ-05). Depending on the result, switch to iced (ADR-0010). **This step is done after v0.1, before starting the paid version (§7)** (ADR-0048).
4. Fix what was missing at the boundary, and decide the first version of the boundary types (split into major and minor. ADR-0037). Keep it at 0.x until the GUI prototype; make it 1.0 after the GUI prototype (ADR-0048).
5. Measure speed and memory, and review the provisional targets. The targets are NFR-201 to 205 (ADR-0026), the NFR-205 limits (10 MB per file, 100,000 bytes per line. ADR-0033), and the NFR-204 memory (20 MB with an empty document; right after opening, about 1.5 times the UTF-8 size plus 20 MB. The estimate while editing is text × 1.5 + 20 MB + undo limit + cache limits. Review the limits with each version. ADR-0039, ADR-0044). Also measure "a 100 MB file on one line" (09 §5). The reviewed values are added to ADR-0026 and others before M2.
6. Measure editing while a large file is loading and decide OQ-11 (v0.1 is read-only. ADR-0046). Check on a real machine whether the menu can be opened with the Alt key alone (05 §3.3).

**Exit criteria**: The TUI handles Japanese input and display through the view model (the GUI prototype and OQ-05 come after v0.1. ADR-0048). Editing while a large file is loading (OQ-11) has been measured and decided. Whether the menu can be opened with the Alt key alone has been checked on a real machine (05 §3.3). The paste input method (ADR-0034) and the review of the speed and memory targets are done. The GUI prototype code is not brought into evoeditor-pro.

## 4. M2 v0.1 features

Implement the requirements of ADR-0020 in the order below. Each item is the base for the later ones.

| Order | Content | Requirement |
|---|---|---|
| 1 | Holding text, editing, selection. The types for change-set origins and semantic queries (ADR-0043) | The editing part of FR-101 (04 §1 to §3) |
| 2 | Undo / redo (linear history, count and byte limits. Even beyond the limits, the last one is kept. ADR-0044) | FR-102, NFR-206, ADR-0023 |
| 3 | Character width and display (graphemes, ambiguous width) | FR-303 |
| 4 | Locations (the settings location next to the executable and the per-PC location), creating folders when missing, behavior in places that cannot be written to. The base for where save-in-progress markers and swap files go | NFR-503, 504, 06 §6.1, ADR-0038, ADR-0041 |
| 5 | Loading and encodings (loading in chunks, detection, round-trip check) | FR-301, 302, NFR-107, 04 §4, ADR-0032 |
| 6 | Saving (atomic save, the direct-write procedure and the "saving" marker, refusing characters that cannot be represented in the encoding, one save job per document, writing the version without asking) | The saving part of FR-101, NFR-101 to 104, 04 §5, 06 §3.3, ADR-0029 |
| 7 | Detecting external changes (comparison values including the file ID, checking just before replacing, taking values again after saving) | NFR-106, ADR-0029 |
| 8 | Swap and recovery (writing from a handed-over clone, confidentiality, conditions and order of deletion, per-process names and double starts, recovery of leftover `.tmp` and `.bak`) | NFR-105, 108, 04 §5.5, §6, ADR-0030, ADR-0044 |
| 9 | diff (show two files, or a buffer and its saved content, line by line in a read-only temporary view. imara-diff, `DiffLine`. Built before search and replace. ADR-0046) | The line-level part of FR-502, 04 §7.1, 05 §5.2 |
| 10 | Search and replace, regular expressions (line-ending rules, multiple lines, converting line endings in replacements, replace all as one undo. ADR-0046) | FR-201, 202, NFR-303, 04 §7 |
| 11 | IME (met by the terminal's display) | FR-304, 06 §4.2 |
| 12 | Output to the terminal (once per frame, minimal SGR, synchronized output) and checking control characters before output | NFR-306, 06 §4.4, ADR-0031, ADR-0040 |
| 13 | Settings file (TOML, version number, warnings for unknown keys, atomic writes. Keys and defaults are in 06 §6.4) | NFR-501, 502, ADR-0036, ADR-0046 |
| 14 | Key bindings (default bindings and changes in `keymap.toml`), menus, F1 help | 05 §3, §7.1.1, ADR-0036, ADR-0046 |
| 15 | Startup and opening (startup order, command line, paths that do not exist, folders and missing permissions) | 04 §8, ADR-0036, ADR-0046 |
| 16 | Exit confirmation (save / don't save / cancel. If saving fails, do not exit) | ADR-0036 |
| 17 | UI language (Japanese and English. Chosen from the OS language and changeable in the settings. Strings are in `locales\*.ftl`, and CI checks that the keys match) | ADR-0012, ADR-0036, ADR-0046 |
| 18 | Logging (only with `--log`, written to the per-PC location. Text and tokens are not written) | ADR-0036 |

**Exit criteria**: All the requirements above are implemented and confirmed by evo-testkit tests.

## 5. M3 v0.1 finishing

- Safety tests: behavior when the editor crashes in the middle of saving, when the disk is full, when the file is read-only, and on network drives (defined in 09).
- Run fuzzing of encoding round trips and editing operations (defined in 09).
- Check the speed targets (ADR-0026, the values reviewed after M1) with benchmarks.
- Distribution: a `+crt-static` build, SHA256SUMS and a signature (06 §7). v0.1 is not code-signed (ADR-0051).
- Make the portable version (a zip containing an empty `evoeditor-config\`), and check by hand that settings are written next to the executable. The installed version is on hold (ADR-0041).
- Write the SmartScreen warning and how to get past it in the README and on the download page (ADR-0051).
- Set the version number to 0.1.0 and add the tag `v0.1.0`. CI creates a draft on GitHub Releases, and it is published after checking the zip locally (ADR-0037, ADR-0047). After that, bug fixes raise the patch number by one (v0.1.1, …).
- The reporting channel in SECURITY.md is GitHub's private vulnerability reporting (ADR-0051). Enable it when the repository is made public.
- Pass the pre-publication checks (07 §7), make the repository public and release v0.1 (ADR-0017). After making it public, protect main and go through PRs from `feat/…` and `fix/…` branches (ADR-0037, ADR-0047).

**Exit criteria**: v0.1 is published.

## 6. v0.2 and later

This section is authoritative for which version each requirement from v0.2 on goes into (features not in 01, such as soft wrap, visible whitespace and multiple cursors, are also assigned here). The scope of v0.2 is confirmed (ADR-0052). The scope of v0.3 was confirmed in ADR-0054. v0.4 and v0.5 were confirmed in ADR-0056. v0.6 and later are proposals, and the order of their contents may be changed based on feedback from v0.1 users.

### 6.1 Specifications to decide before v0.2

Of the ADR-0040 policies, the following three needed within the v0.2 scope are written into 04 and 05 before implementation, and confirmed by the user (ADR-0052). Where they were written: views of multiple documents in 05 §2.5 and §2.6, the command registry in 05 §3.2.2, §3.3 and §3.5, file watching in 04 §5.6, 05 §3.2 and 06 §2. The user confirmed them on 2026-12-17 (ADR-0053).

| Item | Content |
|---|---|
| Views of multiple documents | How the Workspace is held (a table of documents, a table of views, the split tree, the tab order). Move state that was single in the Core in v0.1, such as screen size, search state and pending saves, to each view or document. A type that represents a side-by-side diff (and a future three-way merge) as a composite view with several source documents. Scrolling by aligned lines |
| Command registry | Namespaced IDs (`edit.undo`; `pro.*` for the paid version), the name shown in the palette (a string ID), category, enabling conditions, argument schema. The TOML for key bindings and context conditions. One registry in the Core, with a mechanism that leaves running extension-registered IDs to evo-app. Reserving `edit.apply` (ADR-0045) |
| Shell notifications (for file watching) | The event type that passes watch results to the Core (in the terms of ADR-0045). Only open documents are watched. In places that cannot be watched (network drives and the like), check on focus and before saving, as in v0.1 |

Deferred (ADR-0052):

| Item | Content | When to decide |
|---|---|---|
| Layering of settings | Layer in the order default, user, workspace, per language. Separate the workspace settings keys that need trust (NFR-302) | Before v0.3 (together with the file tree). Confirmed in ADR-0054 (06 §6.5) |
| Extension points | The list of evo-app extension-point traits (commands, views, jobs, shell regions, external input sources, decoration providers). The generic public elements for expressing paid screens (named decorations, panels, floating elements, blocks between lines) | Before starting the paid version (§7) |
| Public API | What the paid version may use. Re-exported from the entry-point crate evo-api, with compatibility checked by cargo-semver-checks (ADR-0045. Made in v0.7.0. ADR-0116). `#[non_exhaustive]` and CI | Before starting the paid version (§7) |
| Remaining shell notifications | LSP diagnostics, changes in Git status, job progress | Changes in Git status and job progress before v0.4 (04 §10), LSP diagnostics before v0.5 (ADR-0056) |

### 6.2 Content and order of v0.2

Confirmed (ADR-0052). Each item is the base for the later ones.

| Order | Content | Requirement |
|---|---|---|
| 0 | Reworking the base: drop the Core's "one document" assumption. Make command execution a pair of registry entry and function. Align the scroll anchor with 05 §4.3 (together with soft wrap) | ADR-0035, ADR-0040, ADR-0045, 05 §4.3 |
| 1 | Multiple documents and tabs. Return the memory of closed documents at once | FR-104, NFR-206 |
| 2 | Splitting the screen (the same document with different cursors) | FR-105, 05 §2.3 |
| 3 | Soft wrap and line-breaking rules (no wrap by default; push-out only). Use wrap markers so the first movement in a very long line is within 16 ms | FR-106, ADR-0026, ADR-0033, ADR-0052 |
| 4 | Visible spaces, full-width spaces and line endings | FR-107 |
| 5 | Command palette | FR-404 |
| 6 | The rest of diff (side-by-side display, in-line diff, taking in and reverting hunks) | FR-502, 503 |
| 7 | Search ignoring full-width/half-width and hiragana/katakana differences | FR-203 |
| 8 | Watching the files of open documents (notify) | NFR-106, 06 §2 |

**Exit criteria**: All the requirements above are implemented and confirmed by evo-testkit and pseudo-console tests (ADR-0050). The speed and memory targets (NFR-2xx) are met with several documents open.

### 6.3 Specifications to decide before v0.3

**Confirmed** (ADR-0054). The following four needed within the v0.3 scope were written into 04, 05 and 06 before implementation. The user confirmed them on 2026-12-18.

| Item | Where written |
|---|---|
| Syntax highlighting and themes (OQ-13) | 04 §9, 05 §5.3 |
| File tree | 05 §2.7, §3.3, §7.1, 04 §8.3 |
| Layering of settings | 06 §6.5 |
| Linux support (OQ-20) | 06 §1, §6.1, §9 |

### 6.4 Content and order of v0.3

**Confirmed** (ADR-0054). Each item is the base for the later ones.

| Order | Content | Requirement |
|---|---|---|
| 0 | Base: raise the MSRV to 1.91. Fix tests that fail on Linux (ones that assume Windows), and run the Linux tests in CI (09 §4). Re-measure movement in very long lines on a real machine, and close the gap to 16 ms | ADR-0033, ADR-0046 |
| 1 | Layering of settings (default, user, per language). A command to open the settings file | 06 §6.5, ADR-0040 |
| 2 | Themes (TOML files and `display.theme`) | 05 §5.3, OQ-13 |
| 3 | Syntax highlighting (evo-syntax. 16 languages) | FR-401, 04 §9, ADR-0018 |
| 4 | File tree (evo-workspace. View, open, new, rename) | FR-403, 05 §2.7 |
| 5 | Linux support (locations, saving, clipboard, signals, reading keys, tar.gz distribution) | 06 §9, OQ-20 |

**Exit criteria**: All the requirements above are implemented and confirmed by evo-testkit and pseudo-console tests (ADR-0050). All tests pass in CI on Linux too. The speed and memory targets (NFR-2xx) are met with syntax highlighting enabled.

### 6.5 Specifications to decide before v0.4

**Confirmed** (ADR-0056). The following specifications needed within the v0.4 scope were written into 04, 05 and 06 before implementation.

| Item | Where written |
|---|---|
| Workspace settings and trust (NFR-302) | 06 §6.5, §6.6 |
| .gitignore, delete and move, drive list | 05 §2.7 |
| Project-wide search (FR-204) | 04 §7.2 |
| Direct editing in the diff view and automatic re-comparison | 05 §2.6 |
| Git changed lines, status, stage, commit (FR-501, FR-601) | 04 §10, 05 §2.8 |
| Remaining shell notifications (changes in Git status, job progress. §6.1) | 04 §10 |

### 6.6 Content and order of v0.4

**Confirmed** (ADR-0056). Each item is the base for the later ones.

| Order | Content | Requirement |
|---|---|---|
| 0 | Base: raise the MSRV to 1.95 (required by gix 0.91). Add changes in Git status and job progress to the shell notifications | ADR-0056 |
| 1 | Workspace settings and trust | NFR-302, 06 §6.5, §6.6 |
| 2 | .gitignore (shared matching for the tree and search) | FR-204, 05 §2.7 |
| 3 | Delete and move in the tree, drive list | FR-403, 05 §2.7 |
| 4 | Project-wide search | FR-204, 04 §7.2 |
| 5 | Direct editing in the diff view and automatic re-comparison | FR-502, 05 §2.6 |
| 6 | Git changed lines | FR-501, 04 §10 |
| 7 | Git status, diff, stage, commit (excluding push) | FR-601, 04 §10, 05 §2.8 |

**Exit criteria**: All the requirements above are implemented and confirmed by evo-testkit and pseudo-console tests (ADR-0050). All Windows and Linux tests pass in CI. v0.4 does no networking and runs no external processes. The speed and memory targets (NFR-2xx) are met with a Git repository open.

### 6.6.1 Content of v0.4.1

**Confirmed** (ADR-0057). After v0.4.0 and before v0.5, rework that does not change user-visible behavior is released as a patch (addendum to ADR-0047).

| Order | Content | Where written |
|---|---|---|
| 1 | Combine the special tabs into a single type for the document's role | 04 §1.4 |
| 2 | Put the way paths are compared in one place | 04 §1.5 |
| 3 | An entry point for starting child processes (`ProcessSpawner`) and its fake | 06 §6.3 |
| 4 | Combine the joints for document loaded, changed, saved and closed into four functions | 04 §1.4 |
| 5 | Add folder and Git, highlighting and project-wide search scenarios to the measurements | 09 §5 |

**Exit criteria**: All existing tests pass as they are (tests are not changed). Windows and Linux CI pass. Settings, keys, screens, file formats and boundary types (`CONTRACT_VERSION`) are unchanged. The editor runs no external processes.

### 6.6.2 Content of v0.4.2

**Confirmed** (ADR-0058). Add simple highlighting (04 §9.5) for documents over 2 MB up to 10 MB, released as a patch (addendum to ADR-0047). Built in the following order, by groups that can reuse the same structure.

| Order | Content | Where written |
|---|---|---|
| 1 | Base (markers, jobs, switching at 2 MB and 10 MB, "(simple)" in the status bar, measurement) and JSON | 04 §9.5, 05 §7.3, 09 §5 |
| 2 | The C family: C, C++, C#, JavaScript, TypeScript, TSX, Rust, CSS | 04 §9.5 |
| 3 | The `#`-comment family: Python, YAML, TOML, Bash, PowerShell | 04 §9.5 |
| 4 | Markup: XML, HTML, Markdown | 04 §9.5 |

**Exit criteria**: Documents over 2 MB in the 16 languages are colored, and the tests in 04 §9.5 pass. Highlighting up to 2 MB is unchanged (existing tests are not changed). For a 10 MB file, the first colors within 100 ms, each input within 1 ms, and memory growth within 1 MB (proposal. 09 §5). Boundary types (`CONTRACT_VERSION`), the settings format and keys are unchanged. Windows and Linux CI pass.

### 6.6.3 Content of v0.4.3

**Confirmed** (ADR-0059, ADR-0060. On 2026-12-19 the user decided to release it as v0.4.3). Released as a patch (addendum to ADR-0047).

| Order | Content | Where written |
|---|---|---|
| 1 | Make the default color scheme a calm, purple-leaning dark scheme, and keep the previous look as `terminal` | 05 §5.1, §5.3, §5.4 |
| 2 | Show a vertical scroll bar at the right edge of the editing pane (display only) | 05 §4.7 |

**Exit criteria**: The contrast test for the `default` colors (NFR-403) passes. Boundary types (`CONTRACT_VERSION`), settings keys and the theme file format are unchanged. Windows and Linux CI pass. The user checked the look on a real machine.

### 6.6.4 Content of v0.4.4 to v0.4.6

**Confirmed** (ADR-0061, ADR-0062, ADR-0063. Decided by the user on 2026-12-19). Of the features missing compared with other editors, those with small effort and large effect are released split into patches (addendum to ADR-0047).

| Version | Content | Requirement | Where written |
|---|---|---|---|
| v0.4.4 | Open by file name (Ctrl+P) | FR-405 | 05 §3.2.3 |
| v0.4.5 | Go to line (Ctrl+G), toggle comment (Ctrl+/), duplicate and move lines (Alt+Shift+↑↓, Alt+↑↓) | FR-108 | 04 §2.1, 05 §3.3 |
| v0.4.6 | Session restore | FR-109 | 04 §8.7, 06 §6.4 |

**Exit criteria** (for each version): Tests for the added features (evo-testkit) pass, and existing tests pass as they are. Windows and Linux CI pass. Boundary types (`CONTRACT_VERSION`) are unchanged. It has been checked on a real machine that the keys reach the editor in Windows Terminal. For v0.4.6, the startup time (NFR-201) and memory (NFR-204) targets are met even when many tabs are restored.

### 6.6.5 Content of v0.4.7 and v0.4.8

**Confirmed** (ADR-0064, ADR-0065. Decided by the user on 2026-12-19). Features that build on evoeditor's strengths (Japanese encodings, safe saving, the diff view) are released split into patches (addendum to ADR-0047).

| Version | Content | Where to write |
|---|---|---|
| v0.4.7 | Information about the character at the cursor, conversion between full-width and half-width and between hiragana and katakana, marking characters that cannot be saved, comparison with the clipboard | 04 §2.1, §4.5, 05 §2.6, §3.3 |
| v0.4.8 | Local history, project-wide replace | 04 §5, §7.2, 06 §6.1, §6.4 |

**Exit criteria** (for each version): Tests for the added features (evo-testkit) pass, and existing tests pass as they are. Windows and Linux CI pass. Boundary types (`CONTRACT_VERSION`) are unchanged. For v0.4.7, the drawing time target (NFR-202) is met even with marks for unsavable characters. For v0.4.8, copying to the history does not noticeably lengthen saving, and the test that skips files with unrepresentable characters or external changes in 1,000 replacements passes.

Batch conversion of encoding and line endings per folder is deferred until after v0.4.8 (ADR-0064).

### 6.7 Specifications to decide before v0.5

**Confirmed** (ADR-0068 to ADR-0071). The following specifications needed within the v0.5 scope were written before implementation.

| Item | Where written |
|---|---|
| Trust prompt (NFR-302) | 06 §6.6 |
| Replace Git with the PC's git, push and fetch (FR-601) | 04 §10.6, 05 §2.8 |
| HTTP entry point and root certificates (OQ-18) | 06 §6.8 |
| Checking for and installing updates (NFR-305) | 06 §6.9 |
| Sign-in to GitHub and where the token is kept (FR-602) | 06 §6.10 |
| Multiple cursors and multiple selections (FR-103) | 04 §2.2 |
| LSP (FR-402) | 04 §11, 05 §2.9 |

### 6.8 Content and order of v0.5

**Confirmed** (ADR-0068). Each item is the base for the later ones.

| Order | Content | Requirement |
|---|---|---|
| 0 | Base: put the settings keys in a table, align the dispatch of `tree.` and `git.` commands, property tests for Core editing, the HTTP entry point | ADR-0068, ADR-0071 |
| 1 | The trust prompt, and putting trust checks in one place in the Core | NFR-302 |
| 2 | Replace Git with the PC's git (same features as v0.4. Remove gix) | ADR-0069 |
| 3 | Fetch and push | FR-601 |
| 4 | Sign-in to GitHub | FR-602 |
| 5 | Checking for and installing updates | NFR-305, ADR-0070 |
| 6 | Multiple cursors and multiple selections | FR-103 |
| 7 | LSP (diagnostics → completion → go to definition, references, hover → rename) | FR-402 |

**Exit criteria**: The requirements above are implemented and confirmed by evo-testkit and pseudo-console tests. git and language servers are tested both with fakes (`FakeSpawner`) and with real ones installed in CI (git, and at least one such as rust-analyzer). HTTP is tested with a local fake server; CI does not talk to GitHub. All Windows and Linux tests pass in CI. The v0.4 Git tests pass as they are with the external git implementation. The speed and memory targets (NFR-2xx) are met while using a Git repository and a language server (the language server process's memory is counted separately). Update replacement is tested on both Windows and Linux with a fake server and a temporary folder. Sign-in and push are checked on a real machine. Updating from a real release is checked when the version after v0.5.0 is released.

### 6.9 Specifications to decide before v0.6

**Confirmed** (ADR-0074–ADR-0076). The following specifications needed for the scope of v0.6 were written before implementation.

| Item | Where it is written |
|---|---|
| Version split and scope | ADR-0074 |
| Rules for operations that rewrite the working tree and history (unsaved documents, confirmation, copying to local history, operations in progress) | ADR-0075, 04 §10.7.1 |
| Resolving conflicts (the free edition resolves with markers) | ADR-0076, 04 §10.7.3 |
| git commands for each operation | 04 §10.7.2–§10.7.6, §10.7.8 (additional everyday operations) |
| Screens, commands, keys | 05 §2.8.1, §3.3 |

### 6.10 Contents and order of v0.6

**Confirmed** (ADR-0074). Each version is the base for the next.

| Version | Contents | Requirements |
|---|---|---|
| v0.6.0 | Common rules (unsaved documents, confirmation boxes, copying to local history, recognizing operations in progress), the "Git" menu, the branch list (create, switch, delete, rename), pull, merge, resolving conflicts, continue/abort/skip, stash, discarding changes, amend, force push, the commit contents tab, stage all and unstage all, clean, adding to `.gitignore`, merge method, deleting remote branches | FR-605, FR-606 |
| v0.6.1 | History list (with a graph), file history, comparing with past versions, blame, switching to a past commit, range comparison, history filtering, ignoring whitespace, line-level staging | FR-607 |
| v0.6.2 | Tags, remotes, clone, init, submodules, prune, setting the name and email | FR-608 |
| v0.6.3 | rebase (including interactive rebase), cherry-pick, revert, reset | FR-609 |

**Exit criteria** (every version): The tests of the added operations (04 §10.7.7) pass with temporary repositories and a bare remote (no network). Arguments, environment variables, and confirmation cases are tested with `FakeSpawner`. The existing Git tests pass unchanged. Windows and Linux CI pass. The speed and memory targets (NFR-2xx) are met with a Git repository open. On a real machine (Windows), the operations of that version are checked on a real repository (the steps are added to manual-checks during implementation). For v0.6.0, check that operations rewriting the working tree always ask when there are unsaved documents, and that a conflict can be resolved to the end with markers. For v0.6.1, check that the history list does not freeze on a repository with 100,000 commits. For v0.6.3, check that a confirmation always appears when rewriting pushed commits.

### 6.10.1 Content of v0.6.5 (the tree as a file manager)

**Confirmed** (ADR-0084. Decided by the user on 2026-12-21). Implemented in four stages and released together as v0.6.5. Details are in 05 §2.7.1.

| Stage | Content |
|---|---|
| 1 | Context menu, the heading "Tree(T)", key guide, keys for new items and intermediate folders, duplicate, copy path, display toggles, reload, collapse all, width |
| 2 | Marks and bulk operations, jump by first letters, open while staying in the tree, choices when the same name exists, undo, mouse |
| 3 | Show in the OS file manager, open with the default app, file information, sort, back and forward for the root, favorite folders |
| 4 | Compare two files, compare two folders (viewing only) |

**Exit criteria** (every stage): tests for the added operations pass in a temporary folder (under `EVO_TMP`). Existing tests pass unchanged. CI passes on Windows and Linux. Every operation is reachable from the menu and the palette, and no default key uses Alt or Ctrl+Shift+letter. The added operations are checked on real hardware (Windows). Check that bulk deletion and overwriting leave the old versions in the recycle bin. Check that comparing folders with 10,000 items does not freeze.

### 6.10.2 Contents of v0.6.7 (the remaining Git features)

**Confirmed** (ADR-0086. Decided by the user on 2026-12-22). Details are in 04 §10.7.9 and 05 §2.8.1.

- Contents: a reflog screen, worktree, bisect, creating and applying patches, partial clone, sparse checkout, and Git LFS operations (FR-610).

**Exit criteria**: The tests of the added operations (04 §10.7.9) pass with temporary repositories (no network). Existing tests pass unchanged. CI passes on Windows and Linux. Every operation is reachable from "More" in the menu or the palette, and no default key uses Alt or Ctrl+Shift+letter. On real hardware (Windows), check that removing a worktree leaves the folder in the recycle bin, that a bisect reaches the commit that caused the problem, that a created patch applies to another clone, and that the checked-out folders can be reduced and restored.

### 6.10.3 Contents of v0.6.8 (fixing defects and editing improvements)

**Confirmed** (ADR-0087. The scope and the version were decided by the user on 2026-12-22). Details are in 04 §2.1.1, 05 §2.12, and 06 §6.5.

- Contents: fixing defects in input fields, notices, and lists, and indentation, line operations, mouse selection, back and forward, giving a line at startup, counting characters, and choosing the language (FR-110).

**Exit criteria**: The tests of the added operations pass. Existing tests pass unchanged (tests of changed behavior are updated). CI passes on Windows and Linux. Every operation is reachable from the menu and the palette, and no default key uses Alt or Ctrl+Shift+letter. On real hardware (Windows), check that typing right after an input field opens replaces its text, double click and scrolling past the edge, and starting with `evoeditor file:line`.

### 6.10.4 Contents of v0.6.9 (the rest of the editing and screen improvements)

**Confirmed** (the scope and the version. Decided by the user on 2026-12-22. ADR-0088). Details are in 04 §2.1.2, §7, §8.8, 05 §2.13, and 06 §6.5.

- Contents: Home and End in wrapped lines, editing in input fields and the palette, matching brackets, cleanup on save, completing paths, carrying over and recalling search terms, replacing inside a range, project-wide search and Git without a folder, closed tabs and recent files, save all, pane sizes, the mouse on tabs, the scrollbar, menus and the status bar, the line with the cursor, the light color scheme, and applying settings (FR-111, FR-112).

**Exit criteria**: The tests of the added operations pass. Existing tests pass unchanged (tests of changed behavior are updated). CI passes on Windows and Linux. Everything added for the mouse can also be done with keys alone. No default key uses Alt or Ctrl+Shift+letter. The settings that change the contents on save change nothing by default. On real hardware (Windows), check the mouse operations, the `light` color scheme, and applying settings.

### 6.10.5 Contents of v0.6.10 (unified operations and colors)

**Confirmed** (the scope and the version. Decided by the user on 2026-12-22. ADR-0089). Details are in 05 §3.6, §5.4–§5.6, and 06 §6.4.

- Contents: common keys for lists and the list of operations, how focus is shown, reviewing the colors, ten built-in themes and switching them from the screen (FR-113).

**Exit criteria**: The tests of the added operations pass. Existing tests pass unchanged (tests of changed behavior are updated). CI passes on Windows and Linux. The built-in themes pass the tests of the rules in 05 §5.4 (contrast, saturation, number of colors, color vision). No default key uses Alt or Ctrl+Shift+letter. On real hardware (Windows), check how each theme looks, how easy the focus is to see, and switching and saving the theme.

### 6.10.6 Contents of v0.6.11 (rework of background work and file operations)

**Confirmed** (the scope was decided by the user on 2026-12-22, and the version number and the details on 2026-12-23. ADR-0090). For details see 04 §5.6, §7.2, §8.6, 05 §2.7.1, and 06 §6.6.

- Contents: always return the end of background work, put file operations in one queue with progress and stopping, merge writes of the trust list and the favorite folders, search the whole project in parallel, rebuild and reread the tree less often, checks of the rules, and renaming together (FR-114).

**Done when**: the tests of the added operations pass. The existing tests pass as they are (tests of changed behavior are fixed). CI passes on Windows and Linux. After a crashed job, opening, saving, and exiting still work. No default key uses Alt or Ctrl+Shift+letter. In the tree measurement (09 §5), one key in a tree of 10,000 rows fits in half of 16 ms. On a real machine (Windows), check that no half-written file is left when copying a large folder is stopped, and check renaming together and undoing it.

### 6.10.7 Contents of v0.6.12 (distributing deb and rpm packages)

**Confirmed** (scope and version, decided by the user on 2026-12-23. ADR-0091). The details are in 06 §6.9 and §9.4.

- Contents: make and distribute deb and rpm packages for Linux. When installed from a package, evoeditor does not replace itself but shows how to install the new version.

**Done when**: the existing and added tests pass. In CI's package-linux, the deb and rpm install in containers of five distributions, start, and leave nothing behind after removal. The release draft has the deb and rpm, and they are listed in SHA256SUMS.

### 6.10.8 Contents of v0.6.12 (fixes from the full review)

**Confirmed** (the scope, the version number, and the details. Decided by the user on 2026-12-23. ADR-0092).

- Contents: nine defects (permissions when saving on Linux, saving when the folder cannot be written, the in-use marker, the recycle bin, a language server that does not respond, what Git shows, and so on), four items for speed and memory (search, tab names, swap, opening by file name), and eight items of tidying duplication.

**Done when**: each fixed defect has a test that fails before the fix (what can only be tried on a real machine is written in manual-checks). The existing tests pass as they are (tests of changed behavior are fixed). CI passes on Windows and Linux. Counting a search with 100,000 matches in a 100 MB file finishes within 1 second. One screen with 200 tabs fits in half of 16 ms. On a real machine (Windows), check that deleting something that does not fit in the recycle bin asks first.

### 6.10.9 Contents of v0.6.13 (Go, Java and PHP, and faster completion)

**Confirmed** (the scope, the version number, and the details. Decided by the user on 2026-12-23. ADR-0093). For details see 04 §9.1, §9.5, and §11.1 to §11.3.

- Contents: highlighting, simple highlighting, line comments and language servers for Go, Java and PHP. Completion is requested from the first character without waiting, and answers are not discarded while typing. Reading answers is lighter. A fix for the defect where candidates after the 1,000th never appeared.

**Done when**: the samples of the three added languages are colored, and with arbitrary edits simple highlighting gives the same result as rereading from the beginning. The new behavior of completion (no waiting, mapping and using answers, asking again, Esc, Enter, answers with more than 1,000 candidates) has tests. The existing tests pass as they are (tests that assumed the 150 ms wait are fixed). CI passes on Windows and Linux. Even with 10,000 candidates, the list appears by the second character when typing every 80 ms. Check that completion appears with gopls, jdtls and intelephense.

### 6.10.10 Contents of v0.6.14 (seven basic features for writing code)

**Confirmed** (the scope, the version number, and the details. Decided by the user on 2026-12-23. ADR-0094). For details see 04 §2.1.3, §2.3, §2.4 and §11.3.1, and 05 §2.14.

- Contents: formatting code (also on save), code actions and organizing imports, function parameters, a list and search of symbols, automatic closing of brackets and quotes, column selection, and folding.

**Done when**: each of the seven features has core tests and screen tests. Every operation can be reached with keys and menus alone. Formatting documents in CRLF and Shift_JIS does not change the line endings or the encoding. Column selection on lines with full-width characters loses no characters. Formatting, code actions, function parameters and symbols work with a real rust-analyzer. The existing tests pass as they are. CI passes on Windows and Linux.

### 6.10.11 Contents of v0.6.15 (strengths in Japanese and encodings)

**Confirmed** (the scope and the version number. Decided by the user on 2026-12-24. ADR-0095). The details are also **confirmed** (the user tried them on a PC and approved them on the same day). For details see 04 §2.1.4, §2.5, §7.3 and §7.4, and 05 §2.15.

- Contents: character check, table view of CSV and TSV, removing duplicate lines, and extracting the lines that match a condition.
- Distribution with winget is not in this version either (on hold).

**Done when**: each of the three features has core tests and screen tests. Every operation can be reached with keys and menus alone. When one cell of a CSV file in Shift_JIS and CRLF is edited and saved, no other bytes change. With a 10 MB CSV file open, typed characters appear without waiting. The existing tests pass as they are. CI passes on Windows and Linux.

### 6.10.12 Contents of v0.6.16 (strengths in the terminal)

**Confirmed** (the scope and the version number. Decided by the user on 2026-12-24. ADR-0096). The details are also **confirmed** (the user tried them on a PC and approved them on the same day). For details see 04 §2.6, §5.7, §8.9 and §12, 05 §2.16, and 06 §6.3.1.

- Contents: running tasks and going from the results, passing the selection through an external command, opening from standard input, and following the end of a log.
- Distribution with winget is not in this version either (on hold).

**Done when**: each of the four features has core tests and screen tests. Every operation can be reached with keys and menus alone. No command runs in an untrusted folder. Following a log in Shift_JIS shows no broken characters. Even with a command whose output never stops, key input is not delayed and the command can be stopped. After stopping and after quitting, no child process remains. The existing tests all pass unchanged. CI passes on Windows and Linux.

### 6.10.13 Contents of v0.6.17 (completion, snippets, the error list, highlighting)

**Confirmed** (the scope and the version number. Decided by the user on 2026-12-25. ADR-0097). The details are also **confirmed** (the user approved them on the same day). For details see 04 §2.7, §9.6, §11.3.2 and §11.3.3, and 05 §2.17 and §3.2.3.

- Contents: word completion without a language server, snippets (from language server completion and your own), a list of diagnostics including files that are not open, highlighting for SQL, INI, Properties, Batch, Dockerfile, Makefile and Visual Basic, and keeping the order in Ctrl+P across runs.
- Distribution with winget is not in this version either (on hold).

**Done when**: each of the five features has core tests or crate tests. Every operation can be reached with keys and menus alone. Even in a 10 MB document, typing is not held up. In the seven languages, the colors after any edits equal those read again from the start. After a language server crashes, no old diagnostics remain in the list. The existing tests all pass unchanged. CI passes on Windows and Linux.

### 6.10.14 Contents of v0.6.18 (memory, size, speed, safety)

**Confirmed** (the scope and the version number. Decided by the user on 2026-12-25. ADR-0098). The details are also **confirmed** (the user approved them on the same day). For details see 04 §1.3, §2.2, §2.4, §2.7, §3, §5.5, §7, §7.1 and §10.7.1, 06 §9.2, and 09 §2 and §5.

- Memory and speed: the diff of large documents, reloading, rewriting a whole document, Markdown with many headings, searching for a word that is not there, and long lines.
- Size: make the executable smaller. Reduce the memory used just after startup.
- Safety: fix two crashes. Put limits on operations that use memory without limit. Make files with long names savable. Fix how names are given to git, and a gap in renaming.
- Bug: fix equal lines appearing as changed lines in the diff view and in the Git marks for changed lines.
- No new features, keys or settings are added. The boundary types and the dependencies do not change either.
- Distribution with winget is not in this version either (on hold).

**Done when**: in the newly measured scenes, neither time nor memory is worse than in the previous version. The targets in the existing scenes (09 §5) are kept. Tests with random sequences of operations and random terminal input are added and do not crash. The existing tests all pass unchanged. CI passes on Windows and Linux.

### 6.10.15 Contents of v0.6.19 (preventing garbled text)

**Confirmed** (the scope and the version number. Decided by the user on 2026-12-26. ADR-0099). The details are also **confirmed** (the user approved them on the same day). For details see 04 §4.2, §4.5 and §10.4.

- Detection: files with Japanese only near the end, short Japanese, UTF-16 without BOM, partly broken UTF-8, and declarations in the file.
- Asking: each choice shows one line read in that encoding.
- After detection: reloading, session restore, the history, comparison, Git, configuration files, and command output.
- Saving: files with user-defined characters and JIS X 0212 characters can be edited.
- Changing the line break kind unifies the whole file without asking (added by the user on 2026-12-26. ADR-0100).
- No new keys or settings. The boundary types and dependencies do not change.
- Distribution through winget is not in this version either (on hold).

**Exit criteria**: every scene listed in ADR-0099 has a test. When Japanese prose is converted line by line to Shift_JIS and EUC-JP and detected, no line opens in a wrong encoding without asking. The rate of taking files in other languages as Japanese does not change from the previous version. All earlier tests pass as they are. CI passes on Windows and Linux.

### 6.10.16 Contents of v0.6.20 (trial version for Mac)

**Confirmed** (the target, trial version, signing, version number, settings location, how names are compared, and saving. Decided by the user on 2026-12-26. ADR-0101). See 06 §9.3.

- Distribute an executable that runs on Macs with Apple silicon as tar.gz. No Apple signing or notarization.
- Make the clipboard, trash, keychain, saving, drive list, file watching and updates work on a Mac.
- Find names and text written with separated voiced marks in search and filtering (on every OS).
- No new keys or settings. The boundary types do not change.
- Distribution through winget is not included in this version either (on hold).

**Exit criteria**: the existing tests also pass on a Mac as they are. There are tests of the real clipboard, trash and keychain of a Mac, and tests that run the executable in a pseudo terminal (typing, saving, standard input, recovery). The same tar.gz as the distribution can be extracted and started. CI passes on Windows, Linux and macOS.

### 6.10.17 Contents of v0.6.21 (vendor-specific characters, table columns, recording and playing, the same name, implementations and type definitions)

**Confirmed** (the scope, that it is free, and the version number. Decided by the user on 2026-12-27. ADR-0103). The details are also confirmed. See 04 §2.5, §2.8, §2.9, §4.1 and §11.3, and 05 §2.18.

- Make Shift_JIS and EUC-JP files with characters that have two codes, such as "髙", editable. Saving without a change gives back the original bytes.
- Add and delete columns in the table view of CSV and TSV.
- Record one macro of key operations and play it a chosen number of times.
- Mark the same name as the one at the cursor.
- Go to implementation and go to type definition.
- Filtering, sorting and totals of columns, and saving macros, managing them and running them over many files, are not included (candidates for the paid edition).
- Distribution through winget is not included in this version either (on hold).

**Exit criteria**: there is a test that every character with two codes gives the same bytes when read and written. There is a test that random steps, recorded and then played from the same place, give the same text, and that one undo takes it back. There is a test that adding and then deleting a column restores the text. With the real rust-analyzer, going to implementations and type definitions works. CI passes on Windows, Linux and macOS.

### 6.10.18 Contents of v0.6.22 (cursor, search, diff, going by name, indent, \uXXXX)

**Confirmed** (the scope, that it is free, and the version number. Decided by the user on 2026-12-27. ADR-0104). The details are also confirmed. See 04 §2.10, §4.2, §7.2, §11.3.1 and §11.3.4, and 05 §2.6 and §4.5.

- Keep the cursor at the same word after formatting and reloading.
- In project search, leave out files without the word before decoding them.
- In the in-line diff, compare letters and digits by word.
- In encoding detection, skip a reading that is not needed.
- In documents without a language server, go to definitions and list uses by name.
- Align the continued lines of a wrapped line with the indent of the original line.
- Convert between characters and `\uXXXX` in the selection.
- Distribution through winget is not included in this version either (on hold).

**Exit criteria**: there is a test that the cursor is at the same character before and after formatting. There is a test that searching with and without leaving files out first gives the same results for various encodings and words. There is a test that turning text into `\uXXXX` and back restores it. There is a test that the definition is found by name in each of the 13 languages. CI passes on Windows, Linux and macOS.

### 6.10.19 Contents of v0.6.23 (fixes for the problems found in the full review)

**Confirmed** (the scope and the version number. Decided by the user on 2026-12-28. ADR-0105). The details are also confirmed. See 04 §7, §7.2, §8.2, §10.6, §10.7 and §11, and 06 §6.4, §6.9 and §9.2.

- Recovering several documents in a row does not lose what was recovered earlier.
- Fix mistakes in project-wide replace, regular expression replace inside a range, and search that matches full-width with half-width.
- After a file is renamed or its language is chosen again, bring the language server and other parts in line.
- Fix the lines added to `.gitignore`, repositories opened through a link, and the environment passed to git.
- Add the setting `diff.ignore_whitespace`, which was in the specification but missing. While ignoring whitespace, whether a line is indented or not is ignored too.
- On Linux, read keys typed at the moment the window is resized without delay.
- Fix details of updates and dependency checks.
- No new features are included.

**Exit criteria**: each fix has a test that failed before it (except those that are hard to test, such as OS permissions). All tests and cargo-deny pass. CI passes on Windows, Linux and macOS.

### 6.10.20 Contents of v0.6.24 (fixes for cutting the text in the middle of a character)

**Confirmed** (fixing the problem with conflicted files, and the version number. Decided by the user on 2026-12-28. ADR-0106). The second item and the details are also confirmed. See 04 §10.7.3.

- Opening a file in a Git conflict that has lines in Japanese or similar text does not crash the editor.
- Going to the next character that cannot be saved does not crash when Japanese text follows it.
- No new features are included.

**Exit criteria**: each fix has a test that failed before it. All tests pass. CI passes on Windows, Linux and macOS.

### 6.10.21 Contents of v0.6.25 (an icon for the Windows executable)

**Confirmed** (giving the executable an icon. Decided by the user on 2026-12-29. ADR-0107). The version number and the details are also confirmed.

- `evoeditor.exe` gets an icon.
- The editing features do not change.

**Exit criteria**: a test checks that the executable holds every size of the icon. On a real Windows machine, it shows correctly in Explorer. All tests pass. CI passes on Windows, Linux and macOS.

### 6.10.22 Contents of v0.6.26 (vulnerability fixes for the Linux version)

**Confirmed** (releasing this fix on its own first. Decided by the user on 2026-12-30. Addendum to ADR-0105).

- Release a version with zbus 5.19.2 and zvariant 5.15.2, which the Linux version uses to store the GitHub sign-in (RUSTSEC-2026-0724, 0740 and 0741).
- The features do not change. The Windows and macOS versions do not contain zbus and are not affected.

**Exit criteria**: the dependency check (cargo-deny) passes with no exceptions. All tests pass. CI passes on Windows, Linux and macOS.

### 6.10.23 Contents of v0.6.27 (restructuring so that the paid version can use the same parts)

**Confirmed** (making the four changes below in v0.6.27. Decided by the user on 2026-12-30. ADR-0109). The details are proposed.

- Pass the product information (name, version, where to check for updates, the name of the GitHub token, and so on) at startup.
- Split strings and themes out into evo-i18n and evo-theme.
- Move reading the settings, recovery, restoring the previous tabs, and opening the files in the arguments to evo-app.
- Make the values of the `pro.*` settings available to the caller.
- Appearance and behavior do not change. The paid version itself, evo-api and the compatibility check are not included.

**Exit criteria**: a test checks that the free version's product information has the same values as before. A test checks that passing a product with another name changes every update location and name. The existing tests pass with their expected values unchanged. CI passes on Windows, Linux and macOS.

### 6.10.24 Contents of v0.6.28 (installed version for Windows)

**Confirmed** (the scope and the version. Decided by the user on 2026-12-30. ADR-0110). The details are also confirmed (06 §6.1, §6.9, §9.5).

- Contents: make and distribute an installer for Windows. Settings are kept in `%APPDATA%\evoeditor\` and stay after upgrades and removal. The update feature also works when installed with the installer.
- The behavior of the zip version does not change.
- A language server that cannot start is stopped, and the reason is reported (ADR-0111). This is also in the zip version.
- After the release, this installer is registered with winget. The registration is done in winget's own repository, and nothing is added to this one.

**Exit criteria**: installing, upgrading while running and removing pass on Windows in CI, without changing other PATH entries or the settings. The existing tests of the zip version pass without changing the expected values.

### 6.10.25 Contents of v0.6.29 (Rust 1.101)

**Confirmed** (the scope and the version. Decided by the user on 2026-12-31. ADR-0112).

- Raise the Rust used for building from 1.97 to 1.101, and make the fixes this requires.
- Appearance and behavior do not change. The dependency versions and the MSRV (1.95) do not change either.

**Exit criteria**: clippy of 1.101 passes with no findings. The existing tests pass with their expected values unchanged. `cargo check` also passes with the MSRV, 1.95. CI passes on Windows, Linux and macOS.

### 6.10.26 Contents of v0.6.30 (dependency updates and new Rust features)

**Confirmed** (the scope. Decided by the user on 2026-12-31. ADR-0113).

- Raise the dependencies published at least 7 days ago, and the PHP grammar. Raise the MSRV to 1.101.
- Leave no paths of the build location in the release executable.
- On Windows, resume a child process only after it is in the job object.
- Use the new forms of the standard library. Appearance and behavior do not change.

**Exit criteria**: the existing tests pass with their expected values unchanged. The release executable has no paths of the build location. On Windows, a grandchild left by a child that ends right away is also stopped (test). CI passes on Windows, Linux and macOS.

### 6.10.27 Contents of v0.6.31 (fixes with the paid version in view)

**Confirmed** (the scope and the version. Decided by the user on 2026-12-31. ADR-0114). What to fix and how is proposed.

- Do not look up the text tree again in drawing and wrapping. A table that looks up keys from commands, terminal cells with fewer allocations, and line operations that go from front to back only once.
- Reduce the copies made on the way in large paste and copy. Return the memory of closed documents to the OS (glibc).
- Move the screen rules into evo-front, which evo-tui uses (05 §2.20). Move how the display language and theme are decided into evo-app.
- Add what the GUI lacks to the boundary (05 §2.19). Let the way of measuring character widths be passed from outside.
- The look and operation do not change.

**Exit criteria**: the existing tests pass with their expected values unchanged. The terminal screen is the same as in the previous version. The "large screen" scenes of 09 §5 are faster than in the previous version. With a measurement that counts widths ten times larger, cursors and wrapping are at the same positions as with column measurement (test).

### 6.10.28 Contents of v0.7.0 (fixes left before the paid version)

**Confirmed** (making the six fixes of ADR-0115. Decided by the user on 2027-01-01). How to fix is proposed (ADR-0116).

1. Make the entry-point crate evo-api (02 §1.1).
2. Pass the reloaded settings to the caller together with the appearance (06 §6.4).
3. Show the list of operations for that place with a right click in the text (05 §2.21).
4. Move the startup arguments and the calls that show no screen into evo-app (04 §8.1).
5. Fill in the product name in messages and templates from the product information.
6. Add the compatibility check to CI (09 §4).

**Exit criteria**: the existing tests pass with their expected values unchanged. A test that assembles a screen other than a terminal from evo-api alone passes. Texts of the free version such as `--help` are the same as in the previous version. The compatibility check finds a change that breaks compatibility on purpose.

### 6.10.29 Contents of v0.7.1 (submenus)

**Confirmed** (how the menus are grouped. Decided by the user on 2027-01-02). The details are proposed (ADR-0117).

1. Group the eight headings of the menu into submenus (05 §7.1.1).
2. Group the list of operations of the right click and Shift+F10 in the same way (05 §2.23).
3. Let the frontend's own commands be added to the menu, the palette and the key list (05 §2.22).
4. Accept the place pressed inside an input field (05 §2.22).

**Done when**: every operation in the menu of the previous version is somewhere. No list has more than 15 items. Every item can be reached with the keyboard alone. Submenus can be read on terminals of 80 and 40 columns.

### 6.10.30 Contents of v0.7.2 (changing settings one at a time)

**Confirmed** (that settings can be changed from a screen. Decided by the user on 2027-01-02). The details and the version number are proposed (ADR-0118).

1. Add to the table of setting keys the form of value each accepts and how to take out its current value, and return a list.
2. Extend the rewriting of the color scheme to every item (06 §6.5.1).
3. Make it usable from evo-api.

**Done when**: any item of the table can be written from a screen and reads back as the same value. Rewriting does not change other lines or comments. The behavior of the free version does not change.

### 6.11 Assignment after v0.6

| Version | Contents | Requirements | To decide first |
|---|---|---|---|
| After v0.6 | Nothing assigned. (LSP code actions and formatting, and column selection, went into v0.6.14. §6.10.10. The rest of Git went into v0.6.7. §6.10.2) | — | — |

- A trial version for macOS was released in v0.6.20 (ADR-0101). When to end the trial, Apple signing, and distribution through Homebrew are decided from the reports of users.
- AI integration and external control (FR-7xx) go only into the paid version and are not assigned to any free version (ADR-0102). The types (edit origins, `Suggestion` decorations, semantic queries, command schemas) were added in M2 and stay on the public side (ADR-0043).

## 7. First paid version

- The GUI prototype moved from M1 (step 3 of §3, OQ-05) was finished on 2026-12-31, and GPUI was chosen (**confirmed**, ADR-0115).
- Next, release the fixes left on the public side in v0.7.0 (the order is **confirmed**, how to fix is **proposed**. ADR-0115, ADR-0116, §6.10.28). The boundary types become 1.0 after the first version can draw all screens (**proposed**).
- Build evo-gui in evoeditor-pro on top of the boundary types decided in M1 (ADR-0010).
- Start after the free version has released v0.1 and the boundary types are stable. Until then, keep only the results of the M1 prototype.
- Scope of the first version: the GUI, with the same editing features as the free version (**confirmed**, 2027-01-01. 01 §4). Paid-only features (FR-902, including AI integration) are added from the next version.
- Preparing for sales: the sales site, the EULA, license key checking (FR-903), and a similar-code check before release (ADR-0015).

## 8. Open questions

No new open questions were added in this document. The open questions to decide before each stage are written in the sections above.
