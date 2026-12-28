# evoeditor

English | [日本語](README.ja.md)

A text editor written in Rust, with a focus on high-quality Japanese editing. The terminal version (TUI), which runs in Windows terminals (Windows Terminal), is free and open source. A GUI version (evoeditor-pro) is planned as a paid product.

## Features

- Japanese input and display: IME input, display of wide characters and combining characters, and a setting for ambiguous-width characters.
- Character encodings: detects and opens UTF-8 (with or without BOM), UTF-16, Shift_JIS, EUC-JP, ISO-2022-JP and more. If you save without changes, you get back the same bytes as the original. Files with characters that cannot be written back are opened read-only. Files whose Japanese text is short or only near the end are also detected, and when it cannot be decided, you choose by seeing the text read in each encoding (v0.6.19).
- Safe saving: writes to a temporary file first, then replaces the original. If saving fails partway, the editor tells you what happened to the original file. Unsaved edits are written to a swap file, so you can recover them after a crash.
- Search and replace (regular expressions), and diffs against the saved content or another file.
- Control characters in the text (ESC, bidirectional control characters, and so on) are shown as symbols and are never sent to the terminal as is.
- Japanese and English user interface (chosen from the OS language; can be changed in the settings).
- Open several files in tabs, and split the screen left/right or top/bottom to view the same document at different positions (v0.2).
- Soft wrap (with Japanese line-breaking rules), visible spaces, full-width spaces and line endings, and a command palette (v0.2).
- Side-by-side diff, inline (in-line) diff, and moving between and reverting hunks (v0.2).
- Search that ignores the difference between full-width and half-width, and between hiragana and katakana (v0.2).
- Notifies you when another program changes an open file. If there are no unsaved changes, the file is reloaded automatically (v0.2).
- Syntax highlighting (Rust, C, C++, C#, Go, Java, PHP, Python, JavaScript, TypeScript, JSON, TOML, YAML, Markdown, HTML, CSS, XML, Bash, PowerShell) and themes (v0.3). Go, Java, and PHP since v0.6.13. SQL, INI, Properties (`.conf`, `.env` and so on), batch files, Dockerfile, Makefile, and Visual Basic since v0.6.17.
- File tree: open a folder to view, open, create and rename files (v0.3).
- Runs in Linux (x86_64) terminals (v0.3).
- Runs in terminals on Macs with Apple silicon (**trial version**, v0.6.20).
- In the file tree: delete (to the recycle bin), move and copy, and a list of drives. Files matched by .gitignore are shown dimmed (v0.4).
- Project-wide search (Ctrl+Shift+F, Ctrl+K F) (v0.4).
- Edit directly inside the diff view, with automatic re-comparison. You can also compare two open documents (v0.4).
- Git: changed-line markers, branch name, tree markers, a list of changes, staging by file and by hunk, and commits (v0.4).
- Per-folder settings (`.evoeditor\config.toml`) and folder trust (v0.4).
- Lightweight syntax highlighting for files larger than 2 MB, up to 10 MB. The status bar shows "(simple)" (v0.4.2).
- The default color scheme is a calm, purple-leaning dark scheme. A vertical scroll bar is shown at the right edge of the editing pane (v0.4.3).
- Open files under a folder by typing part of the file name (Ctrl+P) (v0.4.4).
- Go to line (Ctrl+G), toggle comment (Ctrl+/), move lines (Ctrl+K ↑ / Ctrl+K ↓) and duplicate lines (Ctrl+K D / Ctrl+K Shift+D) (v0.4.5).
- When started without a file, restores the tabs, splits and cursor positions from the last exit. Unsaved content is not restored (you are asked at exit, as before). Write `restore = false` under `[session]` in the settings to turn this off (v0.4.6).
- Better character handling (v0.4.7). Characters that cannot be represented in Shift_JIS and similar encodings are underlined, and you can find them with "Next unsavable character". You can inspect the code point and bytes of the character at the cursor. You can convert the selection between full-width and half-width, and between hiragana and katakana. You can compare with the clipboard contents. All of these are available from the menu and the command palette.
- Local history: before a save replaces a file, the previous file is kept in the per-PC location, up to 20 versions per file. "Compare with local history" lets you pick a version and see the diff (v0.4.8).
- Project-wide replace: in the search results tab, press R and enter the replacement text to see the lines after replacement. Press Space to exclude a line, and Ctrl+Enter or Ctrl+D to replace. Files that are not open are saved keeping their encoding and line endings, and the previous version is kept in the local history (v0.4.8).
- Make the folder selected in the tree the root with Ctrl+K ↓. You can choose the target of project-wide search and replace from the tree (v0.4.8).
- Opening a result from project-wide search selects that match and highlights the other matches in the file (v0.4.8).
- Batch conversion of encoding and line endings per folder: converts the files under the folder selected in the tree to the chosen encoding and line ending. Check the list of files that will change, and of files that cannot be converted because they contain characters that cannot be represented (`[!]`), then press Ctrl+Enter or Ctrl+D. The previous version is kept in the local history. Available from the "File" menu and the command palette (v0.4.10).
- Folder trust prompt: the first time you open a folder, the editor asks whether you trust it. git and language servers run only in trusted folders (v0.5).
- Git now uses the git installed on the PC (2.30 or later). Commit hooks run too (use `git.commit_no_verify` to skip them). If git is not installed, Git features show "not supported". Fetch and push are supported (git's own credentials are used as is) (v0.5).
- Sign in to GitHub (`github.sign_in`): enter the displayed code in your browser, and the token is used for fetch and push. The token is stored in the OS credential store (Credential Manager on Windows, the keychain on a Mac) (v0.5).
- Language servers (LSP): diagnostics (F8 for the next one), completion (Ctrl+Space), hover (Ctrl+K I), go to definition (F12, Ctrl+K B to go back), references (Shift+F12), and rename (F2). Uses the language servers installed on the PC (rust-analyzer for Rust, gopls for Go, jdtls for Java, intelephense or phpactor for PHP, and so on). The completion list appears from the first character (v0.6.13). Configure them with `[lsp.<language>]` in the settings (v0.5).
- Multiple cursors: Ctrl+D adds the next match to the selection, Ctrl+Shift+L selects all matches, Ctrl+K Shift+↑ / ↓ adds a cursor above / below, and Alt+click (v0.5).
- Updates: "Check for updates" in the "Help" menu, or `evoeditor --update`, downloads the new version and replaces the current one. The signature and hashes in `SHA256SUMS` are verified before replacing. The editor does not check on its own (set `check_on_start = true` under `[update]` in the settings to check once a day at startup) (v0.5).
- Most Git operations can be done inside the editor: branches, pull, merge, resolving conflicts, stash (v0.6), history, blame, comparing revisions, staging by line (v0.6.1), tags, remotes, clone, submodules (v0.6.2), rebase, cherry-pick, revert, reset (v0.6.3), reflog, worktrees, bisect, patches, and Git LFS (v0.6.7).
- In the file tree: selecting several items, duplicating, undo, sorting, file information, opening in the OS file manager, and comparing two files or folders (v0.6.5).
- A new line keeps the indentation, and the Tab key follows the contents of the file and `.editorconfig`. You can also delete, join, and sort lines, change upper and lower case, count characters, select with double and triple clicks, and go back and forward (v0.6.8).
- You can reopen closed tabs, open recent files, save all files, resize panes, go to the matching bracket, replace only inside the selection, and complete paths with Tab in path fields. Tabs, menus, the scrollbar, the status bar, and the borders between panes also work with the mouse (everything can also be done with the keyboard alone). Settings take effect as soon as you save them. There are also settings to remove trailing spaces and to add a final newline when saving (both off by default) (v0.6.9).
- Choose from 10 color themes (four dark, three light, two high-contrast, and the terminal's own 16 colors). Press Ctrl+K Y to open the list: the screen previews each theme as you move with ↑ and ↓, and Enter keeps it and saves it to your settings. You can put your own themes in the `themes` folder in the settings folder (v0.6.10).
- Every list uses the same keys: Enter to open, N to create, F2 to rename, Delete to delete, F5 to refresh, `/` to find, and Esc to close. Press `?` to see what you can do there. A single fill color shows where your keys go (v0.6.10).
- Rename several items marked in the tree at once in an editor tab (F2). You can use multiple cursors and replace, swap names, and undo it all in one step. Long copies and moves show their progress, and Ctrl+K Q stops them (v0.6.11).
- The basics for writing code: formatting (Ctrl+K E; `editor.format_on_save` in the settings formats on save), suggested fixes (Ctrl+K C) and organizing imports, function parameters (shown when you type `(`; Ctrl+K Shift+I), a list and a search of symbols (Ctrl+K N, Ctrl+K Shift+N), automatic closing of brackets and quotes (turn it off with `editor.auto_close`), column selection (Ctrl+K V or Alt+drag), and folding (Ctrl+K [). Formatting, fixes, parameters, and project-wide symbols need a language server. Column selection follows the width of full-width characters, and folding and the symbol list also work with Markdown headings (v0.6.14).
- Features for Japanese text and encodings (v0.6.15). View and edit CSV and TSV as a table with aligned columns (Tab and Enter move between cells; Ctrl+K Shift+V toggles it). The text itself is not changed, so everything you did not edit keeps its original bytes, including Shift_JIS, CRLF, and quoting. The character check (Ctrl+K Shift+C) lists characters that cannot be saved, separated voicing marks, half-width katakana, vendor-specific characters, and look-alikes (such as `力` and `カ`), and fixes only the ones you mark. You can also remove duplicate lines (Ctrl+K Shift+X) and extract the lines that match a condition (Ctrl+K Shift+F).
- Work with the other tools in your terminal (v0.6.16). Run tasks such as builds and tests (Ctrl+K Shift+R) and go from a line of the output to the file and line it names (F4). Common commands are offered from `Cargo.toml`, `package.json` and so on, and you can write your own in `.evoeditor\tasks.toml`. Pass the selection through an external command and replace it with the result (Ctrl+K Shift+P; for example `sort`). Open the output of another command with `git log | evoeditor -`. Follow the end of a log as it grows (Ctrl+K Shift+L, or `--follow`), also in Shift_JIS. Tasks and external commands run only in trusted folders.
- Even without a language server, words in the open documents are offered as completions (v0.6.17; type two characters or press Ctrl+Space; turn it off with the setting `completion.words`). Snippets let you move through the places to fill in with Tab. They come from language servers and from your own `snippets.toml` (pick one with Ctrl+K Shift+S). Errors reported by language servers are shown in one list, including those in files that are not open (Ctrl+K Shift+M). Ctrl+P puts the files you opened before first, even after a restart.
- Shift_JIS files with vendor-specific characters such as "髙" and "﨑" can be edited (v0.6.21). Characters that have two codes are saved with the code used in that file. If one file mixes both codes, it opens read-only.
- Record key operations and repeat them (v0.6.21). Ctrl+K Shift+K starts and stops recording, Ctrl+K Shift+G plays it, and Ctrl+K Shift+H plays it a chosen number of times. It stops at the edge of the document or when there is no next match, and one undo takes all of it back. There is only one recording, and it is gone when you close evoeditor.
- Add and delete columns in the table view of CSV and TSV (Ctrl+K +, Ctrl+K -), see other uses of the name at the cursor (turn it off with the setting `display.highlight_word`), and with a language server, go to the implementation (Ctrl+K Shift+J) and the type definition (Ctrl+K Shift+Y) (v0.6.21).
- Go to definition (F12) and the list of uses (Shift+F12) work without a language server (v0.6.22). They search by name in the files of the same language in the folder, so if the same name is defined in several places, all of them are listed. Works for Bash, C, C++, C#, Go, Java, JavaScript, PHP, PowerShell, Python, Rust and TypeScript.
- The cursor stays at the same word after formatting and after reloading a file. Continued lines of wrapped text line up with the indent of the original line (turn it off with the setting `display.wrap_indent`). Characters in the selection can be converted to and from `\uXXXX` (Edit menu). Project search is faster (v0.6.22).
- Diff views can ignore whitespace from the start with the setting `diff.ignore_whitespace` (v0.6.23).

## Requirements

- Windows 11 (x86_64) and Windows Terminal. Windows 10 should also work, but it is tested less.
- The legacy console (conhost) does not handle some display and input correctly, so the editor shows a warning at startup.
- Linux (x86_64). It is a single statically linked executable, so it works on any distribution. You can use it in terminals such as GNOME Terminal, Konsole, WezTerm, kitty and Alacritty.
- Mac with Apple silicon, macOS 14 or later (**trial version**, v0.6.20). Intel Macs are not supported. See "About the Mac version" below.

## Download and run

Download the zip from GitHub Releases and extract it anywhere you like. No installation is needed.

```powershell
.\evoeditor.exe file.txt
```

| Argument | Behavior |
|---|---|
| (none) | Starts with a new empty document |
| `<file>...` | Opens the files (several files open in tabs). If you pass a folder, it opens in the file tree |
| `<file>:<line>`, `<file>:<line>:<column>` | Opens the file and goes to that line and column (v0.6.8) |
| `-` | Opens standard input (`git log \| evoeditor -`) (v0.6.16). With PowerShell 7.3 or earlier, including the PowerShell 5.1 that comes with Windows, `\|` breaks Japanese text (for example into `?`). Go through `cmd`, as in `cmd /c "git log \| evoeditor -"`, or use PowerShell 7.4 or later |
| `--follow <file>` | Opens the file and follows its end (v0.6.16) |
| `--encoding <name>` | Opens with that encoding without detection (`shift_jis`, `euc-jp`, `utf-16le`, and so on) |
| `--log` | Writes a log (the text of your files is not written) |
| `--update` | Checks for a new version without opening the screen, and updates after asking (v0.5) |
| `--keys` | Prints the key bindings in effect in `keymap.toml` form (v0.6) |
| `--version`, `--help` | Prints the version, usage and the settings location |

You can check the SHA-256 of the zip against `SHA256SUMS` in the same release.

```powershell
Get-FileHash -Algorithm SHA256 .\evoeditor-v0.6.9-x86_64-pc-windows-msvc.zip
```

On Linux, extract the tar.gz and put the executable in a directory on your PATH, such as `~/.local/bin`.

```sh
tar -xzf evoeditor-v0.6.9-x86_64-unknown-linux-musl.tar.gz
cp evoeditor-v0.6.9-x86_64-unknown-linux-musl/evoeditor ~/.local/bin/
sha256sum -c --ignore-missing SHA256SUMS
```

deb and rpm packages are also available (v0.6.12). In the folder you downloaded to, install them as follows. Replace `X.Y.Z` with the version you downloaded.

```sh
sudo apt install ./evoeditor_X.Y.Z-1_amd64.deb       # Debian, Ubuntu and others
sudo dnf install ./evoeditor-X.Y.Z-1.x86_64.rpm      # Fedora, RHEL, AlmaLinux and others
sudo zypper install ./evoeditor-X.Y.Z-1.x86_64.rpm   # openSUSE
```

The rpm has no GPG signature, so dnf shows a warning and zypper asks "Abort, retry, ignore?" (`i` continues). Check it first with `sha256sum` as above. To update, download the new version and install it with the same command (`evoeditor --update` only shows the new version and the command). Your settings stay in `~/.config/evoeditor/` after removal.

On a Mac, extract the tar.gz in Terminal and put the executable in a directory on your PATH (if `~/.local/bin` is not on your PATH, add it in `~/.zshrc`). Replace `X.Y.Z` with the version you downloaded.

```sh
cd ~/Downloads
shasum -a 256 -c --ignore-missing SHA256SUMS
tar -xzf evoeditor-vX.Y.Z-aarch64-apple-darwin.tar.gz
mkdir -p ~/.local/bin
cp evoeditor-vX.Y.Z-aarch64-apple-darwin/evoeditor ~/.local/bin/
xattr -d com.apple.quarantine ~/.local/bin/evoeditor
```

The last line removes the mark that macOS puts on files downloaded with a browser. evoeditor is not signed or notarized by Apple, so macOS does not start it while the mark is there. Run this line only after checking the hash. If it says "No such xattr", there was no mark, and you can go on. You can also start it once, let macOS stop it, and then choose "Open Anyway" in System Settings under "Privacy & Security".

### About the Mac version (trial version)

All automated tests pass on macOS 15 and 26, but the following have not been checked by hand on a real Mac: how the screen looks in each terminal, Japanese input, and working together with Finder. Please report problems in Issues.

- Deleted files go to the Trash, but "Put Back" in Finder may not be available.
- After you update evoeditor, macOS may ask whether it can use the keychain where the GitHub token is stored. Choose "Always Allow" to continue.
- Git features need git. If it is not installed, run `xcode-select --install`.

### About the Windows SmartScreen warning

The executable is not code-signed, so the first time you run it you may see "Windows protected your PC". After checking the hash as shown above, choose "More info" and then "Run anyway" to start it. You can also reduce the warning by checking "Unblock" in the zip's properties before extracting it.

## Usage

The keys are the same on Windows, Linux and macOS (v0.6). Besides Ctrl+letter and F keys, many operations use **Ctrl+K followed by one key**: press Ctrl+K, release it, then press the next key (for example Ctrl+K G). Press F1 for the command palette, F10 or Ctrl+K M for the menu, and Ctrl+K H for a list of all keys. Many operations also keep their older keys (such as Ctrl+Shift+P) as aliases; they work where the terminal passes them through. No default key uses Alt (Alt is often taken by the OS or other apps, and does not reach on macOS); you can add Alt keys in `keymap.toml` (v0.6.1). Pressing and releasing Alt alone still opens the menu.

| Key | Action |
|---|---|
| Ctrl+O / Ctrl+S / Ctrl+K S | Open / Save / Save as |
| Ctrl+P | Open by file name (searches under the opened folder or the current file's folder) |
| Ctrl+Z / Ctrl+Y | Undo / Redo |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / Cut / Paste |
| Ctrl+F / Ctrl+H / Ctrl+K F | Find / Replace / Search the whole project |
| F3 / Shift+F3 | Find next / Find previous |
| Ctrl+G | Go to line (`line` or `line:column`) |
| Ctrl+K / | Toggle comment |
| Ctrl+K ↑ / Ctrl+K ↓ | Move line up / down |
| Ctrl+K D / Ctrl+K Shift+D | Duplicate line down / up |
| Ctrl+K X / Ctrl+K J | Delete line / Join the next line (v0.6.8) |
| Ctrl+K U / Ctrl+K Shift+U | Change the selection to uppercase / lowercase (v0.6.8) |
| Ctrl+K B / Ctrl+K Shift+B | Go back to the position before a jump / Go forward |
| Ctrl+K ← / Ctrl+K → | Move by word (add Shift to select) |
| Ctrl+N / Ctrl+W | New tab / Close tab |
| Ctrl+K Tab / Ctrl+K Shift+Tab | Next tab / Previous tab |
| Ctrl+K Shift+T / Ctrl+K O | Reopen the closed tab / Close other tabs (v0.6.9) |
| Ctrl+K R / Ctrl+K A | Recent files / Save all (v0.6.9) |
| Ctrl+K ] | Go to the matching bracket (v0.6.9) |
| Ctrl+K E / Ctrl+K Shift+E | Format the document / Format the selection (v0.6.14) |
| Ctrl+K C / Ctrl+K Shift+I | Suggested fixes / Function parameters (v0.6.14) |
| Ctrl+K N / Ctrl+K Shift+N | Symbols in this document / Symbols in the project (v0.6.14) |
| Ctrl+K V | Start or end column selection (v0.6.14) |
| Ctrl+K [ / Ctrl+K 0 / Ctrl+K 9 | Toggle a fold / Fold all / Unfold all (v0.6.14) |
| Ctrl+K Shift+C | Check characters (v0.6.15) |
| Ctrl+K Shift+V | Toggle the table view of CSV and TSV (v0.6.15) |
| Tab / Shift+Tab / Enter (table) | Next cell / Previous cell / Cell below (v0.6.15) |
| Ctrl+K Enter / F7 (table) | Add a row below / Go to a row with a different number of columns (v0.6.15) |
| Ctrl+K + / Ctrl+K - (table) | Add a column to the right / delete the column (v0.6.21) |
| Ctrl+K Shift+X / Ctrl+K Shift+F | Remove duplicate lines / Extract matching lines (v0.6.15) |
| Ctrl+K Shift+R / Ctrl+K Shift+A | Run a task / Run it again (v0.6.16) |
| Ctrl+K Shift+O / Ctrl+K Shift+Q | Show the output of the task / Stop it (v0.6.16) |
| F4 / Shift+F4 | Go to the next / previous place in the output (v0.6.16) |
| Ctrl+K Shift+P | Filter the selection through an external command (v0.6.16) |
| Ctrl+K Shift+L | Follow the end of the file, or stop following (v0.6.16) |
| Ctrl+K Shift+S | Choose and insert a snippet (v0.6.17). Tab goes to the next place to fill in, Shift+Tab to the previous one, and Esc leaves the snippet |
| Ctrl+K Shift+M | List diagnostics (errors and warnings) (v0.6.17) |
| Ctrl+K Shift+K / Ctrl+K Shift+G | Start or stop recording key operations / play them (v0.6.21). Also Shift+F9 / F9 |
| Ctrl+K Shift+H | Play the recording a chosen number of times (v0.6.21) |
| Ctrl+K Shift+J / Ctrl+K Shift+Y | Go to implementation / go to type definition (v0.6.21) |
| F6 / Shift+F6 | Next pane / Previous pane (split the screen from the menu) |
| Ctrl+K . / Ctrl+K , | Make the pane wider / narrower (v0.6.9) |
| Ctrl+K PageUp / Ctrl+K PageDown / Ctrl+K = | Make the pane taller / shorter / equalize panes (v0.6.9) |
| Ctrl+K Z | Toggle soft wrap |
| F1 | Command palette |
| F10 / Ctrl+K M | Menu. Then F, E, S, V, T, R, G or H jumps to a heading |
| Ctrl+B / Ctrl+K T | Show and focus the file tree (if no folder is open, the current directory at startup is opened; open another folder with "Open folder" in the "File" menu, or pass it as a startup argument) |
| (in the tree) Backspace, Ctrl+O | Go to the parent folder, open another folder or drive (`D:\` and so on) |
| Ctrl+K G | Git change list |
| F7 / Shift+F7 | Next hunk / Previous hunk in the diff view |
| Ctrl+K W | Message list (v0.6.8) |
| Ctrl+K H / Ctrl+K K | Key list / Export the key bindings in effect |
| Ctrl+Q | Quit |

Keys can be changed in `keymap.toml` (File menu, "Open Key Settings"). Ctrl+K K, or `evoeditor --keys` from a terminal, prints every binding in effect in a form you can paste into `keymap.toml`. Bindings can be limited to an OS with `os = "macos"` and so on. With Japanese input on, the key after Ctrl+K does not reach the editor; turn the input method off first.

On macOS, F keys are pressed together with Fn. Ctrl+Space and Ctrl+arrows are used by the system, so use Ctrl+K Space for completion and Ctrl+K arrows instead.

## Settings

Settings are stored in `evoeditor-config\` next to the executable (`config.toml`, `keymap.toml`, `tasks.toml` and `snippets.toml`). On the first start, default settings with comments are written there. If the location is not writable, the editor shows a warning and runs without saving settings.

Swap files (for recovery), save-in-progress markers and logs are stored in `%LOCALAPPDATA%\evoeditor\`.

On Linux and macOS, the default line ending for new files is LF (CRLF on Windows; change it with `editor.eol_default` in the settings; v0.4.9). On terminals where Ctrl+Enter does not arrive, you can confirm a commit and run a project-wide replace with Ctrl+D (v0.4.9).

On Linux and macOS, settings are stored in `~/.config/evoeditor/` (`$XDG_CONFIG_HOME/evoeditor/`). If there is an `evoeditor-config/` folder next to the executable, that folder is used instead (portable). Swap files, save-in-progress markers and logs are stored in `~/.local/state/evoeditor/` (`$XDG_STATE_HOME/evoeditor/`), readable only by you.

## License

Dual-licensed under MIT OR Apache-2.0. You may choose either.

- [LICENSE-MIT](LICENSE-MIT)
- [LICENSE-APACHE](LICENSE-APACHE)

The licenses of the crates we depend on are collected in `THIRD-PARTY-NOTICES` in the distribution.

Copyright (c) 2026 hiromimie

## Development

The specifications and design records are in [docs/](docs/en/README.md) (English translation; the Japanese originals are in [docs/](docs/README.md)). See [CONTRIBUTING.md](CONTRIBUTING.md) for how to contribute, [SECURITY.md](SECURITY.md) for reporting vulnerabilities, and [TRADEMARKS.md](TRADEMARKS.md) (Japanese) for the use of the name and logo.
