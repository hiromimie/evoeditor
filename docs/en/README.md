# evoeditor specifications

[English](README.md) | [日本語](../README.md)

> This is an English translation of the Japanese documents in [docs/](../README.md). The Japanese documents are the original. If the two differ, the Japanese version is correct (ADR-0073).

These are the specifications for evoeditor (free, to be published) and evoeditor-pro (paid, private). For evoeditor-pro, only the parts that may be made public (boundaries and extension points) are written here. The details of features found only in the paid version are kept in the evoeditor-pro repository.

## Status

We work documentation-first. Before writing code, we decide in these specifications what needs to be decided.

- Each item in a document has a status: **Confirmed** (decided by the user), **Provisionally confirmed** (decided by the user, but to be reviewed after measuring a prototype), **Proposed** (not yet decided), **Not started**.
- The "Status" column in the table of contents shows the progress of the document as a whole: **Skeleton** (headings and key points only), **First draft** (written through once, waiting for review).
- All decisions are recorded in [03-decisions.md](03-decisions.md), and other documents refer to them by number.

## Contents

| Document | Content | Status |
|---|---|---|
| [01-requirements.md](01-requirements.md) | Purpose, target users, functional requirements, non-functional requirements (safety, speed, memory, security, accessibility, settings), scope of each version | First draft |
| [02-architecture.md](02-architecture.md) | Crate structure, the boundary between core and UI, dependency rules, how the free and paid versions are split | First draft |
| [03-decisions.md](03-decisions.md) | Decision records (ADRs) and the list of open questions | First draft |
| [04-core-design.md](04-core-design.md) | How text is held, undo / redo, loading and saving, swap, search, startup, opening and exit | First draft |
| [05-ui-boundary.md](05-ui-boundary.md) | Boundary types: input, view model, decorations, effects, shell, capability declarations | First draft |
| [06-platform.md](06-platform.md) | The evo-platform traits and the Windows implementation (files, terminal, clipboard, locations, distribution) | First draft |
| [07-licensing.md](07-licensing.md) | Licenses, the dependency allow list and checks, the inventory of bundled material, rules for using the name, AI-generated code, pre-publication checks | First draft |
| [08-roadmap.md](08-roadmap.md) | Goals for each stage, the order of implementation up to v0.1, how to proceed from v0.2 and with the paid version | First draft |
| [09-testing.md](09-testing.md) | Kinds of tests, property tests, fault injection for saving, fuzzing, CI, benchmarks, manual checks | First draft |

## Terms

| Term | Meaning |
|---|---|
| Core | The part that holds the document state and the commands. It has no I/O and no loop (evo-core and others) |
| Frontend | The part that drives the core and draws the screen. The TUI (evo-tui) and the GUI (evo-gui, paid version) |
| Boundary types | The types exchanged between the core and the frontends (evo-ui) |
| View model | What the core outputs as "what to show". It consists of logical lines, text ranges, styles, decorations and logical positions, and contains no cell coordinates |
| Free version | evoeditor. The TUI version distributed from the repository hiromimie/evoeditor, to be published |
| Paid version | evoeditor-pro. The GUI version developed in the private repository hiromimie/evoeditor-pro and distributed from a sales site |
| Host | The trait placed in evo-ui that the frontend sees as its entry point (`handle`, `view`, `shell`). evo-app implements it. evo-tui and evo-gui do not depend on evo-core or evo-app; besides Host, they use only evo-layout, evo-platform and evo-i18n (ADR-0035) |
| evo-api | The entry-point crate that re-exports the public API that the paid version, evo-ai and evo-automation may use. These depend only on evo-api (from v0.7.0. ADR-0045, ADR-0116) |
| Notice / Waker's notify / shell notification | A Notice is a message shown to the user. `Waker`'s notify is the signal that wakes the Core. A shell notification passes an external change that nobody asked for (LSP diagnostics, file watching, and so on) to the Core. 05 §3.2 tentatively calls the type `ShellEvent` (ADR-0045) |
| Installed version | A form of distribution installed per user with an installer. Settings go in `%APPDATA%\evoeditor\`. From v0.6.28 (ADR-0038, ADR-0110) |
| Portable version | A form of distribution where you extract a zip anywhere you like. Settings go in `evoeditor-config\` next to the executable, so they travel with it (ADR-0041) |
| Settings location / per-PC location | The settings location is `evoeditor-config\` next to the executable for the portable version, and `%APPDATA%\evoeditor\` for the installed version. The per-PC location (`%LOCALAPPDATA%\evoeditor\`) holds swap files, save-in-progress markers, logs and caches, and does not travel (ADR-0038) |
| Swap | A full copy of the text, written so that unsaved changes can be recovered after a crash (ADR-0027, ADR-0030) |
| Command context | Where a key binding takes effect. There are four: `editor`, `input`, `confirm`, `menu`. Specified with `when` in `keymap.toml` (05 §3.5, ADR-0046) |
| Commands without keys | Commands that have no default key binding (`file.reopen_with_encoding` and others). They can be used from the palette and the menu (05 §3.3, ADR-0046) |
