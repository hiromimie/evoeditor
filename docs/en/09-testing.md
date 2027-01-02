# 09. Testing

[English](09-testing.md) | [日本語](../09-testing.md)

> This is an English translation of the Japanese document [../09-testing.md](../09-testing.md). If the two differ, the Japanese version is correct (ADR-0073).

This document summarizes the kinds of tests, where they live and how CI is set up. The test policies scattered across the documents (04 §5.4, 05 §10, 06 §8) are brought together here.

Unless stated otherwise, everything is **Proposed**. Items decided in an ADR are marked "Confirmed" with the ADR as grounds. Values to be measured and reviewed with the M1 prototype are marked "(review at M1)".

## 1. Policy

| # | Policy |
|---|---|
| T1 | The core is a state machine without a loop, and time and measurement are passed in from outside (05 §2). So core tests use neither the OS nor a terminal and run deterministically. Most tests are placed here |
| T2 | Not breaking the user's files (NFR-1xx) is tested with the highest priority. Save and load tests grow with every feature added |
| T3 | Test input is written as a "sequence of input", and results are compared as view models. The same sequence can run through the TUI, GUI and headless frontend (05 B5) |
| T4 | When fixing a bug, first add a test that reproduces it |
| T5 | Do not add branches to the product code just for tests. Substitution is done through traits (evo-platform, the measurement trait) |

Files that tests create on the real file system are created under `EVO_TMP` (locally, `tmp\evoeditor\` at the same level as the project), or under the OS temporary folder if it is not set. They are deleted at the end of the test (ADR-0042).

## 2. Kinds of tests

| Kind | Target | Tool | Where |
|---|---|---|---|
| Unit tests | Functions in each crate | Standard `#[test]` | Inside each crate |
| Property tests | Composition and inversion of change sets, undo / redo, position conversion, encoding round trips | proptest | `tests/` of each crate |
| Random sequences of operations (v0.6.18. **Confirmed**, ADR-0098) | Keys, characters, pastes, the mouse, commands, screen sizes and job results are sent in random order, and it is checked that nothing crashes and that the selection is always at character boundaries inside the text. The reading of Windows terminal input gets randomly cut input sequences, and it is checked that it does not crash and does not keep piling up input | Random numbers with a fixed seed (the same sequence every time. The seed and the count can be changed with environment variables) | `tests/monkey.rs` of evo-core, `tests/vt_fuzz.rs` of evo-platform |
| Scenario tests | Input sequence → view model (including files containing control characters) | evo-testkit, insta (snapshots) | `tests/` of evo-core |
| Fault injection for saving | Failures in the save procedure by error code, and external changes (§2.3) | evo-testkit's fake `FileSystem` (injects failures per basic operation) | `tests/` of evo-app (the save procedure lives in evo-app. 04 §5, 06 §2) |
| Load tests | Loading in chunks, encoding detection, restrictions while loading (§2.4) | evo-testkit's fake `FileSystem` | `tests/` of evo-app (the load procedure is an evo-app job that combines evo-platform's chunked reading with evo-encoding's conversion. 06 §2) |
| Real file tests | Saving to NTFS, the actual error codes of `ReplaceFileW` and what changes on replacement (owner, file ID), share modes, long paths | The real file system | `tests/` of evo-platform (Windows CI) |
| fuzz | Encoding detection and conversion, chunked loading, sequences of editing operations, display of control characters, regex search, syntax highlighting | cargo-fuzz | `fuzz/` (outside the workspace) |
| Benchmarks | The speed targets in §5 | divan | `benches/` (generated data and results under `EVO_TMP`. ADR-0042) |
| Terminal tests | Run the executable in a pseudo console and check input, display, saving, recovery and locations (§6.2) | evo-platform's `Pty` (feature `pty`), vt100 | `bins/evoeditor/tests/terminal.rs` (Windows CI. ADR-0050) |
| Manual checks | The list in §6 | Checklist | `docs/manual-checks.md` (made before v0.1. Work logs are not put in the repository. ADR-0042) |

### 2.1 What property tests check

- Applying a change set `a` and then its inverse returns the original text.
- Applying the composition of two change sets gives the same result as applying them in order.
- After any sequence of edits, undoing everything returns the original text, and redoing everything returns the final text. The save position (the modified / unmodified indication) also matches (ADR-0023).
- Loading and saving without editing gives the same bytes as the original (including encoding, BOM, mixed line endings, and whether there is a final newline. 04 §4).
- Conversions of character positions (bytes, characters, graphemes, UTF-16) match on a round trip.
- Text and hashes loaded in chunks are the same as loading the whole at once, regardless of chunk size (including when characters are split at chunk boundaries and when the ISO-2022-JP state crosses chunks. ADR-0032).
- With small undo limits (count, bytes), any sequence of edits still undoes and redoes correctly with the remaining history, and what exceeds the limits is discarded from the oldest side. If the save position is discarded, the document never returns to "unmodified" afterwards (ADR-0039).
- Applying the reload change set (the minimal line-level diff) gives the reloaded text, and undo returns to the original. Positions on unchanged lines (selection, search results) do not move under mapping (ADR-0040).

### 2.2 Scenario tests

- Give evo-testkit's headless frontend key input, IME, paste, passage of time and job completion as a sequence.
- Compare view models as JSON snapshots (05 §10). Measurement uses fixed width.
- Always include Japanese scenarios: mixed full-width and half-width, combining characters, variation selectors, emoji, surrogate pairs, both settings of East Asian ambiguous width.
- Have snapshot tests of **files containing control characters** (confirmed, ADR-0031). Open files whose text contains C0 (ESC, NUL, BEL, and so on), C1, DEL, bidirectional text control characters (Trojan Source, CVE-2021-42574), zero-width characters, and OSC 52 or link control sequences, and check that the view model's strings contain no control characters and that they are shown with virtual text such as `<U+001B>` and the `ControlChar` decoration. Also check that control characters in file names, OS error messages and the search field do not appear in shell text. For evo-tui's check just before output (defense in depth), a unit test checks that no control characters reach the terminal output even for strings passed without the check.
- Check the operation specification of v0.1 (ADR-0036) with scenarios: opening a path that does not exist and creating it by saving, new files being UTF-8 without BOM and CRLF, line-ending rules (no line ending, the same count, line endings in pastes), "save / don't save / cancel" when exiting with unsaved documents, and not exiting if saving fails.

### 2.3 Fault injection for saving

**Confirmed** (ADR-0029). The details of 04 §5.4 and 06 §8.

The save procedure is placed in evo-app as an OS-independent procedure combining evo-platform's basic operations with evo-encoding's encoding (04 §5, 06 §2). The `FileSystem` trait is split into basic operations (creating a temporary file, writing, flushing, replacing, getting metadata; also copying, renaming, deleting and setting the length), and the fake file system can make each of these fail with a specified error code. Replacement failures are injected as the failure kinds that evo-platform maps from Win32 error codes. The correspondence with real Win32 error codes is checked by the real file tests on Windows CI.

#### Failures by error code

Each **row** of the table in 04 §5.3 becomes one test. Each test checks that the state of the original file, the temporary file and the backup (whether they exist, their paths, the hashes of their contents) and the message ID and arguments reported are as in the table.

| Injected failure | What is checked (summary) |
|---|---|
| Creating the temporary file | The original file is unchanged. Neither a temporary file nor a backup exists. Reports "the original file is unchanged" |
| Partway through writing (`ERROR_DISK_FULL`, `ERROR_HANDLE_DISK_FULL`) | Same as above. No temporary file remains |
| Flushing the temporary file | Same as above |
| Characters that cannot be represented when encoding | No temporary file remains. Returns the position (NFR-104) |
| Sharing violation (`ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`) | Retries a fixed number of times (the fake clock is advanced). If it still fails, the original file is unchanged and no temporary file remains |
| `ERROR_ACCESS_DENIED` | The original file is unchanged. Suggests save as |
| `ERROR_UNABLE_TO_REMOVE_REPLACED` | The original file is unchanged. No temporary file remains. No backup is created |
| `ERROR_UNABLE_TO_MOVE_REPLACEMENT` | Same as above (a backup name is always passed, so the original file does not disappear) |
| `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`, restoring succeeds | The original file is back at its original path. Reports "the original file was restored" (does not say "unchanged") |
| `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`, restoring also fails | The original file (under the backup name) and the temporary file both remain, neither deleted. Both paths are reported |
| `ERROR_FILE_NOT_FOUND` (the original is missing at replacement) | Not treated as overwritten. Treated as loss of the original file, and the user chooses |
| Flushing after replacement | The backup remains and its location is reported |
| Deleting the backup | The save is treated as successful, and the backup's location is reported |
| A failure not in the table | Re-examine the original path, the temporary file and the backup, and report the actual state. Never say "safe" |
| Each stage of the direct-write procedure (creating the backup, writing the marker, writing directly, setting the length, flushing, cleanup) | As in the second table of 04 §5.3. If creating the backup or writing the marker fails, do not proceed to the direct write |

- For the procedure that uses replacement, check from the fake file system's call record that `REPLACEFILE_WRITE_THROUGH` is not passed, and that the file is reopened and flushed after replacement.
- After a successful save, check that the comparison values (modification time, size, file ID, hash) have been taken again from the written file. Saving again right after is not misjudged as an external change.

#### Crashing during a direct write and restoring at the next start

**Confirmed** (ADR-0029).

1. After each stage of the direct-write procedure (04 §5.2), pretend the process crashed (stop further operations on the fake file system and throw away the core and the save procedure).
2. Restart with the same fake file system.
3. Check: if the "saving" marker remains, it is handled according to its content (cleaned up if writing had finished; if partway, the diff against the backup is shown). Choosing "Restore from backup" makes the original file the same bytes as before saving. If the crash happened before the marker was written, the original file is unchanged.
4. Check that the original file was not truncated first (even if the crash happens partway through writing, it is not shorter than the original).

#### External changes

**Confirmed** (ADR-0029). Cause an external change with the fake file system after opening, or between the stages of saving.

| External change | What is checked |
|---|---|
| Only the modification time changes | Do not overwrite; show the diff and let the user choose (NFR-106) |
| The size changes | Same as above |
| Time and size are the same, only the content changes (imitating FAT32's 2-second precision) | Detected by the hash |
| **The file ID changes** (imitating another editor's atomic save. Content and time may be the same) | Detected as an external change |
| **The original file disappears** (after opening, or just before replacement) | Treated as an external change, not as overwritten. The user chooses "create new / save as / cancel" |
| Changes just before replacement (after the temporary file is written) | Detected by the re-check just before replacement, and the file is not replaced |
| Changes between the re-check and the replacement (the remaining gap) | Detect that the moved-aside old version differs from the record, keep the old version without deleting it, and report its location |
| Nothing changes after a successful save | The next save is not judged as an external change (the comparison values were taken again) |

#### Swap, save order, leftovers, undo, settings

**Confirmed** (ADR-0044). Checked with a fake file system and a fake clock, fixing the order of threads.

| Situation | What is checked |
|---|---|
| Order of swap deletion | Delete only when the saved version is the same as or newer than the swap's version. Saving an old version does not delete it. The deletion request goes to the swap thread; the swap is never deleted while being written, and an old version is never written after deletion (the order is checked from the fake file system's call record) |
| Double start | Opening the same file in two processes shows a warning and makes the later one read-only. If the user says so explicitly, it can be edited. Swap files of living processes (matching process ID and creation time) are not offered for recovery; those of dead processes are |
| Recovering leftovers | Pretend a crash partway through the procedure leaving `.tmp` and `.bak`; at the next start they are found before reading settings and when opening the user's files, and the user can choose to restore them together with the "saving" marker |
| Swap of unnamed documents | Written under a random name. Save as deletes the old swap. If the new name matches a confidential pattern, the swap is deleted at once and not written again |
| Swap cannot be written | Reported in the status bar when it cannot be written. For an EFS original file, the swap is also created as an EFS file (checked with the fake file system's attributes) |
| The last undo entry | Even right after one paste larger than the count and byte limits, that entry remains and can be undone |
| Serializing saves | When two saves are requested in a row for the same document, the second waits until the first finishes. Even if editing continues during a save, the "saved point" (position in the undo history) is that of the saved version, and the modified state does not drift (step 10 of 04 §5.1) |
| Reloading and re-merging settings | Even if another process changes the settings just before they are written, that change is not lost. If replacement fails, the original remains and only the record remains |
| When hashes are taken | Only in the simulation of coarse-timestamp file systems and just before saving; not on `Focus`. In the simulation where file IDs are not reliable, IDs are not compared |

### 2.3.1 Tests for search and replace, startup and localization

**Confirmed** (ADR-0046).

| Situation | What is checked |
|---|---|
| Line-ending rules | In text with CR, LF, CRLF and a mix, `^` and `$` match at any line ending, and `.` does not match a line ending. Does not stop between CR and LF (04 §7) |
| Multiple lines and `\n` | Multi-line matches are found, and `\n` in a pattern matches any of CR, LF and CRLF |
| Replacement syntax | `$1`, `${name}` and `$$` expand correctly |
| Converting line endings in replacements | Line endings in the replacement string are converted to the document's line ending (CRLF, LF, CR). Also follows the rules in mixed documents (04 §8.5) |
| Wrap-around | Continues from the end to the beginning, and reports it in the status bar |
| Replace all | Undone with one undo. If the result's version number is old, it is discarded and reported (04 §7). Behavior when the limit on the number of matches is exceeded |
| Startup order | With a fake `Dirs` and the file system's call record, the order is as in 04 §8.2. `--version` and `--help` finish without creating folders. If a file in the arguments is the same as a recovery candidate, the user is asked first. Leftover `.tmp` and `.bak` are looked for before reading settings |
| Matching localization keys | The Japanese and English string IDs match exactly (CI's i18n-keys. §4). IDs missing in a language fall back to the English string |
| Settings keys | The 16 default values in 06 §6.4, warnings for unknown keys (except `pro.*`), falling back to the default for invalid values |
| Key bindings | `[[bind]]` in `keymap.toml`, the four contexts of `when`, and `command = ""` removing a default. The F1 help and menus are built from the registry (05 §3.5, §7.1.1) |
| diff | Two files, and a buffer against its saved content, are compared line by line, giving a read-only view with `DiffLine` decorations (04 §7.1) |

### 2.4 Load tests

**Confirmed** (ADR-0032, ADR-0033).

| Situation | What is checked |
|---|---|
| **Saving while loading** | Until loading and the round-trip check finish, no save, save as or swap request reaches the file system (checked from the fake file system's call record). The save command reports the reason |
| **The original file changes while loading** | While chunks are being read, change the size or modification time with the fake file system. Loading is cancelled and reloading is suggested. A cancelled document can neither be saved nor swapped |
| Chunk size | Make the chunk size small (a few bytes) and go through every case where a character is split at a boundary. The result is the same as loading the whole at once |
| Order of encoding detection | For inputs with a BOM, UTF-16 without BOM (LE and BE), UTF-8, ISO-2022-JP (also valid as UTF-8), and chardetng (Shift_JIS, short Shift_JIS, EUC-JP, and cases where a non-Japanese encoding is returned), the decision follows the order in 04 §4.2. A warning appears when confidence is low |
| Scenes with garbled text (v0.6.19, ADR-0099) | Files with Japanese only after 64 KB, at the edge of a chunk, or only as the last character, in UTF-8, Shift_JIS, EUC-JP and ISO-2022-JP. Short Japanese, a single kanji, half-width katakana, UTF-16 without BOM, UTF-8 with broken bytes, declarations in the file. Korean, Chinese, Russian, Thai and European text is not taken as Japanese. Editing and saving a file with user-defined or JIS X 0212 characters does not change other bytes. Reloading a file whose encoding changed, session restore, and the order of the choices in the question |
| Encodings in Git (v0.6.19, ADR-0099) | With real git: the diff of a Shift_JIS file that is not open, a file changed to UTF-8 along the way, unstaging UTF-16 with a BOM, messages in Shift_JIS and hook output |
| Characters that have two codes (v0.6.21, ADR-0103) | Every character with two codes in Shift_JIS and EUC-JP is read with either code, and editing and saving does not change other bytes. A file that mixes the codes opens read-only. The codes are kept when recovering from the swap and when staging in Git |
| Recording and playing (v0.6.21, ADR-0103) | Record random steps, play them from the same place, and get the same text, which one undo takes back (600 cases from random numbers with a fixed seed). Each case of stopping, pausing and interrupting long playback, copy and paste (`tests/macros.rs` of evo-core) |
| Leaving files out before searching (v0.6.22, ADR-0104) | With a mix of UTF-8, UTF-8 with BOM, UTF-16, Shift_JIS, EUC-JP, ISO-2022-JP and files that are not text, for various words and conditions, the results (places, counts, skipped files) are the same with and without leaving files out |
| The cursor after formatting (v0.6.22, ADR-0104) | In text where only spaces and line breaks changed, a cursor at any position stays next to the same character. When the content changed a lot, the placement is as before |
| Problems found in the full review (v0.6.23, ADR-0105) | Reproduce each case: recovering several documents in a row, changing the search conditions during project-wide replace, using `$1` at the end of a range, changing a name or a language, restarting a language server, adding a name with symbols to `.gitignore`, opening a repository through a link, and so on |
| Not cutting in the middle of a character (v0.6.24, ADR-0106) | In conflicted files with characters of 2 to 4 bytes placed 0 to 7 bytes from the start of lines, blocks are found and a side can be taken. Open a file whose Git status is in conflict, take a side, and type. In text where Japanese follows a character that cannot be saved, only that character is selected |
| Icon of the executable (v0.6.25, ADR-0107) | The Windows executable holds the image of every size in the ICO, and the list of them |
| Product information (v0.6.27, ADR-0109) | The free version's values (name, where to check for updates, public key, names of the credential and the environment variable) are as decided. When another product is passed, updates, sign-in and the name given to language servers all use its values |
| Startup procedure (v0.6.27, ADR-0109) | Without opening a terminal, the settings, the folder's settings, recovery, the previous tabs and the files in the arguments are applied in the order of 04 §8.2 |
| Entry-point crate (v0.7.0, ADR-0116) | Using only evo-api, assemble a screen with a measurement that is not a terminal (one column counted in pixels), open a file and receive what to draw, and receive the values of `pro.*` when the settings are reloaded |
| Startup arguments and the product name (v0.7.0, ADR-0116) | The texts of the free version are the same as in the previous version. When another product is passed, "evoeditor" remains in none of `--help`, `--version`, error texts, version information, settings templates and messages |
| Right click in the text (v0.7.0, ADR-0116) | Inside and outside the selection, another pane, a row of a list, a read-only document, while an input field is open. The items shown are as in the table of 05 §2.21 |
| Submenus (v0.7.1, ADR-0117) | Every menu item of the previous version exists. One list has at most 15 items, with no item twice. Every item can be reached with →, Enter, ←, Esc, the initials and the number arguments. Submenus fit on narrow terminals |
| Commands of the frontend (v0.7.1, ADR-0117) | A registered command is shown in its place in the menu, in the palette and in the key list. Choosing it with a key, the menu or the palette gives the effect once. `keymap.toml` can change and remove its key |
| Pressing inside a field (v0.7.1, ADR-0117) | With a text of Japanese and control characters, the cursor moves to the place pressed. Dragging, Shift, two clicks and three clicks select. Moving between the two fields of replace |
| Rewriting one setting (v0.7.2, ADR-0118) | The default, every choice and both ends of the range of every item can be read as settings. For every way of writing in the table of 06 §6.5.1, only that item changes. Comments, the kind of line ending and the BOM stay. When it cannot be written, the file does not change |
| Deciding it is not text | Files with a ratio of NUL in the first 64 KB on either side of the threshold, and files with UTF-16 patterns (judged as text), are split according to the conditions in 04 §4.3 |
| Invalid bytes in a later chunk | Detected by the round-trip check; the file is opened read-only and the first position is shown |
| Reopening vs. changing the save encoding | "Reopen with another encoding" rereads from the original bytes and confirms if there are unsaved edits. "Change the save encoding" does not change the text; only the bytes of the next save change (04 §4.5) |
| Files and lines over the limits | For files over 10 MB and lines over 100,000 bytes, a Notice appears once, decorations are reduced, and the swap interval is lengthened (04 §4.6. The limits are reviewed at M1) |

## 3. fuzz

- Targets: encoding detection, encoding and decoding (including the round-trip check); chunked loading (no panic for any bytes and any chunk size, and the same result regardless of chunk size, ADR-0032); display of control characters (opening any bytes produces no control characters in the view model, the shell text or evo-tui's terminal output, ADR-0031); sequences of editing operations (the core does not panic, and undo returns); regex search (does not freeze even with malicious patterns, NFR-303. fancy-regex is not included in v0.1. ADR-0013, ADR-0046). tree-sitter grammars (parse any bytes in the 16 languages and compute colors without panic. `syntax`. The caution in ADR-0018, ADR-0054). The lexer for simple highlighting (no panic in the 16 languages for any bytes and any sequence of edits. Added to `syntax`. v0.4.2, ADR-0058. In v0.6.17 the seven languages with simple highlighting only are added. ADR-0097).
- The core does not depend on the OS, so fuzzing runs on Linux (cargo-fuzz uses nightly and libFuzzer, which are hard to use on Windows).
- In CI, run briefly for each PR (about 1 minute per target) and longer once a week.
- Corpora and artifacts are kept outside the repository (locally under `EVO_TMP`, ADR-0042). Inputs that are found are minimized and then added to the repository's tests as reproductions, and run as normal tests too.
- `fuzz/` is placed outside the workspace and is not included in the distribution. The license of libfuzzer-sys is `(MIT OR Apache-2.0) AND NCSA`, and NCSA is not in the allow list (07 §3.1), so `fuzz/` is checked with a cargo-deny configuration separate from the main one, and only libfuzzer-sys is added to `exceptions`. The reason, that it is a development tool not distributed, is recorded in 03 (the procedure in 07 §3.1).

## 4. CI

**Confirmed** (ADR-0046). This section is the single authoritative description of CI. Descriptions of CI in other documents point to this section. It makes the setup of ADR-0009 concrete.

| Job | Environment | When | Content |
|---|---|---|---|
| fmt | Linux | Every push and PR | `cargo fmt --check` |
| clippy | Linux | Every push and PR | `cargo clippy -D warnings`. Includes the check for functions that must not be used (`clippy.toml`) (v0.6.11. ADR-0090). v0.6.12 adds `Path::strip_prefix` (ADR-0092) |
| test-windows | Windows (x86_64, MSVC) | Every push and PR | Build, all tests, real file tests |
| ~~check-linux~~ (up to v0.2) | Linux | Every push and PR | Only `cargo check` (to see that no Windows-only assumptions have crept in). Tests are not run on Linux |
| test-linux | Linux | Every push and PR (from v0.3; replaces check-linux) | Build, all tests, real file tests (ext4). Also checks the C build of tree-sitter (ADR-0054). From v0.5, installs rust-analyzer and tests diagnostics, go to definition and rename once each with a real language server (04 §11.4. Skipped in environments where it is not installed) |
| package-linux | Linux | Every push and PR (from v0.6.12) | Makes the deb and rpm from the static musl build, and tries installing, starting and removing them in containers of five distributions (06 §9.4, ADR-0091) |
| package-windows | Windows | Every push and PR (from v0.6.28) | Makes the installer from an executable built in the same way as the distribution, and tries installing, upgrading while evoeditor is running, refusing when an older version is running too, changing the choices, and removing. Also checks that other PATH entries and the settings do not change (06 §9.5, ADR-0110) |
| test-macos | macOS 15 and 26 (arm64) | Every push and PR (from v0.6.20) | clippy, all tests, tests with real files (APFS). The clipboard, trash and keychain tests run only when the environment variable `EVO_DESKTOP_TESTS` is set (so that they do not touch a local environment) (ADR-0101) |
| package-macos | macOS 15 (arm64) | Every push and PR (from v0.6.20) | Makes the same tar.gz as the distribution, extracts it, and checks the signature, the libraries used, the minimum macOS version, and that it starts (06 §9.3) |
| layers | Linux | Every push and PR | Check of layer dependencies (xtask reads `cargo metadata`. 02 §4) |
| platform-only | Linux | Every push and PR | Check that windows-sys and crossterm are not used outside evo-platform (ADR-0035) |
| crt-static | Windows | Every push and PR | Inspect the executable's DLL dependencies, and fail if it depends on VCRUNTIME (06 §7) |
| deny | Linux | Every push and PR | cargo-deny (07 §3.2). cargo-about can produce THIRD-PARTY-NOTICES. BSL-1.0 is in the allow list (07 §3.4) |
| build-paths | Windows, Linux, macOS | Every push and PR (from v0.6.30) | Runs inside package-windows, package-linux and package-macos, and inside the three release jobs. Fails if the release executable still has paths of the build location (06 §7, ADR-0113) |
| i18n-keys | Linux | Every push and PR | The string IDs in `locales/ja/*.ftl` and `locales/en/*.ftl` match exactly (02 §1.2, ADR-0046). The arguments of each string match between Japanese and English, and the code does not leave any out (v0.6.8. ADR-0087) |
| semver | Linux | Every PR (from after v0.1 is published) | cargo-semver-checks (ADR-0040). Compares evo-ui, evo-front, evo-theme and evo-i18n, of the crates that evo-api re-exports, with the newest release tag. To break compatibility, raise the minor number of the product (from v0.7.0. ADR-0115, ADR-0116. Proposed) |
| fuzz-short | Linux | Every PR | The short fuzz in §3 |
| fuzz-long | Linux | Once a week | The long fuzz in §3 |
| bench | Windows | Manually and once a week | The benchmarks in §5. Records the difference from the previous run |
| release | Windows | Tag `vX.Y.Z` (ADR-0037) | `+crt-static` build, zip (executable, empty `evoeditor-config\`, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES, README), installer (from v0.6.28, with the same checks as package-windows. 06 §9.5), SHA256SUMS. v0.1 is not code-signed (ADR-0051) |
| release-linux | Linux | Tag `vX.Y.Z` (from v0.3) | Static build for `x86_64-unknown-linux-musl`, tar.gz (06 §9.1), deb and rpm (from v0.6.12, with the same checks as package-linux. 06 §9.4). SHA256SUMS is combined into one with release (ADR-0054) |
| release-macos | macOS 15 (arm64) | Tag `vX.Y.Z` (from v0.6.20) | All tests, build for `aarch64-apple-darwin`, tar.gz (with the same checks as package-macos. 06 §9.3). SHA256SUMS is combined into one with release (ADR-0101) |

- For private repositories, GitHub Actions' free tier has a limit on minutes, and Windows jobs count as twice the minutes of Linux. Up to v0.1, test-windows is kept light, and heavy jobs (fuzz-long, bench) are run less often.
- The paid repository adds a nightly build against the tip of the public development branch, and the license boundary check (07 §3.2).

## 5. Benchmarks

The NFR-2xx targets (ADR-0026) are measured as follows. NFR-204 is replaced by the target in ADR-0039, and the NFR-205 limits are the values in ADR-0033. All values are reviewed at M1.

| Target | How it is measured |
|---|---|
| Startup (NFR-201) | Open an empty file and a 1 MB file, until **the first screen has been drawn** (including output to the terminal. Confirmed, ADR-0040). The time until the view model is produced is also recorded as a breakdown |
| Input to display (NFR-202) | Type one character in the middle of a 100 MB file, until the next view model is produced (core processing time. Output to the terminal is measured separately) |
| Large files (NFR-203) | For a 1 GB file, until the first screen appears |
| Very long lines (NFR-205) | Open **a 100 MB file on one line** (confirmed, ADR-0033) until the first screen appears, move to the middle of the line, and type one character in the middle of the line until display |
| Peak memory (NFR-204) | Peak memory use in each situation above. The target right after opening a file is about 1.5 times the UTF-8 size plus 20 MB or less (confirmed, ADR-0039. Review at M1). While editing continues, it stays within the estimate text × 1.5 + 20 MB + undo limit + cache limits. Review the limits with each version (ADR-0044) |
| Memory at startup | Memory use of the TUI **started with an empty document**. The target is 20 MB or less (confirmed, ADR-0039. Review at M1) |
| Syntax highlighting (04 §9.4) | For a 1 MB Rust file, until the first colors appear (parsing and colors for the visible range), and the time to parse and color for each one-character input in the middle. Both are done on a background thread, and input to display (NFR-202) does not wait for them. While waiting, the previous colors are shifted and used. Measured in a container on 2026-12-18 (release): first colors 227 ms, each input 30–45 ms (flat text with over 10,000 functions in a row; the time of tree-sitter's incremental parse itself), tree size about 45 MB (for 1 MB of text. This exceeds the NFR-204 guideline, so trees of documents not visible are discarded, highlighting is done only for documents up to 2 MB, and the tree is counted separately from the guideline. 04 §9.2, ADR-0055) |
| Folder, Git, project-wide search (v0.4.1, ADR-0057) | Open this repository itself as a folder, and measure the time and memory until the tree and the Git status (branch name) are all shown. Open a 1 MB Rust file until the first colors appear. Search for `fn` with project-wide search in this repository until it finishes. Measured in a container on 2026-12-18 (release): opening the folder 5.5 ms, peak 11.7 MB; first colors for 1 MB of Rust 167 ms, peak 53.9 MB (the syntax tree is counted separately. ADR-0055); project-wide search 30 ms, peak 14.8 MB. A scenario with LSP running is added in v0.5 |
| Simple highlighting (v0.4.2, ADR-0058) | For 10 MB Rust and JSON files, until the first colors appear (including building markers), the coloring time for each one-character input in the middle, and the memory growth. Guidelines (proposal): first colors within 100 ms, each input within 1 ms, memory growth within 1 MB. Markers are built by reading up to just before the range to color, so the time when moving to the middle is also measured. Compared with highlighting turned off (`-off`). Measured in a container on 2026-12-18 (release, about 9.5 MB): Rust first colors 41 ms, moving to the middle until colored 45 ms, each input 0.6 ms (0.4 ms when off), difference in peak memory 0.2 MB. JSON 45 ms, 23 ms, 0.9 ms (0.4 ms when off), difference 0.1 MB |
| v0.5 scenarios (v0.5.1, ADR-0072. **Confirmed**) | The folder and Git scenario opens the folder after trusting it (from v0.5, Git runs after trust. ADR-0069). If it does not finish in 30 seconds, it reports "failed". For a 1 MB file, one unchanged screen and one-character input to screen. In the same file, select all matches to make 10,000 cursors (04 §2.2), then one unchanged screen and one-character input to screen (NFR-202's 16 ms). Have a fake test language server produce many diagnostics (1,000), and type one character at the end of the document until screen. Measured in a container on 2026-12-20 (release, v0.5.0): 1 MB unchanged screen 0.9 ms, input 0.7 ms. 10,000 cursors unchanged screen 18.5 ms, input 75.8 ms. After the rework (v0.5.1): folder and Git 86 ms, 1 MB unchanged screen 0.6 ms and input 0.7 ms, 10,000 cursors unchanged screen 0.9 ms and input 8.0 ms, at the end of a document with 1,000 diagnostics unchanged screen 0.4 ms and input 0.4 ms. Memory unchanged |
| File operations and the tree (v0.6.11, ADR-0090. **Confirmed**) | One key and the screen in a tree of 10,000 rows, the screen with 10,000 Git changes, marking 1,000 items and pasting them, 1,000 watch notifications, and a search of a whole folder with more than 10,000 files. Measured in a container on 2026-12-22 (release, 4 CPUs, before → after the rework): one key in a tree of 10,000 rows 5.4 ms → 0.01 ms, its screen 2.5 ms → less than 0.01 ms, the screen with 10,000 changes 3.0 ms → 0.06 ms, marking 1,000 items 13.2 s → 0.02 s, accepting their paste 710 ms → 5 ms, jobs running at once 1,000 → 1, rereads for 1,000 notifications in a row 101 → 2, searching 12,016 files about 2.1 s → 0.6–0.8 s (peak memory grows from 31 MB to 60 MB, for the files read in parallel), searching this repository 43 ms → 14 ms. The time to open a folder (about 55 ms) does not change |
| Search, swap, tabs, opening by file name (v0.6.12, ADR-0092. **Confirmed**) | In a 100 MB file, the time to finish counting a word with 100,000 matches, and to move from the end of the document to the previous match. The peak memory while writing the swap of a 100 MB document. In "open by file name" for a folder of 50,000 files, one screen where nothing changes. One screen with 200 tabs (including files with the same name). Measured in a container on 2026-12-23 (release, 4 CPUs, before → after the rework): search 104 s → 0.07–0.10 s, to the previous match about 150 ms → 0.1 ms, peak while writing the swap 229 MB → 144 MB (the same as before writing), one screen of open by file name 6.9 ms → 0.9 ms, one screen with 200 tabs 24 ms → 0.7 ms |
| Completion (v0.6.13, ADR-0093. **Confirmed**) | With a fake language server that returns 10,000 candidates, type a name every 80 ms, and measure from the first character until the list appears. Target (proposal): by the second character (within 160 ms). Measured in a container on 2026-12-23 (release, 4 CPUs, before → after): 578 ms (fifth character, after typing stopped) → 76 ms (first character), peak memory 96 MB → 75 MB (including the fake language server) |
| Diffs, reloading, rewriting and headings in large documents (v0.6.18, ADR-0098. **Confirmed**) | Until the diff view of two 50 MB texts that differ in one line out of 1,000 appears. Reloading a 100 MB document to which one line was added outside. Turning a 100 MB text into upper case in one edit. In an 8 MB Markdown document with many headings: one screen with no change, folding all, and moving one line down after that. In a 100 MB text, from typing one character of a word that is not there until the screen. In a text where 100 MB is one line, until the markers inside the line are ready. Measured in a container on 2026-12-25 (musl release build as distributed, 4 CPUs, before → after the fixes): diff 13.3 s and a peak of 357 MB → 1.3 s and 221 MB (commit after it appeared 296 MB → 93 MB), reloading 2.4 s and 428 MB → 0.9 s and 342 MB, upper case 1.0 s and 868 MB → 0.9 s and 467 MB, one screen of Markdown 220 ms → 1.0 ms, folding all 631 ms → 32 ms, one line down 98 ms → 2.0 ms, a word that is not there 77 ms → 3.5 ms, markers in one line 4.0 s → 2.0 s. In the earlier scenes, typing with 10,000 cursors 15.2 ms → 10.7 ms, and the peak just after startup 9.2 MB → 8.0 MB. In the other scenes memory is the same or slightly lower, and time is within the variation between runs |
| Large screens and large selections (v0.6.31, ADR-0114. **Proposed**) | On a screen of 240 columns × 90 lines, for 1 MB of Rust and for wrapped long lines (about 3,000 characters each): one screen with no change, scrolling one line, and from typing one character until the screen. On the same screen, one screen while a menu, the palette or help stays open. With 8 MB all selected: indent, outdent, sort, upper case, and removing duplicate lines. Pasting 50 MB. Copying a whole 100 MB. Memory after opening and closing 1.9 MB of Rust. Measured in a container on 2026-12-31 (glibc release build, 4 CPUs, v0.6.30 → v0.6.31. Times vary by about a factor of two between runs): the Rust screen 2.3, 3.4 and 2.7 ms → 1.2, 0.9 and 0.8 ms, wrapping 7.8, 8.0 and 8.0 ms → 3.4, 2.9 and 3.8 ms, menu, palette and help 3.0, 3.3 and 3.8 ms → 1.1, 1.2 and 1.3 ms, line operations in order 79, 88, 161, 76 and 107 ms → 28, 28, 26, 67 and 19 ms, paste 188 ms and a peak of 216 MB → 162 ms and 117 MB, copy 113 ms and a peak of 338 MB → 35 ms and 228 MB, commit after closing 85 MB → 5 MB (an improvement only with glibc. With musl, as distributed, the allocator returns it by itself, to 7 MB) |
| Memory after long editing | Repeat a fixed sequence of operations (typing, paste, undo, search, replace all, save, closing and reopening documents) for a long time, and check that memory use does not keep growing and that the memory of closed documents is returned (confirmed, ADR-0039). Also see that the undo limits (04 §3) and cache limits are working |

- Large test files are not put in the repository; they are generated under `EVO_TMP` inside the benchmarks (mixed Japanese and ASCII, long lines, mixed line endings, 100 MB on one line. ADR-0042).
- For memory, record the peak working set and the commit size of the process. The allocator is the standard one (ADR-0039).
- Speed fluctuates in CI environments, so whether targets are met is judged on a local reference machine, and CI only warns about large regressions (for example 20% or more). Memory is treated the same way.

## 6. Manual checks

Before releasing v0.1, go through the list in `docs/manual-checks.md`. In addition to the locations in 06 §8, it includes the following.

- Locations: NTFS, FAT32 / exFAT (USB memory), network drives, WSL paths, OneDrive folders (cloud-only files), hard-linked files, read-only files.
- Environments: with antivirus software running, Windows 10 (ADR-0024, should just work).
- Distribution (confirmed, ADR-0041): check the list above with the portable version. Settings are written in `evoeditor-config\` next to the executable (created if missing), and swap files, save-in-progress markers and logs are written in `%LOCALAPPDATA%\evoeditor\`. `--version` and the help show the settings location.
- **When the portable version is placed somewhere that cannot be written to** (a read-only USB memory, under `C:\Program Files\`, and so on): a warning appears and the editor runs without saving settings. It does not silently switch to another location.
- Input: conversion with Microsoft IME and Google Japanese Input, pasting (including large pastes). A large paste arrives as one `Paste` event and is undone with one undo (ADR-0034).
- Abnormal exit: after force-killing the process, can it recover from the swap? If the same file is opened in two processes, does the later one become read-only? If a FAT32 / exFAT drive is pulled out during a save, are the leftover `.tmp` and `.bak` found at the next start (ADR-0044)? If the process is force-killed partway through a direct write on a network drive, can it be restored from the backup at the next start (ADR-0029)?
- Control characters: open a file containing ESC or bidirectional text control characters in Windows Terminal, and check that the display is not broken and the clipboard and title are not rewritten (ADR-0031).

### 6.1 What to check at the start of M1

- **Bracketed paste of crossterm on Windows** (confirmed, ADR-0034): enable bracketed paste in Windows Terminal and check on a real machine whether crossterm receives it as a `Paste` event. If it arrives as key input one character at a time, switch to an implementation (evo-platform's `Terminal`) that receives VT input with `ENABLE_VIRTUAL_TERMINAL_INPUT` and interprets it ourselves, including bracketed paste, and repeat the same check. Add the result to ADR-0034.
- Measuring the speed and memory targets (§5) (ADR-0026, ADR-0033, ADR-0039).
- Check the proposed detection ratios in 04 §4.2 and §4.3 (UTF-16 skew, ratio of NUL) with local files.

### 6.2 Checks that were automated (ADR-0050)

Of the items in `docs/manual-checks.md`, those that can be checked by sending input from the terminal side and looking at the screen and files were turned into tests in `bins/evoeditor/tests/terminal.rs`. Which items were automated is written on each item in manual-checks.md. Run them locally with `cargo test -p evoeditor --test terminal`. On Linux and macOS, the short tests in `terminal_unix` run the executable in a pseudo terminal (v0.6.20, ADR-0101).

## 7. Dependencies used in tests

| Use | Crate | License | Scope |
|---|---|---|---|
| Property tests | proptest | MIT OR Apache-2.0 | dev-dependencies |
| Snapshots | insta | Apache-2.0 | dev-dependencies |
| Benchmarks | divan | MIT OR Apache-2.0 | dev-dependencies |
| Building the terminal screen | vt100 | MIT | dev-dependencies (bins/evoeditor. ADR-0050) |
| fuzz | cargo-fuzz, libfuzzer-sys | cargo-fuzz is MIT OR Apache-2.0, libfuzzer-sys is (MIT OR Apache-2.0) AND NCSA | `fuzz/` only |

## 8. Open questions

No new open questions were added in this document. The speed targets were confirmed unchanged in ADR-0026 after measurement at M1.
