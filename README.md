<div align="center">

<img src=".github/icon.svg" alt="evoeditor icon" width="128">

# evoeditor

**Edit, diff, commit. Never leave the terminal.**

[Website](https://evoeditor.evoref.com/en/) ·
[Download](https://evoeditor.evoref.com/en/download.html) ·
[Features](https://evoeditor.evoref.com/en/features.html) ·
[Install](https://evoeditor.evoref.com/en/install.html) ·
[Keys](https://evoeditor.evoref.com/en/keys.html) ·
[FAQ](https://evoeditor.evoref.com/en/faq.html)

English | [日本語](README.ja.md)

</div>

evoeditor is a free, open source text editor for your terminal, written in Rust. Ctrl+S saves, Ctrl+Z undoes, and there are no modes to learn. It runs on Windows, Linux, and Macs with Apple silicon (trial version).

## Highlights

- **[Diff and Git](https://evoeditor.evoref.com/en/features.html#git)**: a side-by-side diff you can type in, plus staging, commits, push, history, blame, conflicts and rebase.
- **[Code and terminal](https://evoeditor.evoref.com/en/features.html#code)**: completion and errors through language servers, colors for 26 languages, tasks, and following logs.
- **[Editing and files](https://evoeditor.evoref.com/en/features.html#editing)**: safe saving and recovery, local history, project-wide replace, multiple cursors, and a file tree.
- **[Encodings and Japanese](https://evoeditor.evoref.com/en/features.html#japanese)**: detects Shift_JIS, EUC-JP, UTF-16 and more, and keeps the original bytes of what you did not edit. CSV opens as a table.

Every feature has its own page with screenshots on the [website](https://evoeditor.evoref.com/en/features.html).

## Install

Get the file for your system from the [download page](https://evoeditor.evoref.com/en/download.html) or [GitHub Releases](https://github.com/hiromimie/evoeditor/releases/latest), then follow the steps for it.

| System | File | Steps |
|---|---|---|
| Windows 11 (x86_64), Windows Terminal | installer (`-setup.exe`) or zip | [Windows](https://evoeditor.evoref.com/en/install.html#windows) |
| Linux (x86_64) | deb, rpm, tar.gz | [Linux](https://evoeditor.evoref.com/en/install.html#linux) |
| Mac with Apple silicon, macOS 14 or later (**trial version**) | tar.gz | [Mac](https://evoeditor.evoref.com/en/install.html#mac) |

The executables and the installer are not code-signed, so Windows and macOS may stop the first start. Check the SHA-256 of your download against `SHA256SUMS` first, and then:

- **Windows**: when you see "Windows protected your PC", choose "More info" and then "Run anyway".
- **Mac**: run `xattr -d com.apple.quarantine` on the executable to remove the mark that macOS puts on downloaded files.

To update, choose "Check for updates" in the "Help" menu or run `evoeditor --update`. With deb and rpm, this shows the command to install the new version instead.

## First steps

```sh
evoeditor file.txt    # open a file (with the Windows zip, in the extracted folder: .\evoeditor.exe file.txt)
evoeditor .           # open a folder in the file tree
evoeditor --help      # see all the options
```

- **F1** finds any command by name, and **F10** or **Ctrl+K M** opens the menu. Ctrl+K H lists all keys.
- For keys written like **Ctrl+K G**, press Ctrl+K, release it, then press the next key. Turn the Japanese input method off first.
- On a Mac, press F keys together with Fn. The system uses Ctrl+Space and Ctrl+arrows, so press Ctrl+K Space for completion and Ctrl+K and an arrow to move.

The [key list](https://evoeditor.evoref.com/en/keys.html) also explains how to change the keys.

## Settings

Settings (`config.toml`, `keymap.toml` and so on) are written with comments on the first start.

| System | Settings | Recovery files and logs (`--log`) |
|---|---|---|
| Windows (installer) | `%APPDATA%\evoeditor\` | `%LOCALAPPDATA%\evoeditor\` |
| Windows (zip) | `evoeditor-config\` next to the executable | `%LOCALAPPDATA%\evoeditor\` |
| Linux, Mac | `~/.config/evoeditor/` | `~/.local/state/evoeditor/` |

On Linux and Mac, `$XDG_CONFIG_HOME` and `$XDG_STATE_HOME` are followed. If there is an `evoeditor-config/` folder next to the executable, the settings are kept there instead (portable).

## About the Mac trial version

All automated tests pass on macOS 15 and 26, but the display in each terminal, Japanese input, and working together with Finder have not been checked by hand on a real Mac. Please [report problems](https://evoeditor.evoref.com/en/report.html).

- Deleted files go to the Trash, but "Put Back" in Finder may not be available.
- After an update, macOS may ask whether evoeditor can use the keychain that holds your GitHub token. Choose "Always Allow".
- Git features need git (2.30 or later). If it is missing, run `xcode-select --install`.

## Contributing

Bug reports and requests are welcome in [Issues](https://github.com/hiromimie/evoeditor/issues), in English or Japanese. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to contribute and [SECURITY.md](SECURITY.md) for reporting vulnerabilities. The specifications and design records are in [docs/](docs/en/README.md) (English translation; the originals are [in Japanese](docs/README.md)).

## License

Dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE). You may choose either. The licenses of the crates we depend on are in `THIRD-PARTY-NOTICES` in the distribution.

The name and the icon are not covered by these licenses. See [TRADEMARKS.md](TRADEMARKS.md) (Japanese). A paid GUI version (evoeditor-pro) is planned separately.

Copyright (c) 2026 hiromimie
