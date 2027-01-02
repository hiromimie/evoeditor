# 06. Platform (the Windows implementation)

[English](06-platform.md) | [日本語](../06-platform.md)

> This is an English translation of the Japanese document [../06-platform.md](../06-platform.md). If the two differ, the Japanese version is correct (ADR-0073).

All OS-dependent processing is confined to evo-platform, and other crates see only traits (ADR-0009). At first only Windows was implemented; Linux (v0.3) and macOS (v0.6.20) added implementations of the same traits later (§9).

Status legend: **Confirmed** / **Proposed** / **Not started**. Items in this document are **Proposed** unless stated otherwise.

## 1. Targets

| Item | Content |
|---|---|
| OS | Windows 11 (x86_64). Windows 10 reached end of support in October 2025, so it is treated as "should just work" (ADR-0024). From v0.3, x86_64 Linux (§9. Confirmed in ADR-0054). From v0.6.20, a trial version for macOS on Apple silicon (§9.3, ADR-0101) |
| Architecture | x86_64. aarch64 later |
| Terminal (TUI) | Windows Terminal only. The legacy console (conhost) is not supported; a warning is shown at startup recommending Windows Terminal (ADR-0025) |
| Toolchain | `x86_64-pc-windows-msvc`. The C runtime is linked statically, with no dependency on the VCRUNTIME DLL (§7) |

## 2. evo-platform traits

The traits and their Windows implementations live in evo-platform, and evo-app and evo-tui use only the traits. The core has no I/O, so it does not use these traits either (the core issues effects, and evo-app runs them through the traits). evo-testkit holds fake implementations (an in-memory file system, a clock advanced by hand, and so on) so that tests are deterministic.

| Trait | Role | Windows implementation |
|---|---|---|
| `FileSystem` | Holds only basic operations: open, read in chunks, create a temporary file, write, flush, replace, copy, rename, delete, set length, metadata (modification time, size, file ID, number of links, attributes), checking whether two paths are the same file, listing the items in a folder (v0.3. Name, whether it is a folder, whether it is a link, whether it exists only in the cloud. Looks only at attributes without opening the contents. 05 §2.7) | Calls the Win32 API directly with windows-sys (§3) |
| `Clipboard` | Reading and writing text | The Win32 clipboard API (§5) |
| `Terminal` | Terminal modes, input events, output | crossterm plus our own implementation of what is missing (§4). evo-tui draws and reads input through this trait |
| `Clock` | Current time, monotonic clock | Standard library |
| `ProcessSpawner` | Starting child processes such as LSP servers and an external git (made in v0.4.1, used from v0.5) | Standard library process spawning plus job objects (§6.3) |
| `Watcher` | Watching files for changes. Watches folders non-recursively and returns the path and kind (changed, removed, renamed, overflowed). Also answers whether a location cannot be watched (network drives, WSL's DrvFs, removable drives; judged with `GetDriveTypeW` and so on) | notify (v0.2. 04 §5.6. v0.1 checks on focus and before saving) |
| `SecretStore` | Storing GitHub tokens and the like | Windows Credential Manager (directly with windows-sys), Linux Secret Service (keyring-core), macOS keychain |
| `Dirs` | Returns locations split in two. The settings location (settings, key bindings, themes, the list of trusted workspaces; `evoeditor-config\` next to the executable for the portable version, `%APPDATA%\evoeditor\` for the installed version) and the per-PC location (swap files, save-in-progress markers, logs, caches; independent of the kind of installation). Only this trait decides locations, so that adding an installed version only needs a check for the kind of installation (ADR-0038, ADR-0041) | §6.1 |
| `Trash` | Sending to the recycle bin, and checking whether a location supports it (v0.4. 05 §2.7) | The trash crate (§6.7) |
| `Volumes` | List of drives and mounts, their kinds and labels (v0.4. 05 §2.7) | `GetLogicalDrives` and others (§6.7) |
| `Locale` | Default UI language | sys-locale |
| (functions) `os_version`, `terminal_name` | OS name and version, and terminal app name, for the version information (v0.6.6. 05 §2.11. ADR-0085, confirmed) | `RtlGetVersion` (not affected by compatibility settings) and environment variables. On Linux, `/etc/os-release` and `/proc/sys/kernel/osrelease` |
| `Listener` (tentative name) | Listens for external connections (named pipes, stdio). Used by the entry point for AI and external control (ADR-0043, ADR-0045) | Named pipes (with a DACL that only the user can use), standard input and output |

evo-platform is in layer 0 and cannot depend on evo-text or evo-encoding, so the save procedure (encoding, writing to a temporary file, flush, checking for external changes, replacing, the direct write and "saving" marker when replacing is not possible, taking comparison values again) is placed in evo-app as an OS-independent procedure combining `FileSystem`'s basic operations with evo-encoding's encoding (§3.3, ADR-0029, 02 §4). evo-platform holds only the basic operations. Since the procedure is not written per trait implementation, injecting failures per basic operation with the fake file system (evo-testkit) tests the same procedure as the real one. Atomic writes of the settings file and swap files use the same function, but with the version of the procedure that does not ask the user; if replacement fails, the original is kept and only a record is made (ADR-0030, ADR-0038, ADR-0044). Settings are reread just before writing, and changes are merged before writing (ADR-0044). There is one save job per document, and a second one waits (04 §5). evo-encoding has no I/O, so the load procedure (reading in chunks, conversion, round-trip check) is placed as an evo-app job combining `FileSystem`'s chunked reading with evo-encoding's conversion (ADR-0032).

The Win32 API is called with windows-sys (MIT OR Apache-2.0). Only evo-platform uses windows-sys and crossterm. `unsafe` is only in evo-platform, and every use has a `// SAFETY:` explanation.

## 3. Files

### 3.1 Paths

- To handle paths longer than 260 characters, they are converted internally to the `\\?\` form before calling APIs. They are displayed in the form the user entered.
- UNC paths (`\\server\share`) and WSL paths (`\\wsl$\...`, `\\wsl.localhost\...`) are accepted.
- Whether two paths are the same file is not decided by comparing strings, but by the volume serial number and file ID (`FileIdInfo` from `GetFileInformationByHandleEx`). This recognizes the same file across differences in case, short names (8.3), symbolic links and junctions.
- If the user tries to save with a reserved name such as `CON` or `NUL`, or a name ending in a dot or space, the editor stops before writing and reports it.

### 3.2 Reading

- When opening for reading, the share mode allows read, write and delete. This avoids making the file unusable by other apps.
- Reading is done in chunks (1–4 MB), and the whole original byte sequence is not kept. If the original file's size or modification time changes partway through reading, loading is cancelled and reloading is suggested (ADR-0032, 04 §4).
- Opening a cloud placeholder such as OneDrive starts a download. The file tree and project search (v0.2 and later) tell them apart by attributes without opening the contents, so they do not trigger downloads on their own.

### 3.3 Saving

The procedure follows [04-core-design.md](04-core-design.md) §5, and the handling of each error code (where and how the original file, temporary file and backup remain, and the messages reported to the user) follows the table in 04 §5.3. Points specific to Windows are shown below (ADR-0029).

| Situation | Handling |
|---|---|
| Normal | Create a temporary file in the same folder, `FlushFileBuffers`, then replace with `ReplaceFileW`. Attributes and ACLs are kept. Whether alternate data streams (such as Zone.Identifier, which shows a file came from the internet) are kept is checked on a real machine |
| Backup name | Always pass a backup name (`lpBackupFileName`) to `ReplaceFileW`, and delete the backup on success. Without one, a failure with `ERROR_UNABLE_TO_MOVE_REPLACEMENT` leaves the original file gone |
| Committing the write | Do not rely on `REPLACEFILE_WRITE_THROUGH` (Microsoft's documentation says it is "not supported"). After replacing, reopen the resulting file and `FlushFileBuffers` |
| Owner and file ID | Replacing changes the file's owner to the person who saved and also changes the file ID. This is accepted as specified, and the comparison values (including the file ID) are taken again after saving (NFR-106) |
| Checking for external changes | When opening, record the modification time, size, hash (xxh3) and file ID (`FileIdInfo`). Check once more through the handle just before replacing; if the moved-aside old version (the backup) differs from the record, report that an external change may have been overwritten and keep the old version without deleting it. FAT32 has a 2-second time precision, so do not rely on time alone. The hash is taken only when all other values are the same, when checking on coarse-timestamp file systems and just before saving (on any file system), and not when returning to the screen (Focus). On file systems whose file IDs are not reliable (network drives and the like), IDs are not compared (NFR-106, ADR-0044) |
| FAT and exFAT | Atomic replacement is not guaranteed. Temporary files (`.tmp`) and backups (`.bak`) left partway through the procedure are looked for before reading settings and when opening the user's files, and the user chooses whether to restore them together with the "saving" marker (04 §5.5, ADR-0044) |
| Has hard links | If `nNumberOfLinks` is 2 or more, do not replace; write directly ("Direct write" below, NFR-102) |
| Symbolic links, junctions | Get the real path with `GetFinalPathNameByHandleW` and write to the real file |
| Read-only attribute | Do not write; report it and let the user choose whether to remove the attribute and save |
| Sharing violation (antivirus software or a search indexer has the file open briefly) | Retry a few times at short intervals (about 1 second in total); if it still fails, report it. State accurately that the original file was not touched |
| `ReplaceFileW` fails on a network drive or WSL | Check the state of the original file for each error code (04 §5.3), and move to the direct-write procedure (NFR-102) |
| Direct write | Create a backup on the same volume, write the "saving" marker (target path, backup path, hash of the old version, hash of the content being written) to the per-PC location (§6.1), then write. Do not truncate the original file first; after writing, set the length with `SetEndOfFile`, flush, and then delete the marker and the backup. If the marker remains at the next start, show the diff against the backup and let the user choose whether to restore (NFR-102) |
| Not enough free space | Writing to the temporary file fails, so the original file is intact. Delete the temporary file and then report it |

A small gap remains between the check and the replacement. Changes another process writes in that gap may not be detected (ADR-0029).

## 4. Terminal (TUI)

### 4.1 Setting and restoring modes

- At startup, record the console's input and output modes and enable VT processing. Set the output code page to UTF-8 (65001).
- On exit, on panic, and when the console is closed, restore the recorded modes and code page. The restoring is held by a guard type so nothing is missed.

### 4.2 Input

- Key input is read with crossterm. It is kept behind the `Terminal` trait so that parts crossterm lacks can be replaced with our own implementation (ADR-0019).
- On Windows, crossterm reads input with the console API (`ReadConsoleInputW`), so it very likely does not support bracketed paste. Check on a real machine at the start of M1 (ADR-0034). If it cannot be used, the Windows implementation of `Terminal` receives VT input with `ENABLE_VIRTUAL_TERMINAL_INPUT` and interprets keys and bracketed paste itself.
- Ctrl+C: stop the console's default handling (terminating the process) and pass it to the core as a normal key.
- Ctrl+/ (v0.4.5. ADR-0062): in traditional VT input, 0x1F (the same as Ctrl+_) is read as Ctrl+/. In win32-input-mode, the virtual key `VK_OEM_2` (0xBF; the `/` key on US and JIS layouts) pressed with Ctrl is read as Ctrl+/ (the character becomes a control character, so it is derived from the virtual key).
- IME conversion is done by the terminal (Windows Terminal), and only committed text arrives as key input. The TUI cannot receive uncommitted text; the terminal shows it itself. The capability declaration in 05 §8 is "depends on the terminal", and for Windows Terminal it is "the terminal shows it". FR-304 is met by the terminal's display in the TUI, and by the editor showing it in place in the GUI.

### 4.3 Recognizing pastes

| Terminal | Method |
|---|---|
| Windows Terminal | Enable bracketed paste and receive it as a `Paste` event. If crossterm cannot receive it, interpret VT input ourselves (§4.2, ADR-0034) |
| Legacy console | Not supported (ADR-0025). No guess-based detection is built |

If a paste arrives as key input one character at a time, a 1 MB paste becomes about a million operations, and undo is split finely too. Receiving it as one `Paste` through bracketed paste is the assumption (ADR-0034).

Even when the contents of a paste arrive as they are, the line endings alone can arrive as win32-input-mode key sequences for Enter (press and release) (found on a real machine in v0.6.14). Between the start and end marks of a paste, key sequences are turned into the character of the press, and releases are discarded.

### 4.4 Output

| Item | Policy |
|---|---|
| Frequency | Process all queued input, then write only once per frame. Collect the cell differences from the previous frame into one buffer and send it to the terminal in one write (ADR-0035, ADR-0040) |
| SGR | Emit color and attribute settings only when they change from the previous cell, and only the attributes that changed |
| Flicker | Wrap frames in synchronized output (DEC mode 2026, `CSI ? 2026 h` to `CSI ? 2026 l`). Terminals that do not support it just ignore it, so it may always be sent (ADR-0040) |
| Checking control characters | Just before output, check every character; if any control character (C0, C1, DEL) remains, replace it before output. View model strings are promised to contain no control characters, but this check is done here too as defense in depth. File names, OS error messages, the search field and future LSP and Git messages go through the same path (NFR-306, ADR-0031) |
| Display rules | Control characters in the text, bidirectional text control characters, zero-width characters and tabs are shown following the rules in 05 §4 (ADR-0031) |

### 4.5 Other

- Changes in screen size are passed to the core as `Resize` events.
- Windows Terminal shows East Asian ambiguous-width characters as half-width, so the default is half-width, switchable in the settings (FR-303).
- **Symbols whose glyph takes two columns in the font** (v0.6.15. **Confirmed**, ADR-0095): terminals count ambiguous-width characters as one column, but their glyphs in Japanese fonts are often two columns wide and overlap the next character. The following symbols, used in Japanese text, are counted as two columns even when the setting is `"narrow"`: enclosed characters (①, ⑴, Ⓐ, ❶ and so on), Roman numerals (Ⅰ, ⅰ), ※, ℃, ℡, ♪, ♀, ♂, and shapes (■□▲△▼▽◆◇○◎●◯★☆). Box-drawing lines, arrows, №, Greek letters and so on stay one column. With a font in which these overlap too, use `"wide"`.
- A half-width voicing mark after half-width katakana counts as one more column ("ﾃﾞ" is two columns. v0.6.15. **Confirmed**). A terminal that draws the two glyphs over each other in the same column leaves one column of space after them.
- For characters whose width the terminal may count differently (the two above, ambiguous-width characters with `"wide"`, emoji variants and so on), two columns of spaces are drawn first, the character is drawn there, and the position of the next character is given again. Whether the terminal counts one column or two, what follows does not shift, and nothing from the previous screen remains.

## 5. Clipboard

- Read and write with `CF_UNICODETEXT`. Called directly with windows-sys to avoid adding dependencies.
- CRLF is customary for line endings in the clipboard, so convert to CRLF when writing, and convert to the document's line ending when pasting.
- When another app has the clipboard open, retry a few times at short intervals.
- When reading, check the size of the memory passed, and do not read outside it even if there is no terminating 0 (v0.6.12. **Confirmed**, ADR-0092).

## 6. Other OS features

### 6.1 Locations

On Windows, the portable version (zip) and, from v0.6.28, the installed version (an installer, §9.5) are released (ADR-0041, ADR-0110). Only the settings location and the location of the executable differ.

| Item | Location |
|---|---|
| Settings, key bindings, themes, list of trusted workspaces (settings location) | `evoeditor-config\` next to the executable for the portable version. `%APPDATA%\evoeditor\` for the installed version. The executable's path is obtained with `GetModuleFileNameW` |
| Swap files, save-in-progress markers, logs, caches, session (per-PC location) | `%LOCALAPPDATA%\evoeditor\` (does not travel). The session is `session.toml` (v0.4.6. 04 §8.7). Recent files are in `recent-files.toml` (v0.6.9. 04 §8.8). Local history is in `history\` (v0.4.8. ADR-0065. The folder is readable only by the user) |
| GitHub token | The OS credential store |
| Location of the executable | Wherever the zip is extracted for the portable version. `%LOCALAPPDATA%\Programs\evoeditor\` for the installed version |

| Item | Handling |
|---|---|
| When the folder does not exist | Create it at startup (the zip contains an empty `evoeditor-config\`) |
| Places that cannot be written to | In places where the folder cannot be created or written to (read-only media, under `C:\Program Files\`, and so on), show a warning and run with the default settings and whatever settings can be read. Settings are not saved. Do not silently switch to another location |
| Showing the location | Show the settings location in `--version` and the help (NFR-504) |
| How settings are written | The settings file is written atomically with the same procedure as saving (§3.3, ADR-0029). Keep the original file before migrating settings (ADR-0040) |
| What does not travel | Swap files and logs contain the text being edited and records of operations, so carrying them out on a USB memory would leak them, and they could not be recovered after pulling it out. The token is kept in the OS credential store so it does not leak when the folder is copied |
| Paid version | Uses `evoeditor-pro-config\`. The per-PC location is `%LOCALAPPDATA%\evoeditor-pro\` |
| Telling the portable and installed versions apart | It is the installed version if `package-type` is next to the executable and contains `setup`. Only the installer puts this file there. With the marker, it runs as the installed version even if `evoeditor-config\` is next to it (v0.6.28. **Confirmed**, ADR-0110) |
| Linux | §9.1 (confirmed in ADR-0054) |
| macOS | Same as Linux (§9.3. ADR-0101) |

### 6.2 Handling exit

- Receive notifications of console close, logoff and shutdown with `SetConsoleCtrlHandler`. Windows gives this handler only a few seconds, so do not create a new swap; only finish writing the copy of the text already handed to the swap thread. Do not go and read a possibly broken state (ADR-0030).
- The panic hook likewise only finishes writing the handed-over copy (04 §6).
- In both cases, do not overwrite the previous good swap; write under another name, then replace (ADR-0030).
- Long-running threads (swap, highlighting, the language server manager, watching) leave a record and continue with the next request even if handling one request panics (v0.6.12. **Confirmed**, ADR-0092). The panic hook closes the terminal only when the screen thread crashes. When the thread that reads input crashes, nothing can be operated any more, so the terminal is restored and the editor exits.
- Swap files are created as EFS-encrypted files (when the original file is EFS. ADR-0044). If they cannot be written, this is reported in the status bar. The swap name includes a per-process identifier (process ID and creation time), and swap files of living processes are excluded from the recovery candidates (04 §6).

### 6.3 Child processes

- External executables (LSP servers, git, and so on) are resolved to absolute paths before starting, so that an executable of the same name in the working folder is not picked up (NFR-307, ADR-0040).
- LSP servers and the like are started with `CreateProcessW` without showing a console window.
- Child processes are put in a job object so that they do not remain if the editor crashes. A child is started suspended and is resumed after it is in the job object (v0.6.30. ADR-0113). If it ran first, a grandchild born before that would stay outside.
- They are not started in untrusted workspaces (NFR-302). In untrusted repositories, Git configuration (hooks, fsmonitor, and so on) is not run (ADR-0040).

**Shape of the entry point** (**Proposed**. v0.4.1, ADR-0057). In v0.4.1 only tests use it, and the editor does not start child processes.

| Item | Content |
|---|---|
| What is passed | The absolute path of the executable, arguments, working folder, environment variables to add. Refuses if the path is not absolute |
| Finding by name | `find_program` searches, in order, only the absolute entries of PATH. It does not search the working folder. On Windows, the extensions in PATHEXT are tried in order |
| Input and output | Standard input, standard output and standard error are connected with pipes. Each can be taken out only once |
| Stopping | Dropping the child stops it. On Windows, the child is put in one job object (set to stop the processes inside when it is closed), so it does not remain if the editor crashes. On Linux, the child gets its own process group, and stopping stops the whole group (it may remain if the editor crashes) |
| Window | On Windows, no console window is shown |
| Tests | evo-testkit holds a fake (records the commands started and the input to the child, and returns predetermined output) |
| Trust check | Not done in the entry point. It is put in one place on the Core side that asks for the start (v0.5) |

#### 6.3.1 Running commands with the shell (v0.6.16)

**Confirmed** (ADR-0096). Used by tasks (04 §12) and passing through an external command (04 §2.6).

| Item | Windows | Linux |
|---|---|---|
| Shell | Passed with `/d /s /c` to `%SystemRoot%\System32\cmd.exe` (absolute path) | `/bin/sh -c` |
| Encoding | `chcp 65001` runs first and sets the console of the child to UTF-8, and then a second `cmd.exe` is started in that console to run the command (`cmd.exe` writes the output of `echo` and so on in the code page that was set when it started). Some tools still write in CP932, so the reading side detects the encoding | Left as the environment has it |
| Executables in the working folder | The environment variable `NoDefaultCurrentDirectoryInExePath` is set, so that a command given only by name is not looked for in the working folder (NFR-307). Those in the working folder are called with `.\` | Left to the rules of the shell (not looked for) |

- The text of the command is passed to the shell without rewriting. On Windows, the assembled line is passed as is so that quotes are not doubled (`raw_args`, added to `ProcessCommand`). The command is put in the environment variable `EVO_COMMAND` and passed by the first `cmd.exe` with delayed expansion (`!EVO_COMMAND!`), so symbols are never interpreted twice.
- When standard output and standard error are joined, the same pipe is connected to both (`merge_output`). The order does not change.
- Stopping stops the child and its descendants (§6.3). If a descendant keeps the pipe open after the shell has ended, reading stops after 0.5 seconds and the descendant is stopped too.

### 6.4 Settings file keys

**Confirmed** (ADR-0046). The settings file is `evoeditor-config\config.toml`, key bindings are in `keymap.toml` in the same folder (05 §3.5), tasks are in `tasks.toml` in the same folder (v0.6.16. 04 §12.1), and snippets are in `snippets.toml` in the same folder (v0.6.17. 04 §2.7).

| Key | Default | Description |
|---|---|---|
| `version` | 1 | Version of the settings file format. Used for migration when the format changes |
| `editor.eol_default` | `"crlf"` on Windows, `"lf"` elsewhere | Line ending of new documents (ADR-0022, ADR-0066. Up to v0.4.8, `"crlf"` on every OS) |
| `editor.tab_width` | 4 | Tab width (05 §4.4) |
| `editor.insert_spaces` | false | If true, the Tab key inserts spaces |
| `editor.auto_indent` | true | Keep the indentation on a new line (v0.6.8. 04 §2.1.1. ADR-0087. Confirmed) |
| `editor.detect_indent` | true | Decide tabs or spaces and the width of one level from the contents of the document (v0.6.8. 04 §2.1.1. Confirmed) |
| `editor.editorconfig` | true | Read the indentation items of `.editorconfig` (v0.6.8. §6.5. Confirmed) |
| `editor.trim_trailing_whitespace` | false | Remove spaces and tabs at the ends of lines on save (v0.6.9. 04 §2.1.2. ADR-0088. Confirmed) |
| `editor.insert_final_newline` | false | Add a line ending on save if the end does not have one (v0.6.9. 04 §2.1.2. Confirmed) |
| `editor.auto_close` | true | Typing a bracket or quote also inserts the closing one (v0.6.14. 04 §2.1.3. Confirmed) |
| `editor.format_on_save` | false | Format with the language server on save (v0.6.14. 04 §11.3.1. Confirmed) |
| `table.auto` | true | Show `.csv`, `.tsv` and `.tab` files as a table with aligned columns when opened (v0.6.15. 04 §2.5. ADR-0095. Confirmed) |
| `table.max_column_width` | 40 | The limit on the width of one table column (columns. 8 to 200). Cells beyond it stick out (v0.6.15. 04 §2.5. Confirmed) |
| `display.current_line` | true | Show the line with the cursor faintly (v0.6.9. 05 §2.13. Confirmed) |
| `display.match_brackets` | true | Show the bracket at the cursor and its partner (v0.6.9. 04 §2.1.2. Confirmed) |
| `display.highlight_word` | true | Tint other uses of the name at the cursor, in the visible part (v0.6.21. 04 §2.9. Confirmed) |
| `display.ambiguous_width` | `"narrow"` | Width of East Asian ambiguous-width characters (`"narrow"` or `"wide"`. §4.5, FR-303) |
| `display.show_bidi_controls` | true | Show bidirectional text control characters in the form `<U+202E>` (05 §4.4) |
| `display.show_zero_width` | true | Show standalone zero-width characters in the form `<U+200B>` (05 §4.4) |
| `undo.max_entries` | 10000 | Limit on the number of undo history entries (the last one is always kept. ADR-0044) |
| `undo.max_bytes` | `"64MB"` | Limit on the size of the undo history |
| `swap.delay_ms` | 2000 | Wait time after editing stops before writing the swap (milliseconds) |
| `swap.exclude` | `.env`, `*.pem`, `*.key`, `*.kdbx`, and so on | Patterns of files for which no swap is written (ADR-0030) |
| `swap.expire_days` | 30 | Swap files older than this many days are reported at startup and deleted |
| `swap.large_interval_s` | 30 | Interval for writing the swap for large documents (seconds) |
| `display.wrap` | false | Whether to wrap (v0.2. Can be toggled per view; this is the default for new views. ADR-0052) |
| `display.kinsoku` | true | Whether to keep line-breaking rules when wrapping (v0.2. Push-out only. ADR-0052) |
| `display.wrap_indent` | true | Whether to align the continued lines of a wrapped line with the indent of the original line (v0.6.22. 05 §4.5. Confirmed, ADR-0104) |
| `display.show_whitespace` | false | Whether to show spaces, full-width spaces and line endings (v0.2. FR-107. Default for new views. ADR-0053) |
| `files.auto_reload` | true | Reload without asking when a document with no unsaved changes is changed externally (v0.2. 04 §5.6. ADR-0053) |
| `cache.layout_screens` | 4 | Limit of the wrap cache (in screens. ADR-0039) |
| `cache.regex_bytes` | `"8MB"` | Limit of the regex engine cache (ADR-0039) |
| `ui.language` | `"auto"` | UI language (`"auto"` is the OS language, `"ja"`, `"en"`. ADR-0046) |
| `display.theme` | `"default"` | Theme name (v0.3. 05 §5.3. Confirmed in ADR-0054). There are ten built-in themes (05 §5.6). When chosen from the screen (Ctrl+K Y), only this item is rewritten (v0.6.10. ADR-0089) |
| `syntax.enabled` | true | Whether to do syntax highlighting (v0.3. 04 §9) |
| `tree.width` | 30 | Width of the file tree (columns. v0.3. 05 §2.7) |
| `tree.exclude` | `[".git"]` | Names not shown in the file tree (v0.3. 05 §2.7) |
| `tree.show_ignored` | true | Whether to show items matched by .gitignore dimmed in the tree (v0.4. 05 §2.7) |
| `tree.show_hidden` | true | Whether to show hidden files (names starting with `.` and items with the OS hidden attribute) in the tree (v0.6.5. 05 §2.7.1) |
| `tree.sort` | "name" | Default sort order of the tree: `name`, `kind` (extension), `modified`, `size`. Append `-desc` to reverse. An order changed with keys is kept in the session (v0.6.5. 05 §2.7.1) |
| `session.restore` | true | When started without files, restore the tabs and splits from the last exit. If false, the session is neither saved nor restored (v0.4.6. 04 §8.7. ADR-0063) |
| `session.recent_files` | 50 | Number of recent files to remember until the next start (0 to 500). 0 keeps nothing (v0.6.9. 04 §8.8. ADR-0088. Confirmed) |
| `display.show_unencodable` | true | Mark characters that cannot be represented in the save encoding (Shift_JIS and so on). Only visible lines are checked (v0.4.7. ADR-0064) |
| `history.enabled` | true | Before a save replaces a file, keep the previous file in `history\` in the per-PC location. Files over 10 MB and files matching `swap.exclude` are not kept (v0.4.8. ADR-0065) |
| `history.max_versions` | 20 | Number of versions kept per file |
| `history.max_total` | `"200MB"` | Total size of the local history. When exceeded, the oldest versions are deleted |
| `git.path` | `""` | Location of git (v0.5. If empty, search PATH. User settings only. ADR-0069) |
| `git.pull_divergent` | `"ask"` | How pull behaves when local and remote have diverged and git has no setting (`pull.rebase`, `pull.ff`). `"ask"`, `"merge"`, `"rebase"` (v0.6.0. 04 §10.7.2) |
| `git.blame_width` | 28 | Width of the blame column (columns, 8 to 80, not counting the one-column separator. v0.6.1. 05 §2.8.1) |
| `git.fetch_prune` | false | On fetch, also clean up local copies of branches deleted on the remote. Applies to both `git.fetch` and `git.fetch_all` (v0.6.2. 04 §10.7.8, ADR-0081) |
| `diff.ignore_whitespace` | false | Default for ignoring whitespace differences in diff views (v0.6.1. 04 §10.7.8). It was missing up to v0.6.22 and was added in v0.6.23. ADR-0105 |
| `lsp.<language>.command`, `lsp.<language>.args`, `lsp.<language>.enabled` | The built-in table (04 §11.1) | Language server commands (v0.5. User settings only. ADR-0068) |
| `lsp.<language>.initialization_options` | none | Initialization options passed to the language server (v0.5. Can also be written in workspace settings) |
| `lsp.auto_completion` | true | Whether to show completion while typing a name (v0.5. 04 §11.3) |
| `completion.words` | true | Offer the words in the documents as completion candidates in documents without a language server (v0.6.17. 04 §11.3.2. ADR-0097. Confirmed) |
| `completion.snippets` | true | Tell language servers that snippets can be used, and offer the user's own snippets as completion candidates. For language servers it takes effect after they are restarted (v0.6.17. 04 §2.7. Confirmed) |
| `lsp.signature_help` | true | Show the parameters of a function when `(` or `,` is typed (v0.6.14. 04 §11.3.1. Confirmed) |
| `update.check_on_start` | false | Whether to check for updates at startup (v0.5. At most once a day. §6.9. ADR-0070) |

- The file is written only for the first template, for an item changed from a screen (§6.5.1), and for format migration. toml_edit is used when keeping comments during migration. Writing follows "How settings are written" in §6.1.
- Rereading while running is in §6.5 (from v0.6.9. Before that, changes take effect after a restart).
- Unknown keys produce a warning and are ignored (NFR-502). However, `pro.*` keys belong to the paid version and produce no warning.
- The values of `pro.*` are put in `pro` of `Settings` without being interpreted, so that the caller (the paid version) can read them. When settings are reread, the new values are passed. The free version does not use them. `pro.*` written in a folder's settings (§6.5) is not passed, even for a trusted folder, so that a folder received from someone does not change how the program works (v0.6.27. **Proposed**, ADR-0109). The reloaded settings reach the caller through `App::follow_look`, together with the appearance (theme, character widths, display language) (v0.7.0. **Proposed**, ADR-0116).
- The product name in the explanations of the templates comes from the product information (v0.7.0. **Proposed**, ADR-0116).
- For keys with values of an invalid form, a warning is shown and the default value is used; the settings file is not rewritten.
- **Confirmed** (v0.5.1, ADR-0072). How keys are read (name, type, range of values, whether they can be written in workspace settings or per-language tables, whether trust is needed, whether they are user settings only) is collected in one table in evo-app. Reading, warnings and workspace handling are decided from that table. The table's content is as in the table above and §6.5, unchanged.

### 6.5 Layering of settings (v0.3)

**Confirmed** (ADR-0054). Settings are layered in the following order, and later ones win (ADR-0040). Layering is per key (tables are not replaced as a whole).

| Order | Layer | Location | Version made |
|---|---|---|---|
| 1 | Default | Embedded in the executable (the table in §6.4) | v0.1 |
| 2 | User | `config.toml` in the settings location (§6.1) | v0.1 |
| 3 | Workspace | `.evoeditor\config.toml` in the opened folder (05 §2.7) | v0.4 (together with trust) |
| 4 | Per language | `[language.<name>]` tables in the user and workspace settings | v0.3 |

- Language names are those in 04 §9.1 (`rust`, `python`, `markdown`, and so on). Only `editor.tab_width`, `editor.insert_spaces`, `editor.eol_default`, `editor.auto_indent`, `editor.detect_indent` (v0.6.8), `editor.trim_trailing_whitespace`, `editor.insert_final_newline` (v0.6.9), `editor.auto_close`, `editor.format_on_save` (v0.6.14), `display.wrap`, `display.kinsoku`, `display.wrap_indent` (v0.6.22) and `display.show_whitespace` can be written in per-language tables. Other keys produce a warning and are ignored.
- Per-language values apply to the views of that document. `display.*` are defaults for new views, and per-view toggles (05 §3.3) win.
- Workspace settings keys are split in two. Display and editing keys (`editor.*`, `display.*`) are used even without trust. Keys that run external commands (the future `lsp.*`, `git.*`, and so on) are ignored until the workspace is trusted (NFR-302). The list of trusted workspaces is kept in `trust.toml` in the settings location. Both are made in v0.4 (§6.6).
- **Rereading while running** (v0.6.9. **Confirmed**, ADR-0088): when `config.toml`, `keymap.toml`, a file under `themes\`, or `snippets.toml` (v0.6.17) in the settings location, or `.evoeditor\config.toml` or `.evoeditor\snippets.toml` of the open folder, is saved in evoeditor, it is reread and applied. When it is changed outside, `settings.reload` ("Reload Settings" in the palette) rereads it. File watching does not reread it.
  - When it cannot be read (written incorrectly), this is reported and the current settings stay. When only some values are invalid, a warning is shown and only those keys use the default, as at startup.
  - For wrapping and showing whitespace, only the open views that still have the value of the previous setting change to the new value. Views where it was switched do not change. For the width of the tree, hidden files, and the sort order, too, only the keys whose values changed are applied.
  - When a color scheme is chosen from the screen (05 §5.6), only `display.theme` is rewritten and it is applied as it is. Other settings are not reread (v0.6.10. **Confirmed**, ADR-0089).
  - The following keys do not change until a restart: `ui.language`, `git.path`, `[lsp.<language>]`, and `syntax.enabled`. When these keys are changed and saved, it is reported that a restart is needed. The limits of `undo.*` take effect from the next document opened.

```toml
[editor]
tab_width = 4

[language.rust]
editor.insert_spaces = true

[language.markdown]
display.wrap = true
```

**Indentation per document** (v0.6.8. ADR-0087. Confirmed). For indentation only, after the four layers above come detection from the contents of the document (04 §2.1.1) and then `.editorconfig`.

- `.editorconfig` is looked for from the document's folder upward, stopping at a file with `root = true`. Closer files win, and within one file later sections win. It is read when the path of the document is decided (opening, saving under a name). Changes made while running take effect when the document is opened again.
- The items used are `indent_style` (`tab`, `space`), `indent_size` (a number or `tab`), and `tab_width`. `unset` means not decided. Without `tab_width`, the number of `indent_size` is also used as the width of tabs. Numbers outside 1–16 and unreadable values are ignored.
- Section names accept `*`, `**`, `?`, `[chars]`, `[!chars]`, `{a,b}`, and `{1..9}`. A name without `/` matches file names at any depth.
- Up to 64 KB of each file and up to 64 levels upward are read. Files that cannot be read are treated as missing. It is read even in folders that are not trusted.

### 6.5.1 Rewriting one item (v0.7.2)

**Proposed** (ADR-0118). When a color scheme is chosen from the screen (05 §5.6), and when a frontend that has a settings screen changes an item, only that one item of the user's `config.toml` is rewritten. The folder settings and the per-language tables are not rewritten.

| How it is written now | How it is rewritten |
|---|---|
| The item is written | Only the value is replaced. A comment on the same line stays |
| Not written, but the section has a heading | Added on the line after the template's comment (`# tab_width = 4`) if there is one, otherwise on the line after the heading |
| Not written, but another item of the section is written without a heading (`editor.auto_close = false`) | Added on the next line in the same form |
| No such section | Added with the section at the end of the file |
| No file | Made from the template |

- To go back to the default, the line is removed. If the line has a comment, it is not removed; the whole line becomes a comment.
- Other lines, comments, the order, the kind of line ending and the BOM do not change. The result is read before it is written, to confirm that only that item changes. If that cannot be confirmed, nothing is written (for example, when adding an item to a one-line table `editor = { … }`).
- Nothing is written for a value that is not accepted, or to a file that is written incorrectly, is not UTF-8, or is open in a tab with unsaved changes. The reason is returned, and the screen reports it.
- After writing, the same rereading as in §6.5 is done at once. Except when a color scheme is chosen, that it was applied is not reported (the screen that changed it shows it). The notice for color schemes is unchanged.

### 6.6 Workspace trust (v0.4)

**Confirmed** (ADR-0056, NFR-302).

| Item | Content |
|---|---|
| Default | Opened folders are not trusted. The status bar shows "Restricted mode" |
| Switching | `workspace.trust`, `workspace.untrust` (05 §3.3). Only when a feature that needs trust is used for the first time, the editor asks whether to trust (yes, no, just this time) |
| Unit | The absolute path of a folder (case is compared according to the OS). Trusting a parent folder trusts everything under it. Network locations are treated the same |
| Location | `trust.toml` in the settings location. Written atomically (§6.1). Not written inside the workspace (so a repository cannot bring trust in with it) |
| Keys ignored without trust | Keys that run external commands (those of `lsp.*` and `git.*` that point to external executables). That they were ignored is reported once with a Notice |
| Where v0.4 uses it | v0.4 has no feature that needs trust. Only the mechanism, the screen and `trust.toml` are made; they are used by LSP and the external git in v0.5 |

Details decided during implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18):

- The "ask on first use" screen is made in v0.5, when features that need trust arrive. v0.4 has only `workspace.trust`, `workspace.untrust` and "Restricted mode" in the status bar.
- Workspace settings (`.evoeditor\config.toml`) are read only for the folder opened at startup. They are not reread if a folder is reopened while running (the same as "Settings are not reread while running" in §6.5).

Added in v0.5 (**Confirmed**. ADR-0068):

- **When the prompt is shown**: in an untrusted folder, when git is run for the first time (when a folder that is a Git repository is opened), or when a language server is started for the first time (when a document in a language that has a language server is opened from inside the open folder). First check that the executable of the language server is on the PC, and do not ask if it is not. This only checks and does not start it (v0.6.13, ADR-0093). When only one file is opened without a folder, ask when a language server command (such as completion) is used. Shown only once per folder per run. The screen is in 05 §2.10.
- **After choosing**: "Trust this folder" and "Trust the parent folder" are written to `trust.toml`. "Trust just this time" trusts only for that run (not written). "Don't trust" does not ask again during that run. Once trusted, the waiting git and language servers start at once.
- **Parent folder**: the folder one level up. The user's home folder and the top of a drive (`/` on Linux) are not offered (too broad).
- **Checked in one place**: the trust check before starting a child process is done in one function in the Core (06 §6.3, "put in one place on the Core side that asks for the start").
- **Folders opened from startup arguments**: the screen is shown first, then the user is asked. git and language servers are not run before asking.

Added in v0.6.16 (**Confirmed**. ADR-0096):

- **Tasks and external commands**: run only in trusted folders. The folder asked about is the opened folder, or else the folder of the current document, or else the folder where evoeditor was started. Because the user started the operation, it asks again even if "Do not trust" was chosen in the same session.
- Removing the trust stops the running task and external command.

What v0.6.11 adds (**Confirmed**. ADR-0090):

- **Merging writes**: when writing `trust.toml`, reread it just before writing, and apply only the folders added and removed this time. What another running evoeditor wrote stays. If the contents do not change, nothing is written. If the file is broken and cannot be read, it is not written, and this is reported. `bookmarks.toml` (05 §2.7.1) works the same way.
- **When it takes effect**: trust added or removed in another evoeditor takes effect from the next start (as before).

### 6.7 Recycle bin and drive list (v0.4)

**Confirmed** (ADR-0056). Placed in evo-platform.

| Feature | Windows | Linux |
|---|---|---|
| Sending to the recycle bin | The trash crate (shell API). Whether a location cannot use the recycle bin is judged with `GetDriveTypeW` before sending; if it cannot, the user is asked before deleting permanently | The trash crate (the FreeDesktop trash method; `.Trash-<uid>` on the same file system). If it cannot be sent, the user is asked before deleting permanently |
| Drive list | `GetLogicalDrives` and `GetDriveTypeW`. Labels are read with `GetVolumeInformationW` in a background job | `/`, `$HOME`, and the mounts under `/mnt` and `/media` in `/proc/self/mounts` |

Details decided during implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18):

- On Windows, the recycle bin uses windows-sys's `SHFileOperationW` (`FOF_ALLOWUNDO`) directly instead of the trash crate, because the trash crate's Windows version pulls in a Win32 crate separate from windows-sys (ADR-0035 aligns Win32 calls on windows-sys). Only items on fixed disks (`DRIVE_FIXED`) are sent; others are treated as "places without a recycle bin".
- On Linux, only items on the same file system as the home trash (`$XDG_DATA_HOME/Trash`) are sent to the trash. Others are treated as "places without a recycle bin".
- When reading labels, `SetThreadErrorMode` is used so the "Please insert a disk" window is not shown for empty drives.
- When moving to another volume and the source is in a place that cannot use the recycle bin, the source is deleted permanently after the copy is verified (the user is not asked, since the copy has been verified to match).

What v0.6.11 adds (**Confirmed**. ADR-0090):

- Copying large files (16 MB or more) reports progress and can be stopped partway. Windows uses `CopyFileExW`, and Linux copies 8 MB at a time. When stopped, the half-written file is removed.

What v0.6.12 adds (**Confirmed**. ADR-0092):

- Before sending, check whether the item fits in the Windows recycle bin. Look at the per-drive settings (`NukeOnDelete` and `MaxCapacity` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{GUID}`) and the size of what is sent. If the settings cannot be read, treat it as fitting.
- Something that does not fit is treated like a "place without a recycle bin", and the user is asked whether to delete it permanently. In case it would still be deleted, add `FOF_WANTNUKEWARNING` to the call that sends it (the OS shows a confirmation).

### 6.8 HTTP entry point (v0.5)

**Confirmed** (ADR-0071).

| Item | Content |
|---|---|
| Implementation | Built inside evo-platform with ureq (rustls, ring, rustls-platform-verifier). Other crates use only the entry-point trait, which is replaced by a fake in tests |
| Root certificates | The OS certificate store (closes OQ-18) |
| Proxy | Environment variables (`HTTPS_PROXY`, `NO_PROXY`) and the Windows system settings |
| What is sent | The User-Agent is `evoeditor/<version>`. No user information or telemetry is sent (NFR-301) |
| Time limits | 10 seconds to connect, 30 seconds for a response. For downloads, cut the connection if progress stops for 30 seconds |
| When communication happens | Only for commands the user chose (`app.check_update`, `github.sign_in`) and settings the user enabled (`update.check_on_start`) |

### 6.9 Checking for and installing updates (v0.5)

**Confirmed** (ADR-0070). The screens are in 05 §2.10.

The URL to check, the page listing the releases, the public key, and the product name from which the names of the distribution and the executable are made are passed by the executable at startup (v0.6.27. ADR-0109). The values below are those of the free version. Only a response in the same form as GitHub's Releases API is read.

- **Checking**: read `https://api.github.com/repos/hiromimie/evoeditor/releases/latest`. Drafts and pre-releases are not returned. Compare the tag's version (`vX.Y.Z`) with the current version by semver, and continue only if it is newer.
- **What is downloaded**: the distribution for that OS (on Windows `evoeditor-vX.Y.Z-x86_64-pc-windows-msvc.zip`, on Linux the `x86_64-unknown-linux-musl` tar.gz, on macOS the `aarch64-apple-darwin` tar.gz), `SHA256SUMS` and `SHA256SUMS.minisig`. They are downloaded to a temporary folder (`update\`) under the settings location, and deleted when done. Only a file whose name has the same version as the release is used. The size limit is 256 MB, and only https is used (v0.6.23. Confirmed, ADR-0105).
- **Verification**: verify `SHA256SUMS.minisig` with the public key embedded in the exe (minisign format), then compare the distribution's SHA256 with the line in `SHA256SUMS`. If either does not match, change nothing and report it. Releases without a signature are not installed.
- **Extraction**: extract only `evoeditor.exe` (`evoeditor` on Linux) and the accompanying files (LICENSE, README, THIRD-PARTY-NOTICES) from the distribution. Entries whose paths contain `..` or are absolute are refused. `evoeditor-config` is not touched.
- **Replacement (Windows)**: 1. Write the new exe to `evoeditor.exe.new` and close it. 2. Rename the current exe to `evoeditor.exe.old` (a running exe can be renamed). 3. Rename `evoeditor.exe.new` to `evoeditor.exe`. If step 3 fails, rename `.old` back to the original name. Accompanying files are written atomically (§6.1).
- **Replacement (Linux)**: write the new file in the same folder, give it the same execute permission as the original, then replace by renaming.
- **Cleanup**: at startup, delete `evoeditor.exe.old` and `.new` next to the exe (if they cannot be deleted, try again at the next start).
- **When writing is not possible**: if the exe's folder cannot be written to, refuse before downloading and show the URL of the release page.
- **When installed from a deb or rpm** (v0.6.12. **Confirmed**, ADR-0091): if `../share/evoeditor/package-type`, seen from the executable, says `deb` or `rpm`, nothing is downloaded or replaced (also when running as root, where writing is possible). Instead, show the new version, the release page and the command to install it. The command is `sudo apt install ./evoeditor_X.Y.Z-1_amd64.deb` for deb and `sudo dnf install ./evoeditor-X.Y.Z-1.x86_64.rpm` for rpm (`sudo zypper install …` if `/usr/bin/zypper` exists). Because it is pasted into a shell, the file name is made from the version numbers, not from the release response. `--update` does not ask y/N; it writes this to standard output and exits.
- **When installed with the Windows installer** (v0.6.28. **Confirmed**, ADR-0110): the screens and the checks are the same as for the zip. Instead of the zip, `evoeditor-vX.Y.Z-x86_64-pc-windows-msvc-setup.exe` is downloaded to `update\` in the per-PC location, its signature and hash are checked, and it is run without showing screens (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`). evoeditor waits until it ends, and treats it as a success if the exit code is 0 and the file of the running exe has become new. The downloaded file is deleted whether or not it succeeds. What the installer does is in §9.5.
- **Opening the release page**: only `https://` URLs are passed to the default browser, with `ShellExecuteW` on Windows and `xdg-open` on Linux (evo-platform's `open_url`). If it cannot be opened, the URL is shown in a notice.
- **Setting**: `update.check_on_start` (default false). When true, check in the background 5 seconds after startup, but not if 24 hours have not passed since the last check (the time is written in `update-checked` in the per-PC location). If there is a new version, only show "Update available (vX.Y.Z)" in the status bar.
- **From the terminal** (`evoeditor --update`): do the same procedure without opening the screen, and ask y/N whether to proceed. Write the result to standard output and return success or failure with the exit code.
- **Addition to the release procedure**: on the PC, sign `SHA256SUMS` with minisign (Ed25519 key; any version of minisign can verify it), add `SHA256SUMS.minisig` to the release, then publish (the secret key is kept only on the PC, protected by a password). The public key is published in evoeditor's source and in SECURITY.md.
- **Tests**: with a fake HTTP entry point and a temporary folder, test when there is no new version, when the hash or signature does not match, when replacement fails partway, and when the folder cannot be written to.

### 6.10 Where the GitHub token is kept (v0.5)

**Confirmed** (ADR-0071). The name of the credential, the name of the environment variable and the client ID are passed by the executable at startup (v0.6.27. ADR-0109). The values below are those of the free version.

- **Location**: the OS credential store. On Windows, Credential Manager (a generic credential named `evoeditor:github.com`, called directly with windows-sys). On Linux, Secret Service (keyring-core and zbus-secret-service-keyring-store; no C library for D-Bus). On macOS, the login keychain (security-framework. v0.6.20). The content is JSON with the login name and the token. `github.status` only reads this and does not communicate. If the store cannot be used, the token is not saved and is kept only for that run (this is reported). It is never written to a file (not even to `evoeditor-config\` of the portable version).
- **Device flow**: send the client ID and the `repo` scope to `https://github.com/login/device/code`, and poll `https://github.com/login/oauth/access_token` at the given interval. If it expires, stop and report it.
- **Client ID**: `Ov23liPN5jq7ipSRXhDa` (an OAuth app registered by hiromimie. The device flow does not use a client secret, so it may be written in the source). The page shown is the fixed `https://github.com/login/device`, not the URL in the response.
- **Passing it to git**: when signed in, add `-c credential.helper="!'<absolute path of evoeditor>' --git-credential"` to git's arguments for fetch and push (on Windows, use `/` as the path separator). The helper answers nothing for remotes other than github.com. The `-c` argument is tried after the credential mechanisms in git's configuration. When evoeditor is called with `--git-credential get`, it returns `username=x-access-token` and `password=<token>` only for github.com. `store` and `erase` do nothing. When the token could not be put in the credential store (and is kept only for the run), it is passed only to the fetch and push git processes through the environment variable `EVOEDITOR_GITHUB_TOKEN`, and the helper uses it first.
- **Network operations added in v0.6** (**Confirmed**, ADR-0075): pull, force push, fetching from all remotes, clone, and pushing and deleting tags also get the helper, the same as fetch and push (04 §10.7.1).
- **Sign-out**: `github.sign_out` deletes it from the credential store. For revoking the authorization on GitHub's side, the user is guided to GitHub's settings page.

## 7. Distribution

On Windows, the portable version (zip) and, from v0.6.28, the installed version are released (§9.5, ADR-0110). On Linux, the tar.gz and, from v0.6.12, deb and rpm packages are released (§9.1, §9.4, ADR-0091). For macOS, a trial version is released as tar.gz from v0.6.20 (§9.3, ADR-0101).

| Item | Content |
|---|---|
| Portable version | zip. The executable, an empty `evoeditor-config\`, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES, README |
| Installed version | From v0.6.28. A per-user install that does not require administrator rights, keeping settings on upgrade and uninstall (§9.5, ADR-0110) |
| C runtime | Linked statically with `+crt-static`. CI inspects the executable's DLL dependencies, and fails if VCRUNTIME is included (09 §4) |
| Build paths | Not left in the executable (from v0.6.30. ADR-0113). CI and the release build search for the paths of the user folder, the Cargo folder and the repository in UTF-8 and UTF-16, and fail if any is found (09 §4) |
| Icon | Embedded in the executable (v0.6.25. Confirmed, ADR-0107). The source is `bins/evoeditor/evoeditor.ico` |
| Verification | SHA256SUMS and its signature are attached to the distribution (NFR-305) |
| Code signing | Without an Authenticode signature, SmartScreen warns about the executable. Neither the executable nor the installer is signed (ADR-0051, ADR-0110). The warning and how to get past it are written in the README and on the download page |
| Version number | SemVer. Tags are `vX.Y.Z` (ADR-0037). Releases are per minor version, and re-releases with fixes raise the patch number by one (ADR-0047). The same version number is used in the distribution's file names |
| Package managers | The installer is registered with winget after v0.6.28 is published (ADR-0110). apt and dnf repositories and the like later |
| Updates | Only when the user checks with a command (`app.check_update`, `evoeditor --update`) (§6.9, ADR-0070). Checking at startup is off by default |

## 8. Tests

- With a fake file system, inject failures per basic operation of `FileSystem`. Replacement failures are injected per error code (04 §5.4, ADR-0029).
- Check that after crashing partway through a direct write, the next start can restore from the backup using the "saving" marker (09 §2.3, ADR-0029).
- Check the decision of the settings location (whether `evoeditor-config\` exists, places that cannot be written to) with a fake `Dirs` (ADR-0038).
- On Windows CI, run save tests against a real NTFS (the CI items are in 09 §4).
- Keep a list of manual checks: FAT32 / exFAT (USB memory), network drives, WSL paths, OneDrive folders, environments with antivirus software running.

## 9. Linux (v0.3) and macOS (v0.6.20)

**Confirmed** (ADR-0054, OQ-20). Linux has been supported since v0.3. A trial version for macOS is released from v0.6.20 (ADR-0101).

### 9.1 Linux targets and locations

| Item | Content |
|---|---|
| Target | x86_64 Linux. Statically linked with `x86_64-unknown-linux-musl` into a single executable that works on any distribution. aarch64 later |
| Distribution | tar.gz. The executable, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES, README. No empty `evoeditor-config/` (the default below is used). Included in SHA256SUMS |
| deb and rpm | From v0.6.12 (§9.4) |
| Settings location | If there is `evoeditor-config/` next to the executable, there (portable). Otherwise `$XDG_CONFIG_HOME/evoeditor/` (`~/.config/evoeditor/` if not set). Created if missing |
| Per-PC location | Swap files, save-in-progress markers and logs in `$XDG_STATE_HOME/evoeditor/` (`~/.local/state/evoeditor/` if not set). Caches in `$XDG_CACHE_HOME/evoeditor/` (`~/.cache/evoeditor/` if not set) |
| What decides locations | Only `Dirs`, as on Windows (§2) |
| Reason | On Linux, executables are usually placed in `~/.local/bin` or `/usr/local/bin`, where putting settings next to them is either not writable or unnatural |

### 9.2 Linux features

| Item | Content |
|---|---|
| Saving | Write to a temporary file in the same folder, fsync, replace with `rename`, and fsync the folder too. Carry over the original file's permissions and owner (where possible). Extended attributes are not carried over (proposal). For files with two or more links and in places where replacement is not possible, use the direct-write procedure (04 §5.2) |
| Symbolic links | Save the file the link points to. The link itself is not replaced |
| Swap | Folders are created with 0700 and files with 0600 (the equivalent of the Windows DACL. 04 §6) |
| Exit notifications | On SIGHUP and SIGTERM, only finish writing the handed-over copy (the same as §6.2). SIGINT does not arrive in raw mode (Ctrl+C is read as a key) |
| Child processes | Used from v0.5 (ADR-0056). With process groups, child processes are ended when the editor ends |
| Clipboard | With a display (X11, Wayland), read and write with arboard. Without a display (SSH and the like), write with OSC 52, and read through the terminal's paste (bracketed paste) and the editor's internal copy |
| File watching | notify (inotify). Network file systems such as NFS, SMB and sshfs are detected by the `statfs` type and not watched (04 §5.6) |
| Terminal | Input with crossterm. If the terminal supports it, enable the extension that sends keys distinctly (the kitty method) to distinguish Ctrl+Shift+letter and the like (05 §3.3). Always restore on exit. Input is waited for with poll (`use-dev-tty` of crossterm. v0.6.23, ADR-0105); the default way does not read a key that arrives together with a resize until the next key |
| Terminals checked | GNOME Terminal, Konsole, WezTerm, kitty, Alacritty, inside tmux, WSL inside Windows Terminal (manual-checks.md) |
| Character width | The same rules as on Windows (05 §4.4, §4.5). The default for ambiguous width is the same too |

Implementation details (decided in the v0.3 implementation. **Confirmed**, checked by the user on 2026-12-18):

- Saving: the temporary file is fsynced with `File::sync_all` (the same `flush` as Windows). Before replacing, copy the original file's owner (`fchown`; continue even if it fails) and permissions to the temporary file. The old version is kept with a hard link, or copied on file systems where links cannot be made. After `rename`, fsync the folder. Symbolic links are followed with `canonicalize` (the same as 04 §5.2). If the owner cannot be copied, only the group is (v0.6.23. Confirmed, ADR-0105).
- Permissions when saving (v0.6.12. **Confirmed**, ADR-0092): when replacing an existing file, the temporary file and the backup are created with 0600. The original file's owner and permissions are copied after the contents are written. Removing read-only adds only the owner's write permission (0444 becomes 0644, and nothing is opened up to other users).
- Kinds of errors (v0.6.12. **Confirmed**): the table of OS error numbers is used only on Windows. On Linux, the kind of error returned by Rust's standard library decides.
- Files the editor writes for itself (settings, the session, `.gitignore`, and so on. v0.6.12. **Confirmed**): when the destination is a link, keep the link and replace the file it points to.
- Special files (v0.6.12. **Confirmed**): attributes are checked with `stat` without opening the file. Anything that is not a regular file is not opened for reading (04 §8.3).
- Renames that must not replace anything (v0.6.18. **Confirmed**, ADR-0098): Linux uses `RENAME_NOREPLACE` of `renameat2`, so the OS refuses when something with the same name is already there. On kernels and file systems that do not support it, it is checked that nothing is there before renaming, as before.
- Swap files and save-in-progress markers: folders are created with 0700, and files are set to 0600 before writing (`FileSystem::make_private`; does nothing on Windows).
- Exit notifications: wait for SIGHUP and SIGTERM on a signal-hook thread; after finishing writing the handed-over copy, restore the terminal and exit with `128 + signal number`.
- Process identity (04 §6): the start time in `/proc/<pid>/stat` (clock ticks since boot) is used as the creation time. Memory figures (09 §5) are VmHWM (peak resident) and RssAnon (anonymous resident; the equivalent of commit on Windows) from `/proc/self/status`.
- Clipboard: arboard is created only when the environment variable `DISPLAY` or `WAYLAND_DISPLAY` is set. If writing fails, send with OSC 52. OSC 52 is base64-encoded up to 1 MB; beyond that, only the editor's internal copy is used. Line endings are aligned to LF (CRLF on Windows).
- File systems not watched: those whose `statfs` type is NFS, SMB, SMB2, CIFS, FUSE (sshfs and the like), 9P (WSL2's `/mnt/c` and the like), AFS, Ceph, Coda or NCP.
- Key extension: after entering the alternate screen, ask the terminal through crossterm whether it supports the extension; if so, push `CSI > 1 u` (DISAMBIGUATE_ESCAPE_CODES), and pop it with `CSI < 1 u` on exit. The alternate screen keeps its own stack, so even after an abnormal exit, leaving the alternate screen restores the state. The terminal is asked on another thread, so the first screen does not wait. Reading keys starts after the answer comes, or after it is clear that there is none (about 2 seconds in terminals that do not answer. Keys typed in the meantime are not lost. v0.6.18. **Confirmed**, ADR-0098).
- Distribution: the release-linux job builds for musl, runs `strip`, then makes the tar.gz. SHA256SUMS is combined into one with the Windows zip.

### 9.3 macOS (v0.6.20)

The target, making it a trial version, no Apple signing or notarization, the settings and per-PC location, how names are compared, and what saving keeps are **confirmed** (ADR-0101). The other rows describe how these are implemented.

What is not written here is the same as on Linux (§9.1, §9.2).

| Item | Content |
|---|---|
| Target | Macs with Apple silicon (arm64). macOS 14 or later. Intel Macs are not targeted |
| Distribution | `evoeditor-vX.Y.Z-aarch64-apple-darwin.tar.gz`. The contents are the same as the Linux tar.gz. Included in SHA256SUMS |
| Signing | No Apple signing or notarization. Apple silicon does not run executables without a signature, so only a signature without an identity (ad-hoc) is added |
| Libraries | Only those that come with macOS. Checked with `otool` when it is built |
| Settings and per-PC location | Same as Linux (`~/.config/evoeditor/`, `~/.local/state/evoeditor/`, `evoeditor-config/` next to the executable, the XDG environment variables) |
| How it is checked | The automated tests run on macOS 15 and 26 (09 §4). Checks by hand are in manual-checks.md §8 |

| Feature | Content |
|---|---|
| Saving | Before replacing, the extended attributes (such as Finder tags), ACL and creation time of the original are copied to the temporary file. If they cannot be copied, saving continues |
| Writing to the disk | `F_FULLFSYNC` is used. Where it is not available, such as SMB and exFAT, `fsync` is used |
| Renaming without replacing | `RENAME_EXCL` of `renamex_np` is used. When only the case or the way voiced marks are written changes, the file is renamed after checking that it is the same one |
| Comparing names | Upper and lower case are not distinguished. Names written with separated voiced marks and the like are compared in the combined form (NFC). Names on the disk are not rewritten. The same applies on volumes that distinguish case (two files that differ only in this way may be treated as the same) |
| Hidden files | Names that start with `.`, and files with the mark that hides them in Finder (`UF_HIDDEN`) |
| Files only in the cloud | Files whose content is not on the Mac, such as in iCloud Drive (`SF_DATALESS`), are treated like Windows placeholders (§3.2) and are not downloaded without being asked |
| Clipboard | arboard (NSPasteboard). Inside SSH, OSC 52 is used so that the content reaches the clipboard of the local terminal |
| Trash | Sent with the OS API (`NSFileManager`), because asking Finder shows a permission prompt. "Put Back" in Finder may not be available. Network and read-only volumes are treated as "no trash" |
| Drive list | `/`, `$HOME`, and the volumes under `/Volumes` that Finder shows |
| File watching | notify (FSEvents). Network and FUSE file systems are detected with `statfs` and not watched |
| Open, show in the file manager | `open` and `open -R`. `.app`, `.command`, `.pkg`, `.webloc` and others are also refused as executables |
| Credentials | The login keychain (§6.10) |
| Process identity | The start time from `proc_pidinfo` |
| Terminal input | When standard input is a pipe, keys are read from `/dev/tty`. kqueue on macOS cannot wait for `/dev/tty`, so select is used |
| git and language servers | When the command line tools are not installed, running `/usr/bin/git` and others makes the OS show an installation window. If they are not installed, they are treated as missing |
| Updates | `--update` downloads the tar.gz for Mac and replaces the executable (§6.9). What evoeditor downloads is not stopped by macOS |

### 9.4 deb and rpm (v0.6.12)

**Confirmed** (ADR-0091).

| Item | Content |
|---|---|
| File names | `evoeditor_X.Y.Z-1_amd64.deb`, `evoeditor-X.Y.Z-1.x86_64.rpm` |
| Executable | `/usr/bin/evoeditor`. The same as in the tar.gz (statically linked with musl and `strip`ped) |
| Marker | `/usr/share/evoeditor/package-type` (`deb` or `rpm`), to change how updates are handled (§6.9) |
| Documents | README.md and README.ja.md in `/usr/share/doc/evoeditor/`. The licenses and THIRD-PARTY-NOTICES are in the same folder for deb (the licenses combined into `copyright`), and in `/usr/share/licenses/evoeditor/` for rpm |
| Dependencies | None required. git is recommended |
| Processing on install and removal | None (no scripts are included). The user's settings, swap files and history are not deleted |
| Compression | xz (so that older Debian and the RHEL 8 family can open them) |
| How they are made | `.github/package/build.sh` makes both with nfpm and `nfpm.yaml`. The dates of the files inside are set to the commit date |
| How they are checked | `.github/package/check.sh` tries installing, starting and removing without a network, in containers of Debian, Ubuntu 22.04, Fedora, AlmaLinux 8 and openSUSE (09 §4) |
| Verification | Included in SHA256SUMS and verified with the minisign signature. There is no signature inside the packages |

### 9.5 Windows installer (v0.6.28)

**Confirmed** (ADR-0110).

| Item | Content |
|---|---|
| File name | `evoeditor-vX.Y.Z-x86_64-pc-windows-msvc-setup.exe` |
| Location | `%LOCALAPPDATA%\Programs\evoeditor\`. Installed per user, without administrator rights. The screens do not ask for the location (the argument `/DIR=` can change it) |
| Contents | The same executable as the zip, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES, README, and the marker `package-type` (containing `setup`). The empty `evoeditor-config\` is not included |
| Always added | "evoeditor" in the Start menu, and the entry in "Installed apps" in the Windows settings |
| Added by choice | Adding to the user's PATH (selected at first). "Open with evoeditor" in the right-click menu of files and folders (not selected at first; on Windows 11 it appears under "Show more options"). The next upgrade follows the previous choice |
| Language | Japanese or English, following the Windows display language |
| Upgrade | Does not close a running evoeditor. If the executable is in use, it is renamed to `evoeditor.exe.old` before the new one is installed, and deleted at the next start. If `.old` is in use too, nothing is changed and the installer stops with a message asking to close evoeditor (exit code 7). If it fails partway, the name is restored |
| Removal | Deletes the installed files, the Start menu entry, the right-click menu entries and the PATH entry. Other PATH entries are not changed. The settings (`%APPDATA%\evoeditor\`) and the per-PC location are kept. If evoeditor is running, it stops with a message asking to close it |
| How it is made | `.github/package/windows-setup.ps1` makes it with Inno Setup and `windows.iss`. A fixed version of Inno Setup is downloaded, and its SHA256 and publisher signature are checked |
| How it is checked | `.github/package/windows-check.ps1` tries installing, upgrading while running, refusing and removing on Windows in CI (09 §4) |
| Verification | Included in SHA256SUMS and verified with the minisign signature. It is not code-signed |

To move from the zip to the installed version, copy the contents of `evoeditor-config\` to `%APPDATA%\evoeditor\` to keep the same settings (the format is the same. ADR-0038).

## 10. Open questions

| Number | Subject |
|---|---|
| ~~OQ-15~~ | Code signing → confirmed in ADR-0051 (v0.1 is not signed). The installed version is not signed either (ADR-0110) |
| ~~OQ-19~~ | The tool for building an installer (ADR-0038) → Inno Setup (ADR-0110) |
| ~~OQ-20~~ | Settings location on Linux and macOS and how to handle the portable version (ADR-0038). Linux was confirmed in ADR-0054 (§9.1); macOS was confirmed in ADR-0101 (§9.3) |
