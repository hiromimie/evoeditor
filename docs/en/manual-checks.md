# List of manual checks

[English](manual-checks.md) | [日本語](../manual-checks.md)

> This is an English translation of the Japanese document [../manual-checks.md](../manual-checks.md). If the two differ, the Japanese version is correct (ADR-0073).

A list to go through on a real machine before releasing v0.1 (09 §6). Work logs of the results are not put in the repository (ADR-0042). The date and environment of the checks are written in the draft of the v0.1 release notes.

The base environment is Windows 11 and Windows Terminal, and the same items are run on Windows 10 as "should just work" (ADR-0024). Check by extracting the distributed zip (portable version).

**Automated items** (ADR-0050): items marked "Auto:" are checked every time by the test `bins/evoeditor/tests/terminal.rs`, which runs the executable on a pseudo console (ConPTY) (Windows CI and `cargo test -p evoeditor --test terminal`). The name in parentheses is the test name. Windows Terminal also goes through ConPTY internally, so the input reaching the app is close to a real machine. However, Windows Terminal's own rendering and things a person judges by looking are not checked, so go through them once on a real machine before a release.

**Manual items**: items marked "Manual:" are not automated because a person judges them by looking at the screen, or they need a real environment (media, network, other software). The reason is given.

## 1. Terminal and input (M1, ADR-0034)

- [x] Auto: on start, the editor switches to the alternate screen, and on exit the original screen and terminal modes are restored (`alternate_screen_and_restore`).
- [ ] Manual: starting in the legacy console (conhost) shows a warning (ADR-0025). Reason: needs a real conhost window. That no warning appears on the pseudo console is checked by the test at every start.
- [x] Auto: characters committed by the IME (a sequence of characters without keys, including emoji surrogate pairs) are entered and saved (`ime_committed_text_and_no_preedit_left`).
- [ ] Manual: convert and commit with Microsoft IME and Google Japanese Input. The uncommitted text does not remain in the text, and the conversion window appears at the cursor. Reason: the IME's uncommitted display and conversion window are drawn by Windows Terminal, outside the app.
- [x] Auto: a paste (bracketed paste) arrives as one `Paste` and is undone with one undo. CRLF is aligned to the document's line ending (`bracketed_paste_is_one_undo_and_crlf_aligns`). A 2 MB paste does not freeze and can be saved (`large_paste_does_not_hang`).
- [ ] Manual: in Windows Terminal, a right click in the text shows the list of operations (v0.7.0). Reason: whether the terminal uses the right button first can only be seen in a real terminal.
- [ ] Manual: paste with Ctrl+Shift+V and a right click while holding Shift. The confirmation window Windows Terminal shows for several MB. Reason: which key pastes and the confirmation window are Windows Terminal's settings and behavior.
- [x] Auto: Ctrl+V enters the contents of the OS clipboard, and Ctrl+C and Ctrl+X put text in the OS clipboard with CRLF (`os_clipboard_paste_copy_cut`. Skipped in CI where the clipboard cannot be used).
- [x] Auto: pressing and releasing the Alt key alone opens the menu, and F10 also opens it. Pressing Alt in combination does not open it (`alt_alone_and_f10_open_menu`).
- [x] Auto: Ctrl+H and Backspace are distinguished. Ctrl+Shift+S opens "Save as" (`ctrl_h_and_backspace_differ_and_save_as_opens`).
- [x] Auto: a mouse click moves the cursor, dragging selects, and the wheel scrolls (`mouse_click_drag_and_wheel`).
- [ ] Manual: in Windows Terminal, dragging while holding Alt makes a column selection (v0.6.14). Reason: whether the terminal takes mouse operations with Alt first can only be seen in a real terminal.
- [x] Auto: when standard input is a pipe (`type a.txt | evoeditor -`), its contents open and key input still arrives from the terminal (`piped_stdin_is_opened_and_keys_still_work`).
- [ ] Manual: in `cmd` in Windows Terminal, run `git log | evoeditor -`; key input, the IME and the mouse work as usual (v0.6.16). Reason: how a real terminal behaves when standard input is a pipe cannot be settled only by tests on the pseudo console.
- [ ] Manual: run `cargo build` as a task; no console window opens. When stopped partway, no `cargo` or `rustc` remains in Task Manager (v0.6.16). Reason: whether a window appears is judged by looking at the screen.
- [ ] Manual: the underline of the places to fill in is visible in Windows Terminal (v0.6.17). Reason: how an underline looks depends on the font and on how the terminal draws it.
- [ ] Manual: Shift+F9 starts and stops recording, and F9 plays it. If F9 does not arrive, Ctrl+K Shift+K and Ctrl+K Shift+G work (v0.6.21). Reason: whether F keys arrive depends on the keyboard and the terminal.
- [ ] Manual: the color that marks the same name can be told from the selection and does not get in the way of reading, in dark and light themes (v0.6.21). Reason: how colors look depends on the screen.
- [ ] Manual: turn wrapping on, open indented code and bullet lists, and see that continued lines line up, and that clicking and dragging on them selects the intended characters (v0.6.22). Reason: a person judges how easy it is to read.
- [x] Auto: when the terminal size changes, the screen is redrawn without breaking (`resize_redraws`).
- [ ] Manual: keep resizing the Windows Terminal window by its edge; there is no flicker or breakage. Reason: how it looks during fast continuous changes is judged by a person.
- [x] Auto: when returning from another window (focus), external changes are found and the file can be reloaded (`focus_detects_external_change`).
- [x] Auto: drawing is wrapped in synchronized output (DEC 2026) (`frames_use_synchronized_output`).
- [ ] Manual: no flicker when drawing. Reason: flicker is judged by appearance.

## 2. Display (ADR-0031)

- [x] Auto: opening a file containing ESC or bidirectional text control characters sends no sequences that rewrite the clipboard or title to the terminal; control characters are visible as symbols, and the screen is not erased (`control_characters_are_shown_as_symbols`).
- [ ] Manual: open the same file in Windows Terminal and see that the tab title and the clipboard do not change. Reason: what happens on the Windows Terminal side can only be seen in a real terminal.
- [x] Auto: on lines with wide characters, emoji and combining characters, the cursor position and the status bar columns do not drift (`cursor_stays_aligned_on_wide_and_combining`).
- [ ] Manual: with `display.ambiguous_width = "wide"`, ambiguous-width characters (○, ※, and so on) are drawn in two columns. Reason: the width of ambiguous-width characters is decided by the terminal's font and settings, and the pseudo console treats them as one column. The app's width calculation is checked by evo-text unit tests.
- [ ] Manual: the fold marks (`▸`, `▾`) and the `⋯` with the number of hidden lines are not cut off in the current font, and the columns do not shift (v0.6.14). Reason: the shape and width of symbols are decided by the font of the terminal.
- [ ] Manual: the characters after ①, ※ and "ﾃﾞ" are drawn without overlapping or shifting (v0.6.15). Reason: the width of the glyphs and how the terminal counts them are decided by the font and the terminal.
- [ ] Manual: in the table view of a CSV file, the vertical lines `│` are drawn without the columns shifting (v0.6.15). Check with `display.ambiguous_width` set to match the font of the terminal. Reason: the width of the line character is decided by the font and settings of the terminal.

## 3. File locations (06 §8, 09 §6)

- [x] Auto: saving, save as, and read-only files on NTFS (`ntfs_save_save_as_and_readonly`). Detecting external changes (`focus_detects_external_change`).
- [ ] Manual: saving works on FAT32 / exFAT (USB memory). Coarse timestamps do not falsely show a change. Reason: needs media in that format.
- [ ] Manual: saving works on a network drive. Changes are checked with the hash. Reason: needs an SMB share.
- [ ] Manual: a WSL path (`\\wsl$\...`) can be opened and saved. Reason: needs WSL.
- [ ] Manual: opening a OneDrive folder (cloud-only file) downloads it, and it can be saved. Reason: needs a OneDrive sign-in.
- [x] Auto: a hard-linked file is saved with the direct-write procedure, and the change is visible through the other link (`hard_link_is_written_in_place`).
- [x] Auto: a long path (over 260 characters) can be opened and saved (`long_path_open_and_save`).
- [ ] Manual: in an environment with antivirus software running, save retries work. Reason: needs a situation where other software has the file open. The retry procedure itself is checked by the fault-injection tests (09 §2.3).
- [x] Auto: a file downloaded from the internet (Zone.Identifier) keeps that mark after saving (`zone_identifier_survives_save`).
- [ ] Manual: in Windows Terminal, Ctrl+C and Ctrl+V in the tree copy a file (v0.6.11). Reason: the terminal taking Ctrl+V and turning it into a paste can only be seen in a real terminal.
- [ ] Manual: copy a large folder and a file of several GB in the tree, and the status bar shows the progress. After stopping with Ctrl+K Q, no half-written file or folder is left (v0.6.11). Reason: the progress of `CopyFileExW` and the cleanup when stopped can only be seen on a real disk.
- [ ] Manual: stopping a move to another drive partway keeps the source file (v0.6.11). Reason: needs a second drive.
- [ ] Manual: make the maximum size of the recycle bin small (in its properties), then delete a file larger than that in the tree, and the editor asks whether to delete it permanently because it does not fit. A small file goes to the recycle bin without asking. It also asks on a drive set to "Don't move files to the Recycle Bin" (v0.6.12). Reason: it changes the recycle bin settings, so it is not automated.
- [ ] Manual: a writable file inside a folder that denies writing can be saved. No `.tmp` or `.bak` is left (v0.6.12). Reason: there are many combinations of Windows permissions, and the common ones are checked on the real thing.

## 4. Distribution (ADR-0041, ADR-0110)

- [x] Auto: `evoeditor-config\` is created next to the executable, and swap files and logs (`--log`) are written in `%LOCALAPPDATA%\evoeditor\`. The F1 help shows the settings location (`config_and_local_folders_are_used`).
- [x] Auto: `--version` and `--help` show the settings location and do not create the per-PC location (`version_and_help_show_config_path`).
- [x] Auto: when placed somewhere that cannot be written to, a warning appears, the editor runs without saving settings, and it does not silently switch to another location (`unwritable_location_warns_and_does_not_move`. Checked by denying writes to the folder with an ACL).
- [ ] Manual: placed on a read-only USB memory and under `C:\Program Files\`, the same warning appears. Reason: needs real media and administrator rights.
- [ ] Manual: the distributed zip can be extracted and started. The SmartScreen warning that appears because it is not signed, and how to get past it, match the README (ADR-0051). Reason: SmartScreen appears only for files downloaded from the internet.
- [x] Auto: installing with the installer, upgrading while evoeditor is running, and removing work, and the settings and other PATH entries do not change (`package-windows` in CI. v0.6.28).
- [x] Auto: with the installer's marker, the settings location is `%APPDATA%\evoeditor\` (`setup_install_uses_appdata`. v0.6.28).
- [ ] Manual: run an installer downloaded with a browser, and look at the warning, the Japanese on the screens, starting from the Start menu, `evoeditor` in a newly opened terminal, "Open with evoeditor" in the right-click menu, and removing from the Windows settings (v0.6.28). Reason: the warning, the look of the screens and what Explorer shows can only be judged by a person.
- [ ] Manual: from a version installed with the installer, `evoeditor --update` moves to the next version, and the version shown in the Windows settings becomes new too (when v0.6.29 is released). Reason: needs the next published version.

## 5. Abnormal exit and recovery (ADR-0029, ADR-0030, ADR-0044)

- [x] Auto: force-kill the process while editing, and recover from the swap at the next start (`killed_process_is_recovered_from_swap`).
- [x] Auto: when the same file is opened in two processes, the later one becomes read-only (`second_process_opens_read_only`).
- [x] Auto: when the window is closed (closing the pseudo console), the handed-over swap finishes writing and can be recovered at the next start (`closing_the_window_finishes_the_swap`).
- [ ] Manual: close with the × on a Windows Terminal tab and recover the same way. Reason: the order in which Windows Terminal sends the close notification can only be seen in a real terminal.
- [x] Auto: `.tmp` and `.bak` left partway through a save are found and reported when that file is opened (`leftover_side_files_are_found_on_open`).
- [ ] Manual: pull out a FAT32 / exFAT drive partway through a save, and they are found the same way. Reason: needs physically pulling out the media.
- [ ] Manual: force-kill partway through a direct write on a network drive, and restore from the backup at the next start. Reason: needs an SMB share. The restore procedure is checked by the fault-injection tests.

## 6. Encodings

- [x] Auto: reading Shift_JIS, EUC-JP, UTF-16 (with or without BOM) and UTF-8 (with or without BOM) and writing without changes gives the same bytes (property tests in `tests/robustness.rs` and fuzz).
- [x] Auto: opening an ISO-2022-JP file, editing it, undoing and saving gives the same bytes (`iso_2022_jp_roundtrips`).
- [x] Auto: `--encoding shift_jis` opens without detection and saves in the same encoding (`encoding_option_skips_detection`).
- [x] Auto: when detection is uncertain (few non-ASCII characters), this is reported in the status bar and a notice (`low_confidence_is_reported`).
- [x] Auto: text is not garbled when Japanese appears only near the end of the file, is short, is partly broken, or when the encoding changed after opening (`tests/save_load.rs` and `tests/git_encoding.rs` in evo-app, `tests/encodings.rs` in evo-core. v0.6.19).
- [ ] Manual: open Shift_JIS and EUC-JP files made with other editors and spreadsheet programs, and files with user-defined characters, and check that they read correctly and that the original program can still read them after editing and saving. Reason: tests cannot reproduce all the habits of files in real use (v0.6.19).
- [ ] Manual: open a Shift_JIS CSV file used in everyday work with "髙" or "﨑" in names, edit and save it, and open it in the original program (v0.6.21). Reason: which code is used depends on the program that made the file.

## 7. Linux (v0.3, 06 §9, ADR-0054)

Check by extracting the distributed tar.gz. Terminals: GNOME Terminal, Konsole, WezTerm, kitty, Alacritty, inside tmux, and WSL inside Windows Terminal.

- [x] Auto: settings are created in `$XDG_CONFIG_HOME/evoeditor/`, swap files and markers in `$XDG_STATE_HOME/evoeditor/`; folders are 0700 and swap files 0600 (evo-platform and evo-app tests).
- [x] Auto: process identity uses the start time from `/proc/<pid>/stat`; if the start time differs, the process is judged not running even with the same number (`identity_uses_start_time`).
- [x] Auto: the deb and rpm install in containers of Debian, Ubuntu, Fedora, AlmaLinux and openSUSE, start, and leave nothing behind after removal (CI's package-linux. v0.6.12).
- [ ] Manual: if `evoeditor-config/` is created next to the executable, it is used for settings (portable). Reason: the executable's location is hard to check except by extracting the distribution.
- [ ] Manual: closing the terminal window (SIGHUP) and `kill` (SIGTERM) finish writing the handed-over swap, and it can be recovered at the next start. The terminal display is restored too. Reason: each terminal closes differently.
- [ ] Manual: in an environment with a display (X11, Wayland), copy and paste work with other apps. Reason: needs a desktop.
- [ ] Manual: inside SSH (no display), copied content goes into the local terminal's clipboard through OSC 52 (WezTerm, kitty, Windows Terminal, and so on). Inside tmux, `set -g set-clipboard on` is needed. Reason: each terminal handles OSC 52 differently.
- [ ] Manual: in kitty and WezTerm, Ctrl+Shift+P opens the command palette (the extension that sends keys distinctly). Keys work normally in the shell afterwards. Reason: needs support for the terminal extension.
- [ ] Manual: saving files with permission 0600 or owned by another user (when opened with sudo) does not change the permissions or the owner. Opening and saving a symbolic link rewrites the link target and leaves the link as is. Reason: changing the owner needs root.
- [ ] Manual: files on NFS or sshfs are not watched, and are checked when returning to the screen and just before saving. Reason: needs a network share.
- [ ] Manual: the README correctly explains that Ctrl+B is taken by tmux inside tmux.

## 8. macOS (v0.6.20, 06 §9.3, ADR-0101)

Extract the distributed tar.gz and check it. Terminals: Terminal, iTerm2, WezTerm, kitty, Ghostty. **Nothing has been checked on a real Mac yet** (trial version).

- [x] Auto: all tests run on macOS 15 and 26 (CI's test-macos).
- [x] Auto: typing Japanese and saving, opening from standard input and operating with keys, and recovering after the terminal is closed or the process is killed (`terminal_unix`).
- [x] Auto: exchanging data with the OS clipboard, trash and keychain (the `mac` tests of evo-platform).
- [x] Auto: saving keeps the extended attributes and the creation time (`replace_keeps_attributes_and_the_created_time`).
- [ ] Manual: a tar.gz downloaded with a browser can be extracted and started as the README says. Reason: the mark that makes macOS stop it is added only when it is downloaded with a browser or similar.
- [ ] Manual: text can be converted and entered with the standard Japanese input and Google Japanese Input. The text being converted appears in the right place. Reason: conversion happens in the terminal and OS screens.
- [ ] Manual: colors, box-drawing lines and the width of full-width characters are correct in Terminal. The key after Ctrl+K, Fn+F1 to F12, and Ctrl+D arrive. Reason: differs per terminal.
- [ ] Manual: a folder made in Finder with "ガ" or "パ" in its name appears correctly in the tree, is found with Ctrl+P, and shows Git marks. Reason: to check the names that Finder really gives.
- [ ] Manual: Ctrl+K E in the tree opens Finder with that item selected. Items deleted in the tree appear in the Trash of Finder. Reason: needs the Finder screen.
- [ ] Manual: after signing in to GitHub and updating evoeditor, fetch and push still work. If the keychain asks for permission, choose "Always Allow". Reason: needs the keychain of a real user.
- [ ] Manual: files in iCloud Drive that are not on the Mac are not downloaded just by opening the tree. Reason: needs an iCloud account.
- [ ] Manual: files can be saved on an exFAT USB drive and an SMB share. Reason: needs the media and a share.
