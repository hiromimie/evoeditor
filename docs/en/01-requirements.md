# 01. Requirements

[English](01-requirements.md) | [日本語](../01-requirements.md)

> This is an English translation of the Japanese document [../01-requirements.md](../01-requirements.md). If the two differ, the Japanese version is correct (ADR-0073).

evoeditor aims to be an editor in which Japanese text can be edited safely and comfortably. In the end it will have features close to those of a full-featured editor (tree, tabs, splits, LSP, syntax highlighting, search, diff, Git), but the first public version is limited to "open, edit, search, save, Japanese".

Status legend: **Confirmed** / **Proposed** / **Not started**. The grounds for each decision are given by number in [03-decisions.md](03-decisions.md).

## 1. Purpose and audience

| Item | Content | Status |
|---|---|---|
| Purpose | An editor whose top priorities are the quality of Japanese editing (character width, IME, encodings) and saving that never breaks files | Confirmed |
| Target users | Developers who work with Japanese documents and code. The free version (TUI) for people who use a terminal, and the paid version for people who want a GUI | Confirmed |
| Target OS | Windows only at first. Linux and macOS are supported later (ADR-0009). Linux from v0.3, and macOS from v0.6.20 as a trial version for Apple silicon (ADR-0101) | Confirmed |
| UI language | Japanese and English. The default follows the OS setting and can be chosen with the setting `ui.language`. Strings are embedded in evo-i18n, and fall back to English if not found (ADR-0012, ADR-0046) | Confirmed |

## 2. Functional requirements

ID scheme: `FR-<area><number>`. The scope of each version is decided in [§4](#4-scope-of-each-version), and the assignment of each requirement from v0.2 on in [08-roadmap.md](08-roadmap.md) §6.

### 2.1 Editing (FR-1xx)

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-101 | Open, edit, save and save as | Free | Confirmed |
| FR-102 | Undo / redo. Can go back across saves | Free | Confirmed |
| FR-103 | Multiple cursors and multiple selections (v0.5. ADR-0068, 04 §2.2) | Free | Confirmed |
| FR-104 | Open several documents and switch between them with tabs | Free | Proposed |
| FR-105 | Split the screen | Free | Proposed |
| FR-106 | Soft wrap. Off by default, toggled per view. Line-breaking rules only push characters out to the next line; no hanging punctuation (ADR-0052) | Free | Confirmed |
| FR-107 | Make spaces, full-width spaces and line endings visible. Toggled per view (ADR-0052, ADR-0053, 05 §4.6) | Free | Confirmed |
| FR-108 | Go to a given line number, toggle comments, duplicate and move lines (v0.4.5. ADR-0062, 04 §2.1) | Free | Confirmed |
| FR-109 | Session restore. Restores the tabs, splits and cursor positions from the last exit. Unsaved changes are not restored (v0.4.6. ADR-0063, 04 §8.7) | Free | Confirmed |
| FR-110 | Keep the indentation on a new line, indentation that follows the file and `.editorconfig`, delete, join and sort lines, upper and lower case conversion, count characters (v0.6.8. ADR-0087, 04 §2.1.1) | Free | Confirmed |
| FR-111 | Show and go to the matching bracket; clean up trailing whitespace and the final newline on save (off by default) (v0.6.9. ADR-0088, 04 §2.1.2) | Free | Confirmed |
| FR-112 | Reopen a closed tab, recent files, save all, close other tabs, resize panes (v0.6.9. ADR-0088, 05 §2.13) | Free | Confirmed |
| FR-113 | Use the same keys in every list, and show a list of the operations for the place. Choose a color theme from the screen while looking at it (v0.6.10. ADR-0089, 05 §3.6, §5.6) | Free | Confirmed |
| FR-114 | Show the progress of file operations in the tree, and stop them partway. Rename the marked files and folders together in an editor tab (v0.6.11. ADR-0090, 05 §2.7.1) | Free | Confirmed |
| FR-115 | Typing a bracket or quote also inserts the closing one. Typing the closing one steps over it, and Backspace deletes the pair (v0.6.14. ADR-0094, 04 §2.1.3) | Free | Confirmed |
| FR-116 | Select a rectangle by display columns (column selection). It follows the width of full-width characters, and can be pasted as a rectangle (v0.6.14. ADR-0094, 04 §2.3) | Free | Confirmed |
| FR-117 | Fold by indentation and by Markdown headings (v0.6.14. ADR-0094, 04 §2.4) | Free | Confirmed |
| FR-118 | Remove duplicate lines. The first one is kept (v0.6.15. ADR-0095, 04 §2.1.4) | Free | Confirmed |
| FR-119 | View and edit CSV and TSV as a table with aligned columns. Parts that were not touched are saved with their original bytes (v0.6.15. ADR-0095, 04 §2.5) | Free | Confirmed |
| FR-120 | Pass the selection through an external command and replace it with the output. One undo takes it back. Runs only in trusted folders (v0.6.16. ADR-0096, 04 §2.6) | Free | Confirmed |
| FR-121 | Open from standard input (`git log \| evoeditor -`). The encoding and line endings are detected as for files (v0.6.16. ADR-0096, 04 §8.9) | Free | Confirmed |
| FR-122 | Follow the end of a log. Only what was added is read, in the encoding of the file (v0.6.16. ADR-0096, 04 §5.7) | Free | Confirmed |
| FR-123 | Offer the words in the open documents as completion candidates, even in documents without a language server (v0.6.17. ADR-0097, 04 §11.3.2) | Free | Confirmed |
| FR-124 | Snippets. Insert completions from language servers and your own snippets, and move through the places to fill in with Tab (v0.6.17. ADR-0097, 04 §2.7) | Free | Confirmed |
| FR-125 | In the table view of CSV and TSV, add and delete columns. One undo takes it back (v0.6.21. ADR-0103, 04 §2.5) | Free | Confirmed |
| FR-126 | Record one macro of key operations, and play it a chosen number of times. One undo takes back the playback (v0.6.21. ADR-0103, 04 §2.8) | Free | Confirmed |
| FR-127 | Mark other uses of the name at the cursor in the visible part. No language server is needed (v0.6.21. ADR-0103, 04 §2.9) | Free | Confirmed |
| FR-128 | Convert between characters and the `\uXXXX` form in the selected range (v0.6.22. ADR-0104, 04 §2.10) | Free | Confirmed |

### 2.2 Search and replace (FR-2xx)

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-201 | Plain-text search and replace. Toggle case sensitivity and whole words. After reaching the end, continue from the beginning. Replace all can be undone with one undo (ADR-0046, 04 §7) | Free | Confirmed |
| FR-202 | Regular-expression search and replace. Replacement can use `$1`, `${name}` and `$$`. `^` and `$` match at any line ending (CR, LF or CRLF), and multi-line matches and `\n` are allowed (ADR-0013, ADR-0046, 04 §7) | Free | Confirmed |
| FR-203 | A search option that ignores the difference between full-width and half-width, and between hiragana and katakana (ADR-0052, 04 §7) | Free | Confirmed |
| FR-204 | Project-wide search. Respects `.gitignore` | Free | Proposed |
| FR-205 | Extract the lines that match a condition (or do not match) into a new tab (v0.6.15. ADR-0095, 04 §7.3) | Free | Confirmed |

### 2.3 Encodings and Japanese (FR-3xx)

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-301 | Read and write UTF-8 (with or without BOM), UTF-16, Shift_JIS, EUC-JP and ISO-2022-JP | Free | Proposed |
| FR-302 | Detect the encoding automatically, and let the user specify it again | Free | Proposed |
| FR-303 | Compute character width per grapheme, and let the East Asian ambiguous width be switched in the settings | Free | Proposed |
| FR-304 | Show the IME's uncommitted text in place at the cursor (in the TUI, this is met by the terminal's own display. 06 §4.2) | Free | Confirmed |
| FR-305 | Character check. List characters that cannot be saved, separated voicing marks, half-width katakana, vendor-specific characters and look-alike characters, and fix the chosen ones (v0.6.15. ADR-0095, 04 §7.4) | Free | Confirmed |
| FR-306 | Files that contain Japanese open without garbled text, even if the Japanese is short or only near the end. When it cannot be decided, show the results of reading and let the user pick (v0.6.19. ADR-0099, 04 §4.2) | Free | Confirmed |

### 2.4 Development support (FR-4xx)

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-401 | Syntax highlighting (tree-sitter) | Free | Confirmed |
| FR-402 | LSP (diagnostics, completion, go to definition, rename. v0.5 also has references and hover. ADR-0068, 04 §11) | Free | Confirmed |
| FR-403 | File tree (ADR-0054, 05 §2.7) | Free | Confirmed |
| FR-404 | Command palette (ADR-0052, ADR-0053, 05 §3.2.2) | Free | Confirmed |
| FR-405 | Find and open a file under a folder by part of its name (v0.4.4. ADR-0061, 05 §3.2.3) | Free | Confirmed |
| FR-406 | Format code: the whole document, the selection, and on save (off by default) (v0.6.14. ADR-0094, 04 §11.3.1) | Free | Confirmed |
| FR-407 | Code actions (suggested fixes, organizing imports) (v0.6.14. ADR-0094, 04 §11.3.1) | Free | Confirmed |
| FR-408 | Show the parameters of a function (v0.6.14. ADR-0094, 04 §11.3.1) | Free | Confirmed |
| FR-409 | List and search symbols, in the current document and in the whole project. In Markdown, headings (v0.6.14. ADR-0094, 04 §11.3.1) | Free | Confirmed |
| FR-410 | Run a task (build, test and so on), stream its output into a tab, and go to the files and lines that appear in it. Runs only in trusted folders (v0.6.16. ADR-0096, 04 §12) | Free | Confirmed |
| FR-411 | A list of the diagnostics of the whole project, including files that are not open (v0.6.17. ADR-0097, 04 §11.3.3) | Free | Confirmed |
| FR-412 | Go to implementation and go to type definition (language server) (v0.6.21. ADR-0103, 04 §11.3) | Free | Confirmed |
| FR-413 | In documents not connected to a language server, go by name to what looks like the definition, and list where the name is used (v0.6.22. ADR-0104, 04 §11.3.4) | Free | Confirmed |

### 2.5 diff (FR-5xx, ADR-0011)

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-501 | Show Git changed lines next to the line numbers | Free | Confirmed |
| FR-502 | Compare files with each other and buffers with each other. Side-by-side and inline display (v0.2. ADR-0046). v0.1 shows, line by line in a read-only temporary view, two files or a buffer against its saved content (ADR-0046, 04 §7.1) | Free | Confirmed |
| FR-503 | In-line diff (one character at a time for Japanese, one word at a time for letters and digits. The latter from v0.6.22. ADR-0104), moving between differences, taking in and reverting by hunk (v0.2. v0.1 is line-level only. ADR-0046) | Free | Confirmed |
| FR-504 | Three-way merge (a screen to resolve conflicts) | Paid | Confirmed |
| FR-505 | Folder comparison and advanced diff. The basics (the list comparing two folders, and viewing the diff of each file. v0.6.5. ADR-0084) are free. Advanced diff (detection of moved lines, overview map of differences) is paid (ADR-0102) | Basics free, advanced diff paid | Confirmed |

### 2.6 Git and GitHub (FR-6xx, ADR-0014)

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-601 | Git status display, diff, stage, commit, push, fetch (done with the PC's git from v0.5. ADR-0069) | Free | Confirmed |
| FR-602 | Sign in to GitHub (OAuth device flow). The token is stored in the OS credential store | Free | Confirmed |
| FR-603 | PR review screen | Paid | Confirmed |
| FR-604 | Issue screen | Paid | Confirmed |
| FR-605 | Creating, switching, deleting, and renaming branches. pull, merge, stash, discarding changes in the working tree, amending the last commit (amend), force push. Stage all and unstage all, removing untracked files at once, adding to `.gitignore`, merge method (`--no-ff`, `--squash`), deleting remote branches (v0.6.0. ADR-0074, ADR-0075) | Free | Confirmed |
| FR-606 | Resolving conflicts. Conflict markers in a document are handled as blocks, and one side or both are chosen. Continue, abort (v0.6.0. ADR-0076. The three-way merge screen is paid under FR-504) | Free | Confirmed |
| FR-607 | History list (with a graph), file history, comparing with past versions, blame. Range comparison, history filtering, diffs ignoring whitespace, line-level staging (v0.6.1. ADR-0074) | Free | Confirmed |
| FR-608 | Tags, managing remotes, clone, init, submodules, prune, setting the name and email (v0.6.2. ADR-0074) | Free | Confirmed |
| FR-609 | rebase (including interactive rebase), cherry-pick, revert, reset (v0.6.3. ADR-0074) | Free | Confirmed |
| FR-610 | A reflog screen, worktree, bisect, creating and applying patches, partial clone, sparse checkout, Git LFS operations (v0.6.7. ADR-0086) | Free | Confirmed |

### 2.7 AI integration and external control (FR-7xx, ADR-0043)

None of these are built in v0.1. v0.1 only includes the types (ADR-0043). All of them go only into the paid version and not into the free version (confirmed in ADR-0102). "Status" in the table below is about the content of each requirement.

| ID | Requirement | Free / Paid | Status |
|---|---|---|---|
| FR-701 | AI inline completion. Show candidates faintly in the text, and allow accepting, accepting word by word, and discarding | Paid | Proposed |
| FR-702 | Code generation and changes by AI. Results are shown as a diff and accepted by hunk. The text is never rewritten directly | Paid | Proposed |
| FR-703 | Control from external agents (MCP). Disabled by default. Has levels of permission | Paid | Proposed |
| FR-704 | Run agents from the editor (ACP) | Paid | Proposed |
| FR-705 | Start without a screen (`--headless`) and open only the entry point for external control | Paid | Proposed |
| FR-706 | Choose where AI connects to (cloud API, local LLM). No communication by default | Paid | Proposed |

### 2.8 Paid-only features (FR-9xx)

| ID | Requirement | Status |
|---|---|---|
| FR-901 | GUI (GPUI. ADR-0010, ADR-0115) | Confirmed |
| FR-902 | FR-504, the advanced diff of FR-505, FR-603, FR-604, FR-701–706 (AI integration and external control. ADR-0102) | Confirmed (the content of FR-701–706 is proposed) |
| FR-903 | License key check. Must be verifiable offline | Proposed |

## 3. Non-functional requirements

### 3.1 Data safety (NFR-1xx)

No failure may break the original file. When the editor cannot save, it never silently changes the content.

| ID | Requirement | Status |
|---|---|---|
| NFR-101 | Atomic save: write to a temporary file in the same folder, fsync, then replace. On Windows, use ReplaceFileW (always passing a backup name) to keep attributes and ACLs. Replacing changes the file's owner to the person who saved and gives it a new file ID (ADR-0029) | Confirmed (ADR-0029) |
| NFR-102 | In places where replacing is not possible (some network drives, WSL's DrvFs) and for files with hard links, create a backup on the same volume, then write directly. Do not truncate the original first; adjust the length after writing. Before writing, write a "saving" marker (target path, backup path, hash of the old version, hash of the content being written) to the per-PC location (NFR-503), and delete it when done. If the marker remains at the next start, show the diff against the backup and let the user choose whether to restore from the backup. Temporary files (`.tmp`) and backups (`.bak`) left partway through the procedure are looked for before reading settings and when opening the user's files. On FAT and exFAT, atomic replacement is not guaranteed (ADR-0029, ADR-0044) | Confirmed (ADR-0029, ADR-0044) |
| NFR-103 | Keep the encoding, BOM, line ending, presence of a final newline, permissions and symbolic links (write to the link target) as they were when opened | Proposed |
| NFR-104 | If there are characters that cannot be represented in the encoding, stop saving, show where they are, and let the user choose. Files containing bytes that cannot be converted are opened read-only | Proposed |
| NFR-105 | Write unsaved changes to the swap file after a fixed time (proposal: 2 seconds) once editing stops, and offer recovery after a crash. Pass an O(1) copy of the text to the swap thread to write, and do not write if nothing changed since last time. On panic or when the console is closed, only finish writing the copy already handed over. Do not overwrite the previous good swap; write under another name, then replace. Delete the swap only when the saved version is the same as or newer than the swap's version, and do the deletion on the swap thread too, in order with the writes. For files over the NFR-205 limit, lengthen the write interval; writing on failure is not guaranteed (ADR-0027, ADR-0030, ADR-0044) | Confirmed (ADR-0030, ADR-0044) |
| NFR-106 | Record the modification time, size, hash (xxh3) and file ID when opening, and compare them before saving. If the file changed externally (including being deleted), do not overwrite it; show a diff. Check once more through the handle just before replacing; if the moved-aside old version differs from the record, report that an external change may have been overwritten and keep the old version. After a successful save, take the values to compare again from the written file. A small gap remains between the check and the replacement (ADR-0029). Compute the hash only when all other values are the same, and only when checking on file systems with coarse timestamps (FAT and the like) and just before saving (on any file system); do not take it when returning to the screen (Focus). On file systems whose file IDs are not reliable (network drives and the like), do not compare IDs (ADR-0044) | Confirmed (ADR-0029, ADR-0044) |
| NFR-107 | Do not use mmap (it crashes if the file is truncated externally). Stream the read in chunks, and forbid saving and swap until reading and the round-trip check are done (ADR-0032) | Confirmed (ADR-0032) |
| NFR-108 | Swap confidentiality: create swap files and their folder with an explicit DACL readable only by the user (break inheritance). If the original file is EFS-encrypted, create the swap as an EFS-encrypted file too (ADR-0044). If the swap cannot be written, report it in the status bar. The file name is a hash of the original path plus a per-process identifier; unnamed documents get a random name. After save as, delete the old swap; if the new name matches a confidential pattern, delete it at once and stop writing. Exclude swap files of living processes from the recovery candidates, and if two processes open the same file, make the later one read-only (ADR-0044). Patterns of files for which no swap is written can be set (default: `.env`, `*.pem`, `*.key`, `*.kdbx`, and so on). Delete the swap at once if recovery is declined; old swap files past a time limit (proposal: 30 days) are reported at startup and deleted. Swap files do not travel (ADR-0030, ADR-0038, ADR-0044) | Confirmed (ADR-0030, ADR-0044) |

### 3.2 Speed and memory (NFR-2xx)

The values were provisionally confirmed in ADR-0026 and confirmed unchanged after measurement at M1 (2026-12-17). A weekly CI benchmark (divan) detects and warns about large regressions, and whether the targets are met is judged on a local reference machine (09 §5).

Memory is kept as small as possible while meeting the speed targets (ADR-0039). Every cache kept for speed must have a limit. The "file size" used as the basis for memory is the size after conversion to UTF-8 (ADR-0032).

| ID | Requirement | Target | Status |
|---|---|---|---|
| NFR-201 | Startup | Within 100 ms for the TUI and 300 ms for the GUI | Confirmed (ADR-0026) |
| NFR-202 | From key press to display | Within 16 ms, even for a 100 MB file | Confirmed (ADR-0026) |
| NFR-203 | Opening large files | Show the first screen without waiting, even for 1 GB, and show progress for the rest of the load | Confirmed (ADR-0026) |
| NFR-204 | Memory | The TUI started with an empty document uses 20 MB or less. Right after opening a file, about 1.5 times the UTF-8 size plus 20 MB or less. Do not keep the original bytes or a copy of the whole text; keep undo as change sets. The estimate while editing is text × 1.5 + 20 MB + undo limit + cache limits. Review the limits with each version. Measure and review at M1. The syntax tree for highlighting is not included in this guideline and is counted separately (up to about 90 MB for documents up to 2 MB. ADR-0055). Simple highlighting for documents over 2 MB (v0.4.2) is included in this guideline (ADR-0058) | Confirmed (ADR-0039, ADR-0044, ADR-0055, ADR-0058) |
| NFR-205 | Very large files and long lines | Limits are 10 MB per file and 100,000 bytes per line (measure and review at M1). Beyond them, show a warning, reduce decorations, limit wrap calculation to the visible range, and lengthen the swap interval. From v0.2, also stop parsing and LSP | Confirmed (ADR-0033) |
| NFR-206 | Cache limits | Put limits on caches kept for speed (wrapping, regex engines, and so on), changeable in the settings. Undo discards the oldest history when it exceeds the count and byte limits (but keeps the last operation. ADR-0044). Return the memory of closed documents at once, so memory does not keep growing over long use | Confirmed (ADR-0039, ADR-0044) |

### 3.3 Security and privacy (NFR-3xx)

| ID | Requirement | Status |
|---|---|---|
| NFR-301 | No telemetry. All communication happens only when the user enables it | Confirmed |
| NFR-302 | Workspace trust: do not run LSP servers or external commands until the workspace is trusted | Proposed |
| NFR-303 | Use a linear-time regex engine by default, so malicious patterns cannot freeze the editor | Confirmed |
| NFR-304 | If grammars are fetched later, verify their signatures | Proposed |
| NFR-305 | Attach SHA256SUMS and a signature to the distributed files. Update only when the user checks with a command, and replace only after verifying the signature and hashes (v0.5. ADR-0070 revised "no automatic updates") | Confirmed (ADR-0070) |
| NFR-306 | Never send control characters (C0, C1, DEL) to the terminal as they are. Show control characters in the text in forms such as `^[` or `<U+001B>`, and check once more just before output, including file names and OS error messages. Bidirectional text control characters and zero-width characters are made visible by default (05 §4) | Confirmed (ADR-0031) |
| NFR-307 | Resolve external executables to absolute paths before starting them. In untrusted repositories, do not run Git configuration (hooks, fsmonitor, and so on). Do not interpret modelines (ADR-0040) | Confirmed (ADR-0040) |

### 3.4 Accessibility (NFR-4xx)

| ID | Requirement | Status |
|---|---|---|
| NFR-401 | Every operation can be done with the keyboard alone | Proposed |
| NFR-402 | The GUI supports screen readers (AccessKit). In the prototype, the text, the cursor's line and the selection could be read through the accessibility interface of the OS. Listening with real screen readers is done when building the paid version | Proposed |
| NFR-403 | Built-in themes have enough contrast (contrast ratio of 4.5 or more for text and syntax colors, 3 or more between the focus fill and its surroundings, 7 or more for the text of high-contrast themes. ADR-0059, ADR-0089). Meaning is not expressed by color alone; symbols and font styles show it too | Confirmed |

### 3.5 Settings (NFR-5xx)

| ID | Requirement | Status |
|---|---|---|
| NFR-501 | Settings are TOML. They have a version number (`version`), and old settings are migrated automatically. Keys and default values are in 06 §6.4. The editor writes them only for the first template and for migration (ADR-0046). When they are saved in evoeditor, they take effect at once (v0.6.9. ADR-0088, 06 §6.5) | Confirmed |
| NFR-502 | Unknown keys produce a warning and are ignored, and never prevent startup (the paid version's `pro.*` keys produce no warning in the free version. ADR-0040) | Proposed |
| NFR-503 | Settings location: `evoeditor-config\` next to the executable for the portable version (zip), and `%APPDATA%\evoeditor\` for the installed version (v0.6.28). Created at startup if missing. Swap files, save-in-progress markers, logs and caches are kept in the per-PC location (`%LOCALAPPDATA%\evoeditor\`) in either case, and do not travel. Settings files are written atomically. In places that cannot be created or written to, show a warning and run without saving settings (06 §6.1) | Confirmed (ADR-0038, ADR-0041, ADR-0110) |
| NFR-504 | Show the settings location in `--version` and the help | Confirmed (ADR-0041) |

## 4. Scope of each version

| Version | Scope | Status |
|---|---|---|
| v0.1 (first public version) | TUI for Windows. Open, edit, search, save, Japanese. FR-101, 102, 201, 202, 301–304, only the line-level diff of FR-502 (ADR-0046), NFR-1xx, NFR-2xx, NFR-303, NFR-306, NFR-501–504 (ADR-0020, ADR-0036, ADR-0038). Distributed only as the portable version (zip). The installed version is on hold (ADR-0041). UI languages are Japanese and English (ADR-0036). Missing pieces such as menus, key binding settings (`keymap.toml`), the line-level diff, search and replace rules and the startup order were confirmed in ADR-0046 | Confirmed |
| v0.2 | Layout of the editing screen: tabs and splits, soft wrap, visible whitespace, command palette, the rest of diff (side-by-side display, in-line diff, hunk operations), search ignoring full-width/half-width differences, file watching (ADR-0052). Assignment by requirement is in 08 §6 | Confirmed (ADR-0052) |
| v0.3 and later | v0.3 is syntax highlighting, the file tree and Linux support (scope confirmed. ADR-0054). v0.4 is features that work locally (workspace settings and trust, .gitignore, delete and move in the tree, drive list, project-wide search, editing inside the diff view, Git changed lines, status, stage and commit). v0.5 is features that connect outside (LSP, sign-in to GitHub, push and fetch) and multiple cursors (confirmed in ADR-0056). The version that supports macOS is undecided (OQ-07) | Proposed (08 §6) |
| First paid version | The GUI, with the same editing features as the free version | Proposed (the specification is being written. ADR-0115) |

## 5. Open questions

Those related to this document. The full list is in [03-decisions.md](03-decisions.md#open-questions).

None at present.

Decided: OQ-21 (how to split AI integration and external control, ADR-0102), OQ-07 (the version that supports macOS, ADR-0101), OQ-20 (settings locations, ADR-0054, ADR-0101), OQ-02 (v0.1 scope, ADR-0020), OQ-04 (line-breaking rules, ADR-0052), OQ-03 (speed targets, confirmed in ADR-0026).
