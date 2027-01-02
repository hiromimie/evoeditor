# 03. Decision records (ADR) and open questions

[English](03-decisions.md) | [日本語](../03-decisions.md)

> This is an English translation of the Japanese document [../03-decisions.md](../03-decisions.md). If the two differ, the Japanese version is correct (ADR-0073).

Decisions are recorded here one by one, and other documents refer to them by number (ADR-xxxx). When a decision changes, the original record is not deleted; a new number is created as a "replacement".

Status legend: **Confirmed** (decided by the user), **Provisionally confirmed** (decided by the user, but reviewed with prototype measurements), **Proposed** (not decided yet), **Not started**.

## Index

| ADR | Subject | Status | Date |
|---|---|---|---|
| [ADR-0001](#adr-0001-build-from-scratch-in-a-new-repository) | Build from scratch in a new repository | Confirmed | 2026-12-13 |
| [ADR-0002](#adr-0002-one-public-and-one-private-repository) | One public and one private repository | Confirmed | 2026-12-13 |
| [ADR-0003](#adr-0003-license) | License | Confirmed | 2026-12-13 |
| [ADR-0004](#adr-0004-contributions-use-dco) | Contributions use DCO | Confirmed | 2026-12-13 |
| [ADR-0005](#adr-0005-names) | Names | Confirmed | 2026-12-13 |
| [ADR-0006](#adr-0006-boundary-between-the-core-and-the-screen) | Boundary between the core and the screen | Confirmed | 2026-12-13 |
| [ADR-0007](#adr-0007-dependencies-limited-to-permissive-licenses) | Dependencies limited to permissive licenses | Confirmed | 2026-12-13 |
| [ADR-0008](#adr-0008-trademark-and-name-usage-rules) | Trademark and name usage rules | Confirmed | 2026-12-13 |
| [ADR-0009](#adr-0009-develop-from-windows) | Develop from Windows | Confirmed | 2026-12-14 |
| [ADR-0010](#adr-0010-gui-framework) | GUI framework | Confirmed (GPUI chosen in ADR-0115) | 2026-12-14 |
| [ADR-0011](#adr-0011-diff) | diff | Confirmed | 2026-12-13 |
| [ADR-0012](#adr-0012-multilingual-menus) | Multilingual menus | Confirmed | 2026-12-14 |
| [ADR-0013](#adr-0013-regular-expressions) | Regular expressions | Confirmed | 2026-12-14 |
| [ADR-0014](#adr-0014-git-and-github) | Git and GitHub | Confirmed | 2026-12-14 |
| [ADR-0015](#adr-0015-handling-of-ai-generated-code) | Handling of AI-generated code | Confirmed | 2026-12-13 |
| [ADR-0016](#adr-0016-distribution-of-the-paid-edition) | Distribution of the paid edition | Confirmed | 2026-12-13 |
| [ADR-0017](#adr-0017-documentation-first-and-when-to-publish) | Documentation first, and when to publish | Confirmed | 2026-12-14 |
| [ADR-0018](#adr-0018-parsing-with-tree-sitter) | Parsing with tree-sitter | Confirmed | 2026-12-13 |
| [ADR-0019](#adr-0019-tui-parts) | TUI parts | Confirmed | 2026-12-14 |
| [ADR-0020](#adr-0020-scope-of-v01) | Scope of v0.1 | Confirmed | 2026-12-14 |
| [ADR-0021](#adr-0021-copyright-holder-notation) | Copyright holder notation | Confirmed | 2026-12-14 |
| [ADR-0022](#adr-0022-default-line-break-for-new-files-is-crlf) | Default line break for new files is CRLF | Confirmed | 2026-12-14 |
| [ADR-0023](#adr-0023-the-v01-undo-history-is-linear) | The v0.1 undo history is linear | Confirmed | 2026-12-14 |
| [ADR-0024](#adr-0024-windows-10-is-best-effort) | Windows 10 is best effort | Confirmed | 2026-12-14 |
| [ADR-0025](#adr-0025-the-legacy-console-conhost-is-not-supported) | The legacy console (conhost) is not supported | Confirmed | 2026-12-14 |
| [ADR-0026](#adr-0026-speed-targets-are-provisionally-confirmed-and-reviewed-after-the-prototype) | Speed targets are provisionally confirmed and reviewed after the prototype | Confirmed | 2026-12-17 |
| [ADR-0027](#adr-0027-swap-writes-the-whole-text) | Swap writes the whole text | Confirmed | 2026-12-14 |
| [ADR-0028](#adr-0028-layoutquery-is-passed-as-an-argument-of-handle) | LayoutQuery is passed as an argument of handle | Confirmed | 2026-12-14 |
| [ADR-0029](#adr-0029-save-procedure-and-detection-of-external-changes) | Save procedure and detection of external changes | Confirmed | 2026-12-15 |
| [ADR-0030](#adr-0030-how-swap-is-written-and-confidentiality) | How swap is written, and confidentiality | Confirmed | 2026-12-15 |
| [ADR-0031](#adr-0031-do-not-send-control-characters-to-the-terminal) | Do not send control characters to the terminal | Confirmed | 2026-12-15 |
| [ADR-0032](#adr-0032-loading-is-streamed-in-chunks) | Loading is streamed in chunks | Confirmed | 2026-12-15 |
| [ADR-0033](#adr-0033-limits-for-very-long-lines-and-large-files) | Limits for very long lines and large files | Confirmed | 2026-12-15 |
| [ADR-0034](#adr-0034-paste-input-on-windows) | Paste input on Windows | Confirmed | 2026-12-15 |
| [ADR-0035](#adr-0035-structure-and-data-flow) | Structure and data flow | Confirmed | 2026-12-15 |
| [ADR-0036](#adr-0036-specification-of-v01-operations) | Specification of v0.1 operations | Confirmed | 2026-12-15 |
| [ADR-0037](#adr-0037-version-numbers-and-branch-operation) | Version numbers and branch operation | Confirmed | 2026-12-15 |
| [ADR-0038](#adr-0038-installer-and-portable-editions) | Installer and portable editions | Partly replaced (ADR-0041, ADR-0110) | 2026-12-15 |
| [ADR-0039](#adr-0039-minimize-memory) | Minimize memory | Confirmed | 2026-12-15 |
| [ADR-0040](#adr-0040-policy-in-preparation-for-extensions) | Policy in preparation for extensions | Confirmed | 2026-12-15 |
| [ADR-0041](#adr-0041-release-only-the-portable-edition-for-now) | Release only the portable edition for now | Partly replaced (ADR-0091, ADR-0110) | 2026-12-15 |
| [ADR-0042](#adr-0042-keep-working-data-and-build-output-outside-the-repository) | Keep working data and build output outside the repository | Confirmed | 2026-12-15 |
| [ADR-0043](#adr-0043-prepare-for-ai-integration-and-operation-from-external-agents) | Prepare for AI integration and operation from external agents | Confirmed | 2026-12-15 |
| [ADR-0044](#adr-0044-safety-reinforcements-consistency-re-review-g1) | Safety reinforcements (consistency re-review G1) | Confirmed | 2026-12-15 |
| [ADR-0045](#adr-0045-structural-reinforcements-for-extensions-and-ai-integration-consistency-re-review-g2) | Structural reinforcements for extensions and AI integration (consistency re-review G2) | Confirmed | 2026-12-15 |
| [ADR-0046](#adr-0046-fill-in-specifications-missing-for-v01-consistency-re-review-g3) | Fill in specifications missing for v0.1 (consistency re-review G3) | Confirmed | 2026-12-15 |
| [ADR-0047](#adr-0047-branch-and-release-flow) | Branch and release flow | Confirmed | 2026-12-15 |
| [ADR-0048](#adr-0048-four-points-decided-before-implementation) | Four points decided before implementation | Confirmed | 2026-12-16 |
| [ADR-0049](#adr-0049-allow-ncsa-only-for-the-fuzzing-tools) | Allow NCSA only for the fuzzing tools | Confirmed | 2026-12-17 |
| [ADR-0050](#adr-0050-turn-some-manual-checks-into-pseudo-console-tests) | Turn some manual checks into pseudo console tests | Confirmed | 2026-12-17 |
| [ADR-0051](#adr-0051-five-points-decided-before-publishing-v010) | Five points decided before publishing v0.1.0 | Confirmed | 2026-12-17 |
| [ADR-0052](#adr-0052-scope-of-v02-and-specifications-to-decide-first) | Scope of v0.2 and specifications to decide first | Confirmed | 2026-12-17 |
| [ADR-0053](#adr-0053-multi-document-views-command-registry-and-file-watching-in-v02) | Multi-document views, command registry and file watching in v0.2 | Confirmed | 2026-12-17 |
| [ADR-0054](#adr-0054-scope-of-v03-and-specifications-to-decide-first) | Scope of v0.3 and specifications to decide first | Confirmed | 2026-12-18 |
| [ADR-0055](#adr-0055-memory-for-syntax-highlighting) | Memory for syntax highlighting | Confirmed | 2026-12-18 |
| [ADR-0056](#adr-0056-scope-of-v04-and-v05-and-specifications-to-decide-first) | Scope of v0.4 and v0.5 and specifications to decide first | Confirmed | 2026-12-18 |
| [ADR-0057](#adr-0057-v041-rework-foundation-for-v05) | v0.4.1 rework (foundation for v0.5) | Confirmed | 2026-12-18 |
| [ADR-0058](#adr-0058-basic-highlighting-for-large-files-v042) | Basic highlighting for large files (v0.4.2) | Confirmed | 2026-12-18 |
| [ADR-0059](#adr-0059-make-the-default-color-scheme-calm) | Make the default color scheme calm | Confirmed | 2026-12-19 |
| [ADR-0060](#adr-0060-show-a-vertical-scrollbar-in-the-tui) | Show a vertical scrollbar in the TUI | Confirmed | 2026-12-19 |
| [ADR-0061](#adr-0061-open-by-file-name-v044) | Open by file name (v0.4.4) | Confirmed | 2026-12-19 |
| [ADR-0062](#adr-0062-go-to-line-and-line-operations-v045) | Go to line and line operations (v0.4.5) | Confirmed | 2026-12-19 |
| [ADR-0063](#adr-0063-session-restore-v046) | Session restore (v0.4.6) | Confirmed | 2026-12-19 |
| [ADR-0064](#adr-0064-inspect-characters-convert-them-and-show-unsavable-characters-v047) | Inspect characters, convert them, and show unsavable characters (v0.4.7) | Confirmed | 2026-12-19 |
| [ADR-0065](#adr-0065-local-history-and-project-wide-replace-v048) | Local history and project-wide replace (v0.4.8) | Confirmed | 2026-12-19 |
| [ADR-0066](#adr-0066-keys-that-arrive-on-linux-terminals-and-per-os-line-breaks-for-new-documents-v049) | Keys that arrive on Linux terminals, and per-OS line breaks for new documents (v0.4.9) | Confirmed | 2026-12-19 |
| [ADR-0067](#adr-0067-folder-wide-batch-conversion-of-encodings-and-line-breaks-v0410) | Folder-wide batch conversion of encodings and line breaks (v0.4.10) | Confirmed | 2026-12-19 |
| [ADR-0068](#adr-0068-scope-and-order-of-v05) | Scope and order of v0.5 | Confirmed | 2026-12-19 |
| [ADR-0069](#adr-0069-replace-git-with-the-git-on-the-pc) | Replace Git with the git on the PC | Confirmed | 2026-12-19 |
| [ADR-0070](#adr-0070-checking-for-and-installing-updates) | Checking for and installing updates | Confirmed | 2026-12-19 |
| [ADR-0071](#adr-0071-github-sign-in-and-http-communication) | GitHub sign-in and HTTP communication | Confirmed | 2026-12-19 |
| [ADR-0072](#adr-0072-v051-rework-speed-and-memory) | v0.5.1 rework (speed and memory) | Confirmed | 2026-12-20 |
| [ADR-0073](#adr-0073-make-the-readme-and-docs-japanese-and-english) | Make the README and docs Japanese and English | Confirmed | 2026-12-20 |
| [ADR-0074](#adr-0074-scope-and-version-split-of-v06-the-rest-of-git) | Scope and version split of v0.6 (the rest of Git) | Confirmed | 2026-12-20 |
| [ADR-0075](#adr-0075-rules-for-git-operations-that-rewrite-the-working-tree-and-history) | Rules for Git operations that rewrite the working tree and history | Confirmed | 2026-12-20 |
| [ADR-0076](#adr-0076-resolving-conflicts-the-free-edition-resolves-with-markers-the-three-way-screen-stays-paid) | Resolving conflicts (the free edition resolves with markers; the three-way screen stays paid) | Confirmed | 2026-12-20 |
| [ADR-0077](#adr-0077-using-git-with-the-keyboard-alone-revises-the-key-decision-of-adr-0075) | Using Git with the keyboard alone (revises the key decision of ADR-0075) | Confirmed | 2026-12-20 |
| [ADR-0078](#adr-0078-using-the-same-keys-on-every-os-and-terminal-reworking-the-default-keys-and-widening-the-key-settings) | Using the same keys on every OS and terminal (reworking the default keys and widening the key settings) | Confirmed | 2026-12-20 |
| [ADR-0079](#adr-0079-details-of-the-v061-history-operations) | Details of the v0.6.1 history operations | Confirmed | 2026-12-21 |
| [ADR-0080](#adr-0080-removing-every-default-key-that-uses-alt-revises-adr-0077-and-adr-0078) | Removing every default key that uses Alt (revises ADR-0077 and ADR-0078) | Confirmed | 2026-12-21 |
| [ADR-0081](#adr-0081-details-of-tags-remotes-clone-init-submodules-and-name-and-email-in-v062) | Details of tags, remotes, clone, init, submodules, and name and email in v0.6.2 | Confirmed | 2026-12-21 |
| [ADR-0082](#adr-0082-details-of-rebase-cherry-pick-revert-and-reset-in-v063) | Details of rebase, cherry-pick, revert, and reset in v0.6.3 | Confirmed | 2026-12-21 |
| [ADR-0083](#adr-0083-make-the-interactive-rebase-plan-a-list-v064) | Make the interactive rebase plan a list (v0.6.4) | Confirmed | 2026-12-21 |
| [ADR-0084](#adr-0084-strengthen-the-file-tree-as-a-file-manager-v065v068) | Strengthen the file tree as a file manager (v0.6.5–v0.6.8) | Confirmed | 2026-12-21 |
| [ADR-0085](#adr-0085-show-detailed-version-information-in-the-help-menu-v066) | Show detailed version information in the Help menu (v0.6.6) | Confirmed | 2026-12-22 |
| [ADR-0086](#adr-0086-add-the-remaining-git-features-v067) | Add the remaining Git features (reflog, worktree, bisect, patches, partial clone, sparse checkout, Git LFS) (v0.6.7) | Confirmed | 2026-12-22 |
| [ADR-0087](#adr-0087-fix-defects-and-make-small-editing-improvements-v068) | Fix defects and make small editing improvements (v0.6.8) | Confirmed | 2026-12-22 |
| [ADR-0088](#adr-0088-the-remaining-small-improvements-to-editing-and-the-screen-v069) | The remaining small improvements to editing and the screen (v0.6.9) | Confirmed | 2026-12-22 |
| [ADR-0089](#adr-0089-make-operations-consistent-and-make-focus-and-colors-easier-to-see-v0610) | Make operations consistent and make focus and colors easier to see (v0.6.10) | Confirmed | 2026-12-22 |
| [ADR-0090](#adr-0090-rework-of-background-work-and-file-operations-and-renaming-together-v0611) | Rework of background work and file operations, and renaming together (v0.6.11) | Confirmed | 2026-12-22 |
| [ADR-0091](#adr-0091-distribute-deb-and-rpm-packages-for-linux-v0612) | Distribute deb and rpm packages for Linux (v0.6.12) | Confirmed | 2026-12-23 |
| [ADR-0092](#adr-0092-fixing-defects-slow-places-and-duplication-found-in-a-full-review-v0612) | Fixing defects, slow places, and duplication found in a full review (v0.6.12) | Confirmed | 2026-12-23 |
| [ADR-0093](#adr-0093-add-go-java-and-php-and-make-completion-faster-v0613) | Add Go, Java and PHP, and make completion faster (v0.6.13) | Confirmed | 2026-12-23 |
| [ADR-0094](#adr-0094-seven-basic-features-for-writing-code-v0614) | Seven basic features for writing code (v0.6.14) | Confirmed | 2026-12-23 |
| [ADR-0095](#adr-0095-strengths-in-japanese-and-encodings-v0615) | Strengths in Japanese and encodings (v0.6.15) | Confirmed | 2026-12-24 |
| [ADR-0096](#adr-0096-strengths-in-the-terminal-v0616) | Strengths in the terminal (v0.6.16) | Confirmed | 2026-12-24 |
| [ADR-0097](#adr-0097-local-completion-snippets-the-error-list-and-highlighted-languages-v0617) | Local completion, snippets, the error list, and highlighted languages (v0.6.17) | Confirmed | 2026-12-25 |
| [ADR-0098](#adr-0098-memory-size-speed-and-safety-fixes-v0618) | Memory, size, speed, and safety fixes (v0.6.18) | Confirmed | 2026-12-25 |
| [ADR-0099](#adr-0099-preventing-garbled-text-in-japanese-files-v0619) | Preventing garbled text in Japanese files (v0.6.19) | Confirmed | 2026-12-26 |
| [ADR-0100](#adr-0100-the-line-break-kind-applies-to-the-whole-file-v0619) | The line break kind applies to the whole file (v0.6.19) | Confirmed | 2026-12-26 |
| [ADR-0101](#adr-0101-trial-version-for-macs-with-apple-silicon-v0620) | Trial version for Macs with Apple silicon (v0.6.20) | Confirmed | 2026-12-26 |
| [ADR-0102](#adr-0102-ai-integration-is-paid-only-and-the-basics-of-folder-comparison-are-free) | AI integration is paid only, and the basics of folder comparison are free | Confirmed | 2026-12-26 |
| [ADR-0103](#adr-0103-editing-shift_jis-with-vendor-specific-characters-csv-columns-macros-marking-the-same-name-and-going-to-implementations-and-type-definitions-v0621) | Editing Shift_JIS with vendor-specific characters, CSV columns, macros, marking the same name, and going to implementations and type definitions (v0.6.21) | Confirmed | 2026-12-27 |
| [ADR-0104](#adr-0104-the-cursor-after-formatting-faster-project-search-in-line-diff-going-by-name-indent-of-wrapped-lines-and-uxxxx-v0622) | The cursor after formatting, faster project search, in-line diff, going by name, indent of wrapped lines, and \uXXXX (v0.6.22) | Confirmed | 2026-12-27 |
| [ADR-0105](#adr-0105-fixes-for-the-problems-found-in-the-full-review-v0623) | Fixes for the problems found in the full review (v0.6.23) | Confirmed | 2026-12-28 |
| [ADR-0106](#adr-0106-fixes-for-crashes-from-cutting-the-text-in-the-middle-of-a-character-v0624) | Fixes for crashes from cutting the text in the middle of a character (v0.6.24) | Confirmed | 2026-12-28 |
| [ADR-0107](#adr-0107-an-icon-for-the-windows-executable-v0625) | An icon for the Windows executable (v0.6.25) | Confirmed | 2026-12-29 |
| [ADR-0108](#adr-0108-keep-the-readme-a-short-entrance-with-the-details-on-the-website) | Keep the README a short entrance, with the details on the website | Confirmed | 2026-12-30 |
| [ADR-0109](#adr-0109-restructure-the-public-side-so-that-the-paid-version-can-use-it-v0627) | Restructure the public side so that the paid version can use it (v0.6.27) | Confirmed | 2026-12-30 |
| [ADR-0110](#adr-0110-release-an-installed-version-for-windows-v0628) | Release an installed version for Windows (v0.6.28) | Confirmed | 2026-12-30 |
| [ADR-0111](#adr-0111-stop-a-language-server-that-cannot-start-and-report-why-v0628) | Stop a language server that cannot start, and report why (v0.6.28) | Confirmed | 2026-12-30 |
| [ADR-0112](#adr-0112-raise-the-rust-used-for-building-to-1101-v0629) | Raise the Rust used for building to 1.101 (v0.6.29) | Confirmed (the MSRV was revised by ADR-0113) | 2026-12-31 |
| [ADR-0113](#adr-0113-update-dependencies-and-use-new-features-of-rust-1101-v0630) | Update dependencies and use new features of Rust 1.101 (v0.6.30) | Confirmed (details are proposed) | 2026-12-31 |
| [ADR-0114](#adr-0114-improve-speed-and-shared-parts-with-the-paid-version-in-view-v0631) | Improve speed and shared parts with the paid version in view (v0.6.31) | Confirmed (details are proposed) | 2026-12-31 |
| [ADR-0115](#adr-0115-choose-gpui-for-the-gui-of-the-paid-version-and-list-the-fixes-left-on-the-public-side) | Choose GPUI for the GUI of the paid version, and list the fixes left on the public side | Confirmed (for the fixes, see ADR-0116) | 2027-01-01 |
| [ADR-0116](#adr-0116-make-the-six-fixes-left-before-the-paid-version-v070) | Make the six fixes left before the paid version (v0.7.0) | Confirmed (details of how to fix are proposed) | 2027-01-01 |
| [ADR-0117](#adr-0117-group-the-menus-into-submenus-and-add-what-the-boundary-lacks-for-window-frontends-v071) | Group the menus into submenus, and add what the boundary lacks for window frontends (v0.7.1) | Confirmed (details are proposed) | 2027-01-02 |
| [ADR-0118](#adr-0118-add-a-way-to-change-settings-one-at-a-time-v072) | Add a way to change settings one at a time (v0.7.2) | Confirmed (details are proposed) | 2027-01-02 |

## ADR-0001 Build from scratch in a new repository

- **Decision**: Do not modify the existing old repository; build from scratch in a new repository. The history of the old repository is only a reference and not a constraint.
- **Reason**: To change the boundary between the core and the screen from cell units to a logical display model, and to treat the GUI as an equal frontend from the start (ADR-0006).
- **Impact**: The old repository will be closed later (by the user). All code in the old repository is by the same author, so it may be ported.

## ADR-0002 One public and one private repository

- **Decision**: Two repositories: hiromimie/evoeditor (core + TUI, to be public) and hiromimie/evoeditor-pro (GUI and paid-only features, private). The paid edition does not fork; it depends on the public crates with versions pinned by git tags.
- **Reason**: With the core and TUI in the same repository, a change to boundary types can fix the core, TUI and tests in one PR. A fork takes effort to pull in upstream fixes every time, and on GitHub a public fork cannot be made private.
- **Impact**: When developing both at the same time, replace with local paths using `[patch]` in an uncommitted `.cargo/config.toml`. The paid edition's CI runs nightly builds against the tip of the public side's development branch to find boundary breakage early.
- **Addendum** (2026-12-15): The local `[patch]` is written in `.cargo\config.toml` outside the repository (ADR-0042).
- **Addendum** (2026-12-15): The "development branch" is main. The version number and tag format are in ADR-0037.

## ADR-0003 License

- **Decision**: The public side is dual-licensed MIT OR Apache-2.0. The paid edition has its own EULA.
- **Reason**: It is the most common form in Rust, and parts can also be used in GPL-2.0 projects. The difference in patent clauses is small for individual development without patents. The impact on selling the paid edition is the same either way.
- **Impact**: The paid edition's distribution and About screen include the public side's LICENSE-MIT and LICENSE-APACHE and the list of third-party licenses. The license is fixed before accepting external contributions (changing it later requires the consent of all contributors).

## ADR-0004 Contributions use DCO

- **Decision**: External contributions are accepted only on the public side, and DCO (`Signed-off-by:`) is required. No CLA is used. The paid edition does not accept contributions.
- **Reason**: The public side's license allows derived works to be kept private, so a CLA is unnecessary unless relicensing is planned.

## ADR-0005 Names

- **Decision**: The crate prefix is `evo-`. The executables are `evoeditor` (TUI) and `evoeditor-pro` (GUI).
- **Check**: The needed `evo-*` names were free on crates.io (2026-12-13). `evo` without a prefix is used by another library.

## ADR-0006 Boundary between the core and the screen

- **Decision**:
  1. The core is a state machine without a loop (`handle(event) -> Vec<Effect>`) and has no I/O or threads.
  2. The boundary is not cells but a logical display model (display lines, text spans, styles, decorations, logical positions).
  3. Wrapping and display columns are computed in evo-layout, which takes a measurement trait.
  4. IME uncommitted text is included in the boundary types from the start.
  5. Boundary types can be serialized with serde and carry a contract version number.
- **Reason**: The TUI and GUI can drive the same core from their own event loops. The GUI can use proportional fonts and pixel scrolling. Tests become deterministic.
- **Details**: [02-architecture.md](02-architecture.md).

## ADR-0007 Dependencies limited to permissive licenses

- **Decision**: Dependencies are limited to permissive licenses such as MIT, Apache-2.0, BSD variants, ISC, Zlib, Unicode, CC0 and BSL-1.0 (Boost Software License, not the Business Source License). GPL, LGPL and AGPL are not used. MPL-2.0 and the like are approved individually.
- **Checks**: Both repositories have cargo-deny and cargo-about. The paid edition has a separate "license boundary" check that includes git dependencies.
- **Notes**:
  - GPUI is used only in its crates.io version. Git dependencies pull in GPL parts, so they are forbidden.
  - GPL, LGPL and AGPL code is not copied. Code under licenses on the allow list may be reused if the source and changes are indicated (07 §4).
  - Highlight queries are limited to those under allow-listed licenses or self-written ones. MPL-2.0 is approved individually; GPL is forbidden.
  - Fonts bundled with the paid edition (OFL-1.1) are added only to the paid edition's allow list.

## ADR-0008 Trademark and name usage rules

- **Decision**: No trademark application is filed for the name and logo. Usage rules are published in TRADEMARKS.md.
- **Usage rules**: Unmodified redistribution may use the name. Modified versions and forks use a different name. Descriptions such as "based on evoeditor" are allowed. evoeditor Pro and evoeditor-pro are used only by the author. The logo is not covered by the code license.
- **Note**: Without a registered trademark, the legal means to stop forks that do not follow the rules are limited. An application will be considered if needed.
- **Domain**: Acquired. evoeditor.com is not used.
- **Addendum** (2027-01-01, decided by the user): The name of the paid version is written in all lowercase, "evoeditor pro".

## ADR-0009 Develop from Windows

- **Decision**: Develop on Windows only at first, and support Linux and macOS later.
- **Impact**: OS-dependent processing is confined to evo-platform. CI runs tests on Windows and `cargo check` for Linux from the start; the latter keeps Windows-only assumptions from leaking into other crates. Windows distributions do not depend on VCRUNTIME.

## ADR-0010 GUI framework

- **Decision**: The first candidate is GPUI (crates.io version, Apache-2.0), and the alternative is iced (MIT).
- **Reason**: GPUI has the best track record in rendering performance and IME for editors. Its young version and frequently changing API, and that its Windows support lags the most, are checked in a prototype.
- **Candidates not chosen**: egui (redraws every frame, unsuitable for an editor), xilem and Freya (experimental), Slint (license), floem and Makepad (updates stopped), Tauri (heavy, does not fit the native policy).
- **Addendum** (2027-01-01): After the prototype, GPUI was chosen. iced is not tried (ADR-0115).

## ADR-0011 diff

- **Decision**: Diffs are computed with imara-diff (Apache-2.0) in evo-diff, which has no I/O. The basic comparison screen is in the free edition; three-way merge and folder comparison are in the paid edition.
- **Details**: FR-5xx in [01-requirements.md](01-requirements.md). The core handles the comparison screen as a "diff document", and taking hunks is done as normal edits (undo / redo work).
- **Addendum** (2026-12-26): For folder comparison, the basics are in the free edition and advanced diff is in the paid edition (ADR-0102).

## ADR-0012 Multilingual menus

- **Decision**: Use Fluent (fluent, Apache-2.0 OR MIT), with messages in `locales/ja.ftl` and `locales/en.ftl`. The core passes menus as a tree of message IDs, and the TUI and GUI use the same translations. The default language follows the OS setting (sys-locale).

## ADR-0013 Regular expressions

- **Decision**: regex is the default engine, and regex-cursor searches the rope without copying. If backreferences or lookahead are needed, fancy-regex is added as a separate mode with a time limit.
- **Reason**: regex runs in linear time and does not hang on malicious patterns (NFR-303).

## ADR-0014 Git and GitHub

- **Decision**:
  - Git operations are done with gix (MIT OR Apache-2.0). git2 is not used because the libgit2 inside it is C and GPL-2.0 + linking exception.
  - Communication with GitHub is a thin self-made layer on ureq and rustls. octocrab is not used because it requires tokio.
  - Sign-in uses the OAuth device flow. Tokens are stored in the OS credential store (keyring). No communication happens by default.
  - Git operations and sign-in are in the free edition; the PR review screen and Issue screen are in the paid edition.
- **Note**: rustls's default root certificates (webpki-roots) are CDLA-Permissive-2.0, so whether to use the OS certificate store (rustls-platform-verifier) or add it to the allow list is decided at implementation.

- **Addendum** (2026-12-19): Git operations are replaced from gix to the git on the PC (ADR-0069). Root certificates use the OS certificate store (ADR-0071).

## ADR-0015 Handling of AI-generated code

- **Decision**:
  - Confirm in the terms of the AI tool plans used that the rights to output belong to the user and commercial use is allowed, and keep a copy of that version.
  - The paid edition is protected not by copyright but by being private, the EULA and license keys. Specifications, designs, and records of reviews and fixes are kept.
  - GPL code is not pasted into AI prompts. Before releases of the paid edition, a similar-code check (ScanCode or the like) is run.
  - CONTRIBUTING.md states "You may use AI assistance, but the contributor understands and checks the content and takes responsibility under the DCO", and contributors are asked to add a line indicating AI use (such as `Assisted-by:`).
- **Note**: This is not legal advice. A professional review is obtained once before sales start.

## ADR-0016 Distribution of the paid edition

- **Decision**: The paid edition is distributed from a separately prepared sales site. The signing key is separate from the free edition's.

## ADR-0017 Documentation first, and when to publish

- **Decision**: Write specifications before code. hiromimie/evoeditor is developed as private and made public when the first public version is released or when external feedback is wanted. The authoritative specification is `docs/` in this repository.
- **Before making it public**: Check that the history contains no secrets or email addresses, and prepare LICENSE-MIT, LICENSE-APACHE, README, CONTRIBUTING.md, TRADEMARKS.md and SECURITY.md.

## ADR-0018 Parsing with tree-sitter

- **Decision**: Syntax highlighting and structural parsing are done with tree-sitter (MIT), confined to evo-syntax.
- **Reason**: Needed for features close to advanced editors, such as folding, structural selection and incremental parsing.
- **Note**: It contains C code, so the bundled grammars are limited and protected with fuzzing and parse timeouts. Licenses per grammar are managed in a ledger.

## ADR-0019 TUI parts

- **Decision** (2026-12-14, OQ-01): Use only crossterm (MIT), not ratatui. crossterm is used inside the implementation of the `Terminal` trait of evo-platform. The cell buffer and differential output are owned by evo-tui.
- **Reason**: The core produces a display model, so ratatui's widgets are not needed. crossterm updates slowly (0.29, April 2025), so it is put behind our own terminal trait so that only the missing parts can be replaced with our own implementation.
- **Addendum** (2026-12-15): Paste input on Windows follows ADR-0034.

## ADR-0020 Scope of v0.1

- **Decision**: The first public version (v0.1) is a Windows TUI focused on opening, editing, searching, saving and Japanese. The target requirements are FR-101, FR-102, FR-201, FR-202, FR-301–304 and NFR-1xx ([01-requirements.md](01-requirements.md) §4). What is confirmed is the scope; the content of each requirement follows its own status (mostly Proposed).
- **Reason**: As a solo developer, finish the core of Japanese editing quality and safe saving first. Tabs and splits, syntax highlighting, file tree, diff, Git and LSP are added from v0.2 (of diff, only line-level comparison was put into v0.1 by ADR-0046).
- **Related open questions**: OQ-02 (closed by this ADR).
- **Addendum** (2026-12-15): NFR-501 and NFR-502 (settings) are added to the v0.1 scope (ADR-0036). Both installer and portable editions are released from v0.1 (ADR-0038). → Changed the same day to release only the portable edition for now (ADR-0041). Not sending control characters to the terminal (NFR-306, ADR-0031) is also in the v0.1 scope. Speed and memory (NFR-2xx) and linear-time regular expressions (NFR-303) are also in the v0.1 scope (reconfirmed 2026-12-15).

## ADR-0021 Copyright holder notation

- **Decision**: The copyright holder in LICENSE files and the like is the individual "hiromimie" (`Copyright (c) 2026 hiromimie`).
- **Impact**: LICENSE-MIT and LICENSE-APACHE are placed at the repository root. Once external contributions start, contributors keep their copyright (DCO), so the notation is reviewed.
- **Related open questions**: OQ-06 (closed by this ADR).

## ADR-0022 Default line break for new files is CRLF

- **Decision**: New files use CRLF by default. It can be changed to LF in the settings. Existing files use the line break that is most common in that file ([04-core-design.md](04-core-design.md) §1.1).
- **Reason**: Development is from Windows, and the first users are also on Windows (ADR-0009). Per-OS defaults are reviewed when Linux / macOS are supported.
- **Related open questions**: OQ-10 (closed by this ADR).
- **Addendum** (2026-12-15): The rules for files without line breaks and for ties between kinds, and the encoding of new files, are in ADR-0036.
- **Addendum** (2026-12-19): The default on other OSes such as Linux is LF (ADR-0066). Windows stays CRLF.

## ADR-0023 The v0.1 undo history is linear

- **Decision**: The v0.1 undo history is linear. Making a new edit after undo discards what could be redone.
- **Reason**: It behaves the same as common editors and is easy to understand, and implementation and tests stay small. A tree-shaped history is reconsidered from v0.2.
- **Related open questions**: OQ-08 (closed by this ADR).

## ADR-0024 Windows 10 is best effort

- **Decision**: The target is Windows 11 (x86_64). Windows 10 support ended in October 2025, so it is best effort. Whether to fix bugs that occur only on Windows 10 is decided case by case.
- **Details**: [06-platform.md](06-platform.md) §1.
- **Related open questions**: OQ-14 (closed by this ADR).

## ADR-0025 The legacy console (conhost) is not supported

- **Decision**: The TUI targets Windows Terminal. The legacy console (conhost) is not supported; when startup in conhost is detected, a warning recommends Windows Terminal. Startup is not stopped, but operation is not guaranteed.
- **Reason**: The default terminal on Windows 11 is Windows Terminal, and conhost lacks bracketed paste and has limits on character widths and drawing speed. No effort is spent on detection or adjustments for conhost.
- **Impact**: No heuristic paste detection is built. conhost is not tested.
- **Related open questions**: OQ-16 (closed by this ADR).

## ADR-0026 Speed targets are provisionally confirmed and reviewed after the prototype

- **Decision**: The values of NFR-201–205 are provisionally confirmed as targets (OQ-03). They are measured in the M1 prototype, and values that are not reached or are too loose are reviewed before M2 and added to this ADR.
- **Judgment**: Pass/fail is judged on the local reference machine, and CI only warns about large regressions (09 §5).
- **Addendum** (2026-12-15): NFR-204 (memory) is replaced by the targets of ADR-0039. The limit values of NFR-205 are in ADR-0033.
- **Addendum** (2026-12-16, M1 measurements): On the local reference machine (Ryzen AI 9 HX PRO 375, 64GB memory, NVMe, Windows 11), the release build was measured with `cargo bench -p evoeditor --bench measure`. Terminal output is measured up to building the string, not including the time the terminal takes to draw.

| Scene | Result | Target |
|---|---|---|
| Start with an empty document (NFR-201) | 2.4ms to the first screen. Peak memory 7.1MB | 100ms, 20MB |
| Open 1MB | 9.0ms to the first screen. Peak 14.4MB | 100ms |
| Open 100MB (with lines) (NFR-203) | 12.6ms to the first screen, 0.27 s to finish reading. Peak 142MB | 1.5× + 20MB = 170MB |
| Typing in the middle of 100MB (NFR-202) | 0.4ms to the display model (worst of 20). 1.6ms to build the terminal output string | 16ms |
| 100MB in one line (NFR-205) | 10.8ms to the first screen. First move to the middle of the line 1.0 s, subsequent typing 0.3ms. Peak 142MB | 16ms |
| 1GB (with lines) | 18ms to the first screen, 2.7 s to finish reading. Peak 1214MB | 1.5× + 20MB = 1556MB |
| Long editing (repeated typing, pasting, undo) | Commit size 5–6MB, does not keep growing | Does not keep growing |

  - Conclusion: The target values are not changed. Only the first move to the middle of a very long line exceeds 16ms (because it counts once from the start of the line; addendum to ADR-0033). v0.1 stays as it is, and v0.2's wrap markers shorten it. On 2026-12-17 the user confirmed this as proposed. NFR-201–203 change from "Provisionally confirmed" to "Confirmed".
  - Speed values are results on the local reference machine and are not measured in CI (09 §5).

## ADR-0027 Swap writes the whole text

- **Decision**: The whole text is written to swap atomically (OQ-09). A method that appends a log of changes is not used.
- **Reason**: The recovery procedure is simple; even if part of the swap itself is corrupted, only the whole is lost; and it is easy to test.
- **Impact**: For large files, each write takes time. Whether to lengthen the interval above a certain size or to add a change-log method is considered from v0.2.
- **Addendum** (2026-12-15): How it is written and confidentiality follow ADR-0030.

## ADR-0028 LayoutQuery is passed as an argument of handle

- **Decision**: `LayoutQuery` is not registered with the core; it is passed each time in the arguments (`Env`) of `handle` and `view` (OQ-12).
- **Reason**: The core does not own a measurement implementation, so it stays a state machine. Tests become deterministic just by passing fixed-width measurement, and no lifetime or sharing problems arise.

## ADR-0029 Save procedure and detection of external changes

A1–A3 of the re-review (2026-12-15). The specifics of 04 §5 and 06 §3.3 follow this ADR.

- **Decision (replacement procedure)**:
  - Always pass a backup name (lpBackupFileName) to ReplaceFileW. Delete the backup on success. If it fails with `ERROR_UNABLE_TO_MOVE_REPLACEMENT` without a backup name, the original file is left gone.
  - For each error code (`ERROR_UNABLE_TO_REMOVE_REPLACED`, `ERROR_UNABLE_TO_MOVE_REPLACEMENT`, `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`, etc.), tabulate where and how the original file, temporary file and backup remain, and the message to tell the user (04 §5.3).
  - Do not rely on `REPLACEFILE_WRITE_THROUGH` (Microsoft's documentation says it is "not supported"). After replacing, reopen the resulting file and call FlushFileBuffers.
  - Replacing changes the file's owner to the person who saved it and also changes the file ID. This is stated in the specification.
- **Decision (detection of external changes)**:
  - The values recorded when opening and compared before saving are modification time, size, hash (xxh3) and file ID (NFR-106). FAT32 has only 2-second time precision, and atomic saves by other editors change the ID.
  - Check again through the handle right before replacing. If the old version moved aside by the replacement differs from the record, report that external changes may have been overwritten, and keep the old version without deleting it.
  - The original file having been deleted externally is also treated as an external change.
  - After a successful save, retake the comparison values from the written file. Otherwise the next save wrongly judges "changed externally".
  - The specification states that a small gap still remains between the check and the replacement.
- **Decision (direct writing when replacement is not possible)**:
  - Before writing directly, write a "saving" marker (target path, backup path, hash of the old version, hash of the content to be written) to the per-PC location (ADR-0038), and delete it when done.
  - If the marker remains at the next start, show the difference from the backup and let the user choose whether to restore from the backup.
  - The backup is placed on the same volume. The original file is not truncated first; its length is adjusted after writing.
- **Tests**: Failure injection is done per error code. A test crashes in the middle of direct writing and restores at the next start (09 §2.3).

## ADR-0030 How swap is written, and confidentiality

A4 and A5 of the re-review. Addendum to ADR-0027 (write the whole text).

- **Decision (how it is written)**:
  - The text (ropey) can be cloned in O(1), so when editing pauses, a clone is passed to the swap thread and written. If nothing changed since the last written version, it is not written.
  - On panic or when the console is closed, only the clone already handed over is finished. The half-broken state is not read. The previous good swap is not overwritten; a new one is written under another name and then replaces it.
  - For large files (over the NFR-205 limit), the write interval is lengthened, and writing on abnormal termination is not guaranteed.
- **Decision (confidentiality)**:
  - Swap files and their folder are created with an explicit DACL readable only by the user (inheritance is cut). If the original file is encrypted with EFS, the swap is also encrypted with DPAPI (replaced by ADR-0044: created as an EFS-encrypted file).
  - File patterns for which no swap is written can be specified in the settings. Defaults are `.env`, `*.pem`, `*.key`, `*.kdbx` and so on.
  - The swap file name is a hash of the original path (the path is not exposed in plain text).
  - When recovery is declined, the swap is deleted immediately. Old swaps past their expiry (draft: 30 days) are reported and deleted at startup.
  - Whether another process is editing is judged by the pair of process ID and process creation time (IDs are reused).
  - Swaps are not carried along (ADR-0038).

## ADR-0031 Do not send control characters to the terminal

A6 of the re-review.

- **Decision**:
  - Strings in the display model (text spans, virtual characters, shell messages) contain no control characters (C0, C1, DEL). Control characters in the text are shown as virtual characters of the form `^[` or `<U+001B>` with a dedicated decoration (`ControlChar`).
  - evo-tui checks every character again right before writing to the terminal (defense in depth). File names, OS error messages, search field strings, and future LSP and Git messages go through the same path.
  - Bidirectional text control characters (Trojan Source, CVE-2021-42574) and zero-width characters are made visible by default.
  - Display rules for tab width, control characters and zero-width characters are defined in the table in 05 §4.
- **Reason**: Sending ESC and the like from the text straight to the terminal allows display spoofing, rewriting the clipboard via OSC 52, fake links and so on.

## ADR-0032 Loading is streamed in chunks

A7 of the re-review. The specifics of 04 §4 follow this ADR.

- **Decision**:
  - Loading is done in chunks (1–4MB). The text is assembled with ropey's RopeBuilder while converting with encoding_rs's Decoder, and the round-trip check (convert back and compare) and hash calculation are also done per chunk. No copy of the original bytes or the whole text is kept.
  - Until loading and the round-trip check finish, save, save as and swap are forbidden (to prevent accidents that overwrite and truncate with partial content). If the original file's size or time changes during loading, it is aborted and a reload is recommended.
  - Order of encoding detection: BOM → infer BOM-less UTF-16 from the arrangement of NULs → whether it is valid UTF-8 → chardetng (judged from part of the start; confirm if it returns something other than a Japanese encoding). The conditions for judging that it is not text are written in 04 §4.
  - "Reopen the original bytes with another encoding" and "change the encoding of the next save" are separate operations. When reopening with unsaved edits, confirm. Warn when detection confidence is low.
  - The "file size" that is the basis for memory criteria such as NFR-204 is the size after conversion to UTF-8.

## ADR-0033 Limits for very long lines and large files

A8 of the re-review.

- **Decision**:
  - The display model can handle part of a logical line (a byte range). The scroll anchor can also hold a position within a line. evo-layout has markers (pairs of display line number and byte position at fixed byte intervals) from which wrapping can be computed partway.
  - The NFR-205 limits are a 10MB file and 100,000 bytes per line (reviewed after measuring in M1, the same treatment as ADR-0026). For files and lines over the limits, decorations are reduced, wrap computation is limited to the visible range, and the swap interval is lengthened (ADR-0030). From v0.2, parsing and LSP are also stopped.
  - "A 100MB file in one line" is added to the benchmarks of 09 §5.
- **Addendum** (2026-12-16, M1 implementation): v0.1 does not wrap, so the markers were implemented as "display column" markers. For lines of 32KB or more, (byte position, display column, grapheme count) is kept every 8KB, and the cursor column, up/down movement, the start of drawing when scrolled horizontally, and the status display column are counted from the nearest marker. On edits, only the markers after the changed position are discarded. Grapheme segmentation is done on 64KB strings. For a 100MB single-line file, the first move to the middle of the line took about 1 second (building markers), and subsequent typing was under 1ms (addendum to ADR-0026).
- **Addendum** (2026-12-17, record of the v0.2 implementation): Wrapping keeps no display line markers; very long lines are cut every 16KB, and display lines are computed only within each cut (05 §4.5). Display column markers are built in advance by a job after loading for lines of 256KB or more (up to the first 4 lines; only with fixed-width measurement; stopped when the document is closed). If edited while building, they are discarded. Measured in the working container (4 cores): for a 100MB single-line file, about 4 seconds after loading until the markers are ready (built in the background, so operation does not stop). After that, the first move to the middle takes 0.5ms without wrapping and 18–21ms with wrapping. Page Up takes 18ms. Moving to the middle before the markers are ready takes about 2 seconds, as in v0.1. Remeasure on real hardware (Windows), and the part that does not reach 16ms is tightened in v0.3 (draft).
- **Addendum** (2026-12-18): Not highlighting documents over 10MB does not change with v0.4.2's basic highlighting (ADR-0058). Lines over 100,000 bytes are not highlighted, only those lines, even with basic highlighting.

## ADR-0034 Paste input on Windows

A9 of the re-review. Addendum to ADR-0019.

- **Decision**: crossterm reads input with the console API on Windows, so it very likely does not support bracketed paste. Check on real hardware at the start of M1. If it cannot be used, receive VT input with `ENABLE_VIRTUAL_TERMINAL_INPUT` and have the `Terminal` implementation in evo-platform interpret it, including bracketed paste, by itself (the concrete form of ADR-0019's "replace missing parts with our own").
- **Note**: Switching to VT input creates key combinations that cannot be distinguished, such as Ctrl+H and Backspace. This is included in the M1 checks, and the default key bindings are reviewed if needed.
- **Reason**: If a paste arrives as keystrokes one character at a time, a 1MB paste becomes about a million operations, and undo is split finely.
- **Addendum** (2026-12-16): crossterm 0.29 does not emit `Paste` on Windows (checked in the source). So the Windows `Terminal` does not use crossterm; it reads the sequences received with `ENABLE_VIRTUAL_TERMINAL_INPUT` with evo-platform's own interpreter (`vt`). To support pressing and releasing Alt alone (the menu in 05 §3.3) and distinguishing Ctrl+H from Backspace, win32-input-mode (`CSI ? 9001 h`) is also requested, and if it arrives those sequences are interpreted too. On terminals where it does not arrive, Ctrl+H cannot be distinguished from Backspace, and F10 replaces the Alt-only operation. Which one arrives is included in the real-hardware checks (docs/manual-checks.md). Other than Windows, crossterm is used for now (type checks only).

## ADR-0035 Structure and data flow

A10 of the re-review. The specifics of 02 §1, §3, §4 and 05 §2, §6 follow this ADR.

- **Decision (loop and assembly)**: evo-ui has the trait `Host` (`handle`, `view`, `shell`), the entry point seen from the frontend. evo-app implements it. evo-tui and evo-gui depend on `Host` (and evo-layout, evo-platform, and evo-i18n for translation), not on evo-core or evo-app. evo-app does not depend on evo-tui. Assembly is done in bins.
- **Decision (unit of the core)**: The core holds one whole workspace. `Document` (text, undo, save state, version number) and `View` (selections, scroll anchor, sticky column) are separate, each held by ID. The core also holds input focus. When the same document is shown split, each view can have its own cursor. Undo is per document.
- **Decision (where Env lives)**: The traits `Env` and `LayoutQuery` live in evo-core (measurement types in evo-layout) and are not serialized as boundary types (ADR-0028).
- **Decision (splitting effects)**: Effects for the frontend (redraw, clipboard, notices, quit) live in evo-ui. Effects for services (jobs and their results, carrying copies of the text) live in evo-core and are executed by evo-app. The boundary version number protects only those for the frontend.
- **Decision (data flow)**:
  - Documents have a monotonically increasing version number. Jobs receive an immutable copy of the text (an O(1) clone of ropey).
  - Job results carry the version number they are based on. If it is old, the core maps positions with the change set or discards the result.
  - The change set of "replace all" is built by the search job, and the core only applies it once.
  - The loop processes all accumulated input and then draws once. Redraw effects are combined into once per frame.
- **Decision (first crates)**: evo-platform is added to the crates built first, making six (evo-text, evo-ui, evo-core, evo-tui, evo-platform, evo-testkit). ADR-0045 also made evo-app independent from the start, making seven. This is to follow the rule of confining crossterm and windows-sys to evo-platform from day one.

## ADR-0036 Specification of v0.1 operations

A11 of the re-review. The specifics are defined in the default key binding table of 05 §3 and the sections on startup and opening in 04.

- **Default key bindings** (following common Windows editors. Opening the menu with Alt alone was revised by ADR-0046 to "check in M1; if it does not work, F10 only"): Save Ctrl+S, Save as Ctrl+Shift+S, Open Ctrl+O, undo Ctrl+Z, redo Ctrl+Y and Ctrl+Shift+Z, Find Ctrl+F, Replace Ctrl+H, next and previous match F3 and Shift+F3, Select all Ctrl+A, Copy Ctrl+C (does nothing without a selection), Cut Ctrl+X, Paste Ctrl+V, Menu F10 and Alt, Help F1, Quit Ctrl+Q. Key bindings can be changed in the settings.
- **Command line**: Files passed as arguments are opened (v0.1 has no tabs, so only the first is opened and the rest are reported). `--version`, `--help`, `--encoding <name>`, `--log`. Without arguments, it starts with a new empty document.
- **Open**: A path that does not exist is opened as a new file and created when saved. For folders, missing permissions or locks by another process, the reason is reported and it is not opened.
- **Encoding of new files**: UTF-8 without BOM (line break CRLF per ADR-0022).
- **Line break rules**: Existing files without any line break use the same default as new files (CRLF). When the counts per kind are equal, choose in the order CRLF, LF, CR. Line breaks in pasted strings are also adapted to the document's line break by the same rules (supplement to ADR-0022).
- **Quit**: If there are unsaved documents, the user chooses "Save / Don't save / Cancel". If saving fails, it does not quit.
- **Settings**: NFR-501 and NFR-502 are put in the v0.1 scope (addendum to ADR-0020). The v0.1 setting keys are (the full list is in ADR-0046 and 06 §6.4) the default line break, East Asian ambiguous width, tab width, the undo limit, the swap interval and patterns for which no swap is written, the display language, and key bindings. The location is ADR-0041 (the per-PC location is ADR-0038).
- **Editing keys**: The defaults for cursor movement, selection, deletion, new line and indent are as in the table of 05 §3.3 (added 2026-12-15).
- **Log**: Not written by default. Written to the per-PC location (ADR-0038) only with `--log`. Text, tokens and HTTP headers are not written (tokens are wrapped in a type that cannot be written).
- **Display language**: Japanese and English from v0.1. Chosen by the OS language and changeable in the settings (ADR-0012).

## ADR-0037 Version numbers and branch operation

A12 of the re-review. The specifics of the "development branch" in ADR-0002.

- **Decision**:
  - The development branch is main. Until v0.1 is published, commit directly to main; after it is made public, go through PRs.
  - Version numbers are SemVer, and the versions of the workspace crates are aligned together. Tags are `vX.Y.Z`. The paid edition references the public side by these tags (ADR-0002).
  - The boundary version number (CONTRACT_VERSION) is split into major and minor. Raise major for incompatible changes and minor for additions.
- **Addendum** (2026-12-15): The concrete branch and release flow is ADR-0047.

## ADR-0038 Installer and portable editions

D1 of the re-review, and the user's instruction of 2026-12-15.

- **Note**: The parts related to the installer edition were replaced by ADR-0041 (portable edition only for now).
- **Decision**: There are two kinds of distribution, installer and portable, and both are released from v0.1. There is one executable, and the mode is decided at startup. If `evoeditor-config\` exists next to the executable, it runs as the portable edition; otherwise as the installer edition.

| Item | Installer edition | Portable edition |
|---|---|---|
| Settings, key bindings, themes, list of trusted workspaces | `%APPDATA%\evoeditor\` | `evoeditor-config\` next to the executable |
| Swap, saving markers, logs, caches | `%LOCALAPPDATA%\evoeditor\` | Same (not carried along) |
| GitHub token | OS credential store | Same |
| Location of the executable | Per-user installation (`%LOCALAPPDATA%\Programs\evoeditor\`; no administrator rights needed) | Extract the zip anywhere |

- **Details**:
  - The portable zip contains an empty `evoeditor-config\`.
  - `--version` and help show the mode and the settings location.
  - When the portable edition is placed where it cannot write, a warning is shown and it runs reading settings only. It does not silently switch to the installer edition's location.
  - The settings format is the same for both, and copying the folder contents moves between them. Settings files are written atomically (the same procedure as ADR-0029).
  - The paid edition uses `evoeditor-pro-config\` and `%APPDATA%\evoeditor-pro\`, and the per-PC location is `%LOCALAPPDATA%\evoeditor-pro\`.
- **Reason**: The portable edition lets settings be carried to another PC. Swaps and logs contain text being edited and records of operations, so carrying them on a USB stick would leak them, and they could not be restored when it is unplugged. Tokens must not leak along with a copied folder.
- **Impact**: Building an installer, uninstalling, keeping settings across upgrades, and handling the SmartScreen warning for unsigned installers (OQ-15) are added to the v0.1 work. The tool for building the installer is OQ-19. Locations on Linux and macOS are OQ-20.

## ADR-0039 Minimize memory

D2 of the re-review, and the user's instruction of 2026-12-15.

- **Decision (principle)**: Memory is minimized as far as the speed targets (NFR-2xx) can be met. Caches kept for speed always have a limit, and the limit can be changed in the settings.
- **Decision (specifics)**:
  - The text is held in ropey, with no copy of the original bytes or the whole text (ADR-0032). Jobs and swap receive clones sharing the tree (ADR-0030, ADR-0035).
  - The internal encoding is UTF-8. Japanese-heavy Shift_JIS becomes about 1.5 times larger in UTF-8, but search, regular expressions and tree-sitter all assume UTF-8, so keeping the original encoding is not adopted.
  - Undo is held as change sets, and the oldest history is discarded when the count or byte limit is exceeded.
  - The display model and wrapping are built only for the visible range. Caches such as wrapping hold at most a few screens.
  - The regular expression engine's caches have a limit. Copies for searches that ignore full-width/half-width differences are built and discarded per chunk.
  - Memory of closed documents is returned immediately. Tests check that it does not keep growing during long use.
  - The standard memory allocator is used. Allocators focused on speed (mimalloc, etc.) increase usage, so they are used only when measurements show they are needed.
- **Decision (targets)**: The TUI started with an empty document uses 20MB or less. Right after opening a file, about 1.5 times the UTF-8 size + 20MB or less (replaces NFR-204). Both are measured and reviewed in M1 (the same treatment as ADR-0026).

## ADR-0040 Policy in preparation for extensions

B1–B9 of the re-review. Only the policy is decided; details are worked out before v0.2.

- **Commands and key bindings**: There is a command registry. IDs are namespaced (e.g. `edit.undo`; the paid edition uses `pro.*`). The registry holds the name shown in the palette (message ID), category and enable conditions. Key bindings are in TOML and can have context conditions. The paid edition registers commands and key bindings through extension points. IDs unknown to the core are passed to evo-app's extensions (replaced by ADR-0045: there is one registry in the core, and only running IDs registered by extensions is left to evo-app).
- **Extension points**: evo-app's extension points are defined as a list of traits (commands, views, jobs, shell panes). The paid edition's screens are expressed only with the public side's generic elements (named decorations, panels, floating elements, blocks between lines), and the paid edition's concepts are not put into the public side's types.
- **Views showing multiple documents**: Side-by-side diff and three-way merge are expressed as composite views with multiple source documents, and scrolling is held in aligned lines.
- **Unrequested notifications** (called "shell notifications" from ADR-0045): there are events passing LSP diagnostics, file watching, Git status changes and job progress to the core.
- **Layering of settings**: Layered in the order default, user, workspace, per language. `pro.*` keys do not cause warnings in the free edition. Among workspace settings, keys that require trust are shown separately (NFR-302).
- **Public API the paid edition may use**: Limited to evo-ui, evo-app's extension points, and explicitly designated types in evo-core. Boundary enumerations have `#[non_exhaustive]`, and the public side's CI runs cargo-semver-checks.
- **Speed design**: The breakdown of 16ms (draft: core 4ms, wrapping 3ms, diff and output 5ms), caching wrap results (invalidated by line version numbers), terminal output (once per frame, synchronized output to prevent flicker), startup time measured until the first screen is drawn, and reload change sets as minimal line-level diffs.
- **Security**: External executables are resolved to absolute paths before launching. In untrusted repositories, Git settings (hooks, fsmonitor, etc.) are not executed. Modelines are not interpreted. Original files are kept before migrating settings. GitHub tokens are requested with minimal permissions, not embedded in remote URLs, and deleted on sign-out.
- **Plugins**: Not added until v1.0. However, extension points keep the form of exchanging serializable boundary types and command IDs, so they can be opened up later with WASM or similar.
- **Addendum** (2026-12-17): What is worked out before v0.2 is narrowed to three: multi-document views, the command registry, and shell notifications (the file watching part). Extension points, public API and layering of settings are deferred (ADR-0052).

## ADR-0041 Release only the portable edition for now

- **Decision** (2026-12-15, user instruction): The installer edition is on hold until the user instructs otherwise. For now, only the portable edition (zip) is released. This ADR replaces the parts of ADR-0038 related to the installer edition (settings in `%APPDATA%\evoeditor\`, the installer, releasing both from v0.1).
- **Behavior**:
  - Settings are always in `evoeditor-config\` next to the executable. The handling of the per-PC location (`%LOCALAPPDATA%\evoeditor\`) stays as in ADR-0038 (swap, saving markers, logs and caches are not carried along).
  - If `evoeditor-config\` does not exist, it is created at startup (the zip contains an empty folder). Where it cannot be created or written, a warning is shown and it runs with the default settings and whatever settings can be read, without saving settings. It does not silently switch to another location.
  - `--version` and help show the settings location.
- **Preparing for the future**: Locations are decided only by `Dirs` in evo-platform. When the installer edition is added, it should be enough to add the mode detection to `Dirs`.
- **Impact**: Building an installer is removed from the v0.1 work. OQ-19 (installer tool) is put on hold.
- **Addendum** (2026-12-23, ADR-0091): On Linux, deb and rpm packages are also released from v0.6.12. The Windows installer edition stays on hold.
- **Addendum** (2026-12-30, ADR-0110): The hold on the installed version for Windows is lifted, and it is released from v0.6.28. The behavior of the portable edition stays as in this ADR.

## ADR-0042 Keep working data and build output outside the repository

- **Decision** (2026-12-15, user instruction): Only the minimum necessary files are placed in the project folder. Files managed by Git are also kept to the minimum. Test data, working data and build output (`target`) are placed in `tmp\` at the same level as the project folder.
- **Layout** (example on the local PC):

| Location | Content |
|---|---|
| `E:\sources\evoeditor\` | The public repository (minimum necessary) |
| `E:\sources\evoeditor-pro\` | The paid edition's repository (minimum necessary) |
| `E:\sources\.cargo\config.toml` | Local-only Cargo settings that apply to both repositories. Not managed by Git |
| `E:\sources\tmp\target\` | Build output. Shared by both repositories (the same dependencies are not built twice) |
| `E:\sources\tmp\evoeditor\` | The public side's working data: fuzz corpora and found inputs, large files generated by benchmarks, files tests create on the real file system |
| `E:\sources\tmp\evoeditor-pro\` | The paid edition's working data |

- **Mechanism**: Cargo also reads `.cargo\config.toml` in parent folders, so the following is written in `E:\sources\.cargo\config.toml` outside the repositories. No Cargo settings file is placed in the repositories.
  - `[build] target-dir = "tmp/target"` (a path relative to `E:\sources\`, where this settings file is)
  - `[env] EVO_TMP = { value = "tmp/evoeditor", relative = true }`. Tests and benchmarks create working files under `EVO_TMP`. Without this setting (CI, etc.), they are created under the OS temporary folder.
  - The `[patch]` with which the paid edition replaces the public side with local paths is also written here (ADR-0002's "uncommitted settings" become settings outside the repository).
- **What goes in the repository**: Sources, `Cargo.toml`, `Cargo.lock` (so the executable can be reproduced), `rust-toolchain.toml`, docs, licenses and README, CI definitions, `deny.toml`, what tests need as expected values (insta snapshots, small reproduction inputs found by fuzzing), `.gitignore`. CONTRIBUTING.md, TRADEMARKS.md and SECURITY.md are added before publishing (07 §7).
- **What does not go in the repository**: `target`, fuzz corpora and artifacts, generated test data, benchmark results, working records of manual checks, files created by editors and the OS. `.gitignore` has only the minimum lines to catch anything missed (`/target`, `/fuzz/corpus`, `/fuzz/artifacts`, etc.).
- **CI**: CI is self-contained within the repository and uses the OS temporary folder when `EVO_TMP` is not set.
- **Addendum** (2026-12-16, user instruction): The key rules to follow every time in AI work are placed in `CLAUDE.md` and managed in the repository (both repositories). Personal settings (choice of models, how discussions proceed, local layout) are placed in `CLAUDE.local.md` and excluded with `.gitignore`.
- **Addendum** (2026-12-20, ADR-0073): The Japanese entry documents (`README.ja.md`, `CONTRIBUTING.ja.md`, `SECURITY.ja.md`) and the English translations of docs (`docs/en/`) are placed in the repository.
- **Addendum** (2026-12-30, ADR-0108): The icon shown in the README (`.github/icon.svg`) is placed in the repository.

## ADR-0043 Prepare for AI integration and operation from external agents

The user's request of 2026-12-15 (AI code completion and code generation, and operation from external agents, are planned for the future).

- **Decision (only the types from v0.1)**: The following four, which would be breaking (major) changes to the boundary types if added later, are put into the v0.1 core and boundary as types. The features are not built.
  1. **Origin of edits**: Change sets carry their origin (user, AI, external agent, LSP, external file change). Used for undo grouping, marking ranges changed by AI, and operation logs.
  2. **Showing suggestions**: Completion candidates are expressed with virtual characters and the `Suggestion` decoration (the same mechanism as IME uncommitted text). Candidates carry the version number they are based on and are discarded if old. Multi-file or large generations do not rewrite the text directly; they are shown in a diff view (ADR-0011) and accepted hunk by hunk.
  3. **Semantic queries**: Separate from the display model, the core has read-only queries (text range, selection, open documents, diagnostics, symbols, project files). Results carry the version number.
  4. **Self-describing commands**: The command registry (ADR-0040) holds descriptions and argument schemas (JSON Schema), in a form that can be listed and run from outside. Key operations and external operations go through the same command path.
- **Decision (features added later)**:
  - Entry point for external operation: Disabled by default. JSON-RPC is received over a local-only channel (stdio, or a named pipe usable only by the user), so that external agents can operate it as an MCP server. ACP lets agents be driven from the editor. The official MCP Rust SDK (rmcp) requires tokio, so it is not used; JSON-RPC is built thinly by ourselves, using types from the official schema. If a conversion that needs tokio becomes necessary, it is split into a small bridge in a separate process (keeping the allow list of ADR-0007 and the policy of not using tokio).
  - Permissions: Split into levels: read only / suggest only / apply edits / save / run commands, linked to workspace trust (NFR-302). Confidential files matching the patterns for which no swap is written (ADR-0030) are not passed to AI or outside. External agents do not write files directly; they save through the editor (always going through the procedure of ADR-0029). Save, replace all and external commands are confirmed with the user. An operation log (without text) is kept. When editing at the same time as the user, conflicts are detected by version numbers.
  - Connection to AI services: The connection target can be swapped via a trait (cloud APIs, local LLMs). No communication by default (NFR-301). API keys are kept in the OS credential store. The user can check what is sent, and anything matching confidential patterns is not sent. Streaming responses are handled with ureq and threads (no tokio).
  - Headless start: `--headless` starts without a screen and opens only the entry point (easy to build since there is a Host).
- **Decision (a structure that can go to either the free or paid edition)**: How to split is on hold until implementation (OQ-21). To avoid rebuilding whichever is chosen, the following is kept.
  - Only the four generic types above go into the core and boundary. They are needed by either edition, so they are on the public side.
  - AI and external operation features are independent crates (candidates: evo-ai = connection targets and mediation of completion and generation, evo-automation = entry point, permissions, JSON-RPC), built in through evo-app's extension points (ADR-0040).
  - These crates depend only on the public API the paid edition may use (ADR-0040). Then the crates can be placed in either the public or the paid repository without changing their contents, and inclusion is decided only by whether bins registers them.
  - Screens are expressed with generic elements (named decorations, panels, floating elements, blocks between lines), and AI concepts are not put into the public side's types.
- **Addendum** (2026-12-26): The hold on how to split is lifted. AI integration and external operation all go only into the paid edition (ADR-0102). The four types above stay on the public side.

## ADR-0044 Safety reinforcements (consistency re-review G1)

G1 (10 items) of the consistency re-review of 2026-12-15. Approved by the user as recommended. Adds to ADR-0023 (undo limit), 0029, 0030, 0032, 0033 and 0039.

- **Decision (conditions for deleting swap)**: A swap is deleted only when the saved version is the same as or newer than the version written to the swap. Deletion is requested from the swap thread and ordered with writes (not deleted while being written, and no old version written after deletion).
- **Decision (multiple processes)**: Swaps of live processes are excluded from recovery candidates at startup. Swap names include a per-process identifier (process ID and creation time). If the same file is opened in two processes, a warning is shown and the one opened later opens read-only (editable if the user says so explicitly).
- **Decision (leftover temporary files)**: Before reading settings and when opening the user's files, temporary files (`.tmp`) and backups (`.bak`) left in the middle of the procedure are looked for, and together with the "saving" marker of ADR-0029, the user chooses whether to restore. It is stated that replacement is not guaranteed to be atomic on FAT and exFAT.
- **Decision (undo limit)**: Even when the limit is exceeded, the last single operation is always kept (to avoid being unable to undo right after a large paste).
- **Decision (save order)**: Only one save job runs per document, and a second one waits. "The point of saving" is recorded as a position in the undo history (step 10 of 04 §5.1). Even if editing continues during a save, the modified judgment does not drift.
- **Decision (writing settings and swap)**: A version of the write procedure that does not ask the user is prepared and used for settings and swap (if replacement fails, the original is kept and only a record is made). Settings are re-read right before writing and changes are merged before writing (so edits by other processes or by hand are not lost).
- **Decision (swap encryption)**: If the original file is encrypted with EFS, the swap is also created as an EFS-encrypted file (not DPAPI; replaces ADR-0030). When swap cannot be written, this is reported in the status display.
- **Decision (unnamed documents)**: Swaps of unnamed documents get random names. After save as, the old swap is deleted. If the given name matches a confidential pattern (ADR-0030), the swap is deleted immediately and not written afterward.
- **Decision (when to take hashes)**: Hashes are compared in external change detection only on file systems with coarse times (FAT, etc.) and right before saving. They are not taken when returning to the screen (Focus). On file systems where file IDs cannot be trusted (network drives, etc.), IDs are not compared.
- **Decision (memory estimate)**: In addition to the target right after opening (ADR-0039), an estimate for continued editing is given (text × 1.5 + 20MB + undo limit + cache limits). The limit values are reviewed with every version bump.
- **Addendum (2026-12-16, implementation)**: So that "the same file opened in two processes" can be detected even without a swap, an empty "open marker" (`<path prefix>-<process ID>-<creation time>.open`) is placed in the swap location when opening, and used for the judgment. The marker is deleted at exit and at the next startup (for processes that ended). This is a fix made after terminal tests (ADR-0050) showed it could not be detected before editing.

## ADR-0045 Structural reinforcements for extensions and AI integration (consistency re-review G2)

G2 (6 items) of the consistency re-review of 2026-12-15. Approved by the user as recommended. Adds to ADR-0035, 0040 and 0043.

- **Decision (command callers)**: Commands carry their origin (ADR-0043) and caller (key, palette, external, extension). The ID and type of `edit.apply`, the command that applies a change set from outside (it receives a change set and the version number it is based on, and refuses if the version is old), are reserved in v0.1.
- **Decision (entry crate)**: The public API that the paid edition, evo-ai and evo-automation may use is re-exported from one crate (tentative name evo-api). Its content includes evo-ui's boundary types, evo-app's extension points, evo-text's change sets, evo-diff, evo-vcs, evo-platform's traits, and evo-layout and evo-i18n used by frontends. These crates depend only on evo-api. The paid edition's GUI (evo-gui) is a frontend, so among the crates evo-api re-exports, it uses only those for frontends (evo-ui, evo-layout, evo-i18n, evo-platform) and not evo-app's extension points (ADR-0035). cargo-semver-checks targets evo-api (making ADR-0040's "public API the paid edition may use" concrete).
- **Decision (added extension points)**: The following two are added to the extension points (ADR-0040).
  - External input source: passes input (commands) to the core and receives results (command results, query results). Wakes the core with a Waker.
  - Decoration provider: passes named decorations, virtual characters and blocks between lines.
  - Extensions can call semantic queries (05 §3.2.1).
- **Decision (one command registry)**: There is only one command registry, in the core. Extensions register names and argument schemas in the registry. Only execution is left to evo-app (limiting ADR-0040's "IDs unknown to the core are passed to evo-app's extensions" to running registered IDs).
- **Decision (evo-app independent from M1)**: evo-app is an independent crate from the start (seven crates at first). The GUI prototype is placed outside the public workspace.
- **Decision (details)**:
  - evo-ai and evo-automation are added to the layer table (02 §4) (above evo-api, below bins).
  - The loop for `--headless` is in bins and does not use evo-tui.
  - For command arguments, a JSON-like value type is placed in evo-ui (not depending on serde_json).
  - A trait for listening for external connections (named pipes, stdio) is placed in evo-platform.
  - The word "notification" is split: displays to the user are Notice, the signal that wakes the core is Waker's notify, and unrequested external changes are called shell notifications (ADR-0040's "unrequested notifications").

## ADR-0046 Fill in specifications missing for v0.1 (consistency re-review G3)

G3 (10 items) of the consistency re-review of 2026-12-15. Approved by the user as recommended. Partly revises ADR-0020 (exclusion of diff) and ADR-0036 (Alt default, setting keys).

- **Settings file**: `evoeditor-config\config.toml`. Keys and defaults follow the table in 06 (`version`=1, `editor.eol_default`="crlf", `editor.tab_width`=4, `editor.insert_spaces`=false, `display.ambiguous_width`="narrow", `display.show_bidi_controls`=true, `display.show_zero_width`=true, `undo.max_entries`=10000, `undo.max_bytes`="64MB", `swap.delay_ms`=2000, `swap.exclude`, `swap.expire_days`=30, `swap.large_interval_s`=30, `cache.layout_screens`=4, `cache.regex_bytes`="8MB", `ui.language`="auto"). It is written only for the initial template and format migration. v0.1 does not re-read while running; changes apply on restart. Unknown keys are warned about and ignored (except `pro.*`).
- **Commands and key bindings**: The v0.1 command IDs are fixed, and commands without keys (`file.reopen_with_encoding`, `file.set_save_encoding`, `file.reload`, `file.cancel_load`, `file.set_eol`) can also be used from the palette and menus. Key bindings are `[[bind]]` entries (`key`, `command`, `when`, `args`) in `evoeditor-config\keymap.toml`. There are four contexts: `editor`, `input`, `confirm`, `menu`. User bindings are layered over the defaults, and `command = ""` removes a default.
- **v0.1 diff**: Two files, or a buffer and its saved content, are compared line by line in a read-only temporary view and shown with `DiffLine` decorations (imara-diff). Intra-line differences, hunk operations and side-by-side display are in v0.2. Built before M2's search and replace.
- **While loading (part of OQ-11)**: In v0.1, documents are read-only until loading finishes. The path that builds the first screen from the first chunk is built separately from assembling the text. Whether to allow editing while loading is decided by measurement at the end of M1 (OQ-11 keeps only this point). (Addendum: ADR-0051 confirmed that v0.1 stays read-only.)
- **Startup order**: Read arguments (`--version` and `--help` are printed here and exit without creating folders) → panic hook and Ctrl+C / close handling → terminal check (conhost warning) → check and create `evoeditor-config\`, check leftover temporary files (ADR-0044), read settings → per-PC location and log → "saving" markers, then swaps → open files from arguments (if the same as a recovery candidate, ask first) → first screen.
- **Multilingual messages**: Placed in `locales/ja/*.ftl` and `locales/en/*.ftl` of evo-i18n and embedded in the executable. Message IDs are `area-item-detail`. If not found, it falls back to English. CI checks that Japanese and English keys match. bins decides the language (setting, otherwise the OS language) and passes it to evo-tui. `--help` is printed in the OS language.
- **Menus and display**: Menus are File / Edit / Search / View / Help. Items and the F1 help are built from the command registry and key bindings. The status display shows the file name (or New), modified, encoding and BOM, line break, read-only or loading, a warning when the confidence of encoding detection is low, and the cursor position. Default colors are made with the terminal's 16 colors, and 24-bit color is used when available (the theme format OQ-13 is v0.2. The default color scheme was revised by ADR-0059). Whether the menu can be opened with the Alt key alone is checked in M1.
- **Search and replace**: Toggle case sensitivity, whole word and regular expressions (regex and regex-cursor). `^` and `$` match at any line end of CR, LF or CRLF, and `.` does not match line breaks. Multi-line matches are allowed, and `\n` in a pattern matches any line break in the document. Replacement supports `$1`, `${name}` and `$$`. Line breaks in the replacement string are adapted to the document's line break. Searching wraps from the end to the start and reports this in the status display. Replace all is grouped into one undo. The number of matches has a limit. fancy-regex is not included in v0.1. (Addendum 2026-12-16: the match limit is 100,000. ADR-0048)
- **Dependencies and Rust version**: v0.1 dependencies and versions follow the table in 07 (checked on crates.io on 2026-12-15). Arguments use lexopt, logs use log and our own file output, settings use toml (toml_edit only when keeping comments during migration), and character segmentation and width use unicode-segmentation and unicode-width. `rust-toolchain.toml` pins 1.97, and the MSRV is 1.88 or later (required by encoding_rs and proptest). xxhash-rust's BSL-1.0 is added to the allow list in deny.toml.
- **CI**: 09 §4 is the only authoritative source for CI. fmt, clippy, tests on Windows, layer dependency checks (xtask), checks that windows-sys and crossterm are not used outside evo-platform, checks for VCRUNTIME dependency, cargo-deny and cargo-about, only cargo check on Linux, the release job (zip, SHA256SUMS; v0.1 is not code-signed, ADR-0051), and cargo-semver-checks targeting evo-api, enabled after v0.1 is published.
- **Addendum** (2026-12-18): The proposals to raise the MSRV to 1.91 and to run all tests in CI on Linux too were decided in ADR-0054 (1.91; Linux tests are added in the v0.3 foundation).
- **Addendum** (2026-12-31): The pinned toolchain was raised from 1.97 to 1.101 (ADR-0112).

## ADR-0047 Branch and release flow

- **Decision** (2026-12-15, user decision; the specifics of ADR-0037):
  - **Branches**: The only long-lived branch is main; there is no develop. Development is solo and releases are marked with tags, so keeping main and develop in sync is not worth the effort.
  - **Until v0.1**: Commit directly to main. At milestone boundaries (M0–M3), tag `v0.1.0-alpha.N` as local markers. Builds of these tags are not published.
  - **Release units**: Feature releases are in minor units (v0.1, v0.2, …). Re-releases with bug fixes after a release raise patch by one (v0.1.1, v0.1.2, …). There is no fixed cycle; release when a milestone is finished. Security fixes are released immediately.
  - **Release procedure**: Pass the pre-publication checks (07 §7) → align versions and tag `vX.Y.Z` → the CI release job (09 §4) creates a draft in GitHub Releases → check the zip locally and then publish. At v0.1.0, the repository is also made public (ADR-0017).
  - **After publishing**: main is protected, and changes are accepted via PRs (DCO check, squash merge). Working branches are `feat/…` and `fix/…`.
  - **Branches for fix releases**: Fixes go into main and are tagged. Only when main already has the next minor's changes, `release/X.Y` is created from the release tag, the fix is brought in, and a patch is released.
  - **Change records**: No CHANGELOG.md; only the release notes on GitHub Releases (the policy of ADR-0042 to minimize files).
  - **Paid edition**: Has its own version numbers separate from the public side. The public side tag it was built from is written in the About screen and release notes. Released after the public side's release and distributed from the sales site.
- **Addendum** (2026-12-18): Besides bug fixes, a patch may also include internal rework that does not change behavior as seen by users, only when the user decides so. The first example is v0.4.1 (ADR-0057).
- **Addendum** (2026-12-18): A patch may also include small feature additions that do not change the boundary types (`CONTRACT_VERSION`) or the settings format, only when the user decides so. The first example is v0.4.2 (ADR-0058). It is released before main gets the next minor's changes.
- **Addendum** (2026-12-19): The change of the default color scheme and the vertical scrollbar (ADR-0059, ADR-0060) are also released this way as v0.4.3 (decided by the user).
- **Addendum** (2026-12-19): Open by file name (ADR-0061), go to line and line operations (ADR-0062), and session restore (ADR-0063) are also released this way as v0.4.4, v0.4.5 and v0.4.6 (decided by the user). Adding setting keys is regarded as not changing the settings format if the default values keep the previous behavior and the settings file's `version` is not raised. Implementation of v0.5 starts after v0.4.6 is released.

## ADR-0048 Four points decided before implementation

On 2026-12-16, before starting implementation, the user approved these as recommended. They supplement ADR-0046 (match limit), 05 §3.3 and 04 §8.5 (changing the line break kind), 02 §1 (where settings and argument parsing live), and 08 §3 (the M1 GUI prototype).

- **Decision (search match limit)**: The limit is 100,000 matches and is not a setting key in v0.1. Search stops counting at the limit and shows "100,000 or more". Moving to the next and previous match still works. If matches exceed the limit, replace all replaces nothing and reports why (no partial replacement is left).
  - Options not chosen: 10,000 (not enough for large files such as logs). No limit for replace all (the change set and memory would grow without bound).
- **Decision (changing the line break kind, `file.set_eol`)**: Change the line break for new input and ask "Also unify existing line breaks / Change only new line breaks / Cancel" (as in 05 §3.3). Unifying is one edit that changes only line breaks and can be undone with one undo. 04 §8.5's "existing line breaks are not rewritten" excludes the case where the user chooses to unify with `file.set_eol`.
  - Option not chosen: Leave existing line breaks and change only new ones (there would be no way to fix files with mixed line breaks).
  - Addition (2026-12-26): the question was replaced by ADR-0100. Choosing a kind unifies the whole file without asking.
- **Decision (where settings and argument parsing live)**: No new crate is created.
  - evo-core: types and defaults of settings and key bindings, parsing key strings such as `"ctrl+s"` (no external crates).
  - evo-app: reading the TOML of `config.toml` and `keymap.toml`, warnings for unknown keys and invalid values, writing the initial template (toml, serde).
  - bins: command line parsing (lexopt).
  - Option not chosen: A dedicated crate for reading settings (evo-config) (small in v0.1, not worth adding to the layer table).
- **Decision (M1 GUI prototype)**: The GUI prototype (GPUI, OQ-05) is done after v0.1, before starting the paid edition (08 §7). Until then, the boundary type version (`CONTRACT_VERSION`) stays 0.x and is not made 1.0. The GUI prototype is removed from the end conditions of M1.
  - Reason: v0.1 is TUI only, and the GUI prototype is preparation for the paid edition. If the boundary types are not made 1.0, fixing the boundary during the GUI prototype does not break a compatibility promise.
  - Option not chosen: Build a GPUI prototype outside the workspace before v0.1 (would delay publishing v0.1).

## ADR-0049 Allow NCSA only for the fuzzing tools

Record of the procedure of 09 §3 (07 §3.1). On 2026-12-17 the user approved it as recommended (ADR-0051).

- **Decision**: `fuzz/` is placed outside the workspace and not included in distributions. `fuzz/` is checked with a cargo-deny configuration separate from the main one (`fuzz/deny.toml`), and NCSA is allowed only for libfuzzer-sys (`exceptions`). The main deny.toml is not changed.
- **Reason**: libfuzzer-sys is licensed `(MIT OR Apache-2.0) AND NCSA`, and NCSA is not on the allow list. Fuzzing is a development tool and goes into neither the executable nor the zip. NCSA is a permissive license close to MIT, and using it in tools that are not distributed creates no obligations.
- **What is checked**: The fuzz targets (round trip of loading and saving, sequences of operations and control characters in terminal output) are placed in `bins/evoeditor/tests/harness/` and shared with property tests (proptest). In environments that do not run fuzzing (local Windows, Windows CI), the same checks run as property tests.
- Options not chosen: Add NCSA to the allow list of the main deny.toml (would also allow it for product dependencies). Not including fuzzing (the checks of 09 §3 could not be done).

## ADR-0050 Turn some manual checks into pseudo console tests

Record of the method, following the user's request (2026-12-16: automate the items in manual-checks.md that can be automated). On 2026-12-17 the user confirmed it as proposed.

- **Decision**: Run the executable on a Windows pseudo console (ConPTY); the test side acts as the terminal, sending VT input (win32-input-mode keys, bracketed paste, SGR mouse, focus), and assembles the output into a screen with a VT interpreter to check it. Tests are placed in `bins/evoeditor/tests/terminal.rs` and run every time in Windows CI.
- **Parts**: Opening the pseudo console is `Pty` in evo-platform (feature `pty`, used only by tests; not in the product). Screen assembly uses vt100 (MIT, dev-dependencies). For each test, the executable is copied to a working folder under `EVO_TMP`, and `LOCALAPPDATA` is also pointed there (ADR-0042).
- **Reason**: Windows Terminal also talks to apps through ConPTY internally, so the form of input reaching the app (win32-input-mode sequences per key, characters arriving in UTF-16 units) is close to real hardware. In fact, this test found bugs that are hard to find by hand (the order of line breaks in a paste, emoji input, display right after the line number gained a digit).
- **What remains manual**: Things where a person judges what is visible on screen (the IME conversion window, flicker, Windows Terminal's own drawing, the look of ambiguous-width characters) and things that need a real environment (FAT32 / exFAT, network drives, WSL, OneDrive, antivirus software, the legacy console, SmartScreen) stay in manual-checks.md.
- Options not chosen: Launch the real Windows Terminal and operate it with SendInput and screen capture (needs a desktop, does not run in CI, slow and unstable). Open a pseudo terminal with a terminal crate such as crossterm (would use windows-sys outside evo-platform, ADR-0035).

## ADR-0051 Five points decided before publishing v0.1.0

On 2026-12-17, the user decided as recommended the five points remaining before tagging v0.1.0.

- **Code signing (OQ-15)**: v0.1 is not Authenticode-signed. The README explains that a SmartScreen warning appears and how to get past it, and asks users to check hashes with SHA256SUMS. Decided again when the installer edition is released (ADR-0038, ADR-0041).
- **Vulnerability reporting channel (OQ-17)**: Use GitHub's private vulnerability reporting (SECURITY.md). Enable this feature in the settings when the repository is made public.
- **License of the fuzzing tools (ADR-0049)**: Confirmed as proposed. NCSA of libfuzzer-sys is allowed only in `fuzz/`.
- **While loading large files (OQ-11)**: v0.1 stays read-only until loading finishes (ADR-0046). Measurements (addendum to ADR-0026) show 100MB is read in 0.27 s and 1GB in 2.7 s, so the wait is short. Editing while loading is decided from v0.2 based on user feedback.
- **Commit author email addresses (07 §7)**: Publish with the author names and email addresses of the current history. The history is not rewritten.
- Options not chosen: Sign before releasing (cost and procedures would delay publishing). Use email as the reporting channel (would publish a personal address). Rewrite author email addresses to GitHub noreply (would rewrite history and require re-tagging v0.1.0-alpha.N).

## ADR-0052 Scope of v0.2 and specifications to decide first

On 2026-12-17, after publishing v0.1.0, the scope of v0.2 was narrowed. The user decided as recommended. Replaces 08 §6 and 01 §4, and revises the scope of ADR-0040's "work out before v0.2".

- **Decision (scope of v0.2)**: v0.2 is narrowed to "the composition of the editing screen". Built in this order:
  0. Foundation rework: stop the core assuming one document (screen size, search state and pending save were also single in the core) and hold them per document and per view (ADR-0035). Replace command execution from a large branch with pairs of registry entries and run functions (ADR-0040, ADR-0045). Align the scroll anchor with 05 §4.3 (logical line + byte position within the line) (done together with wrapping).
  1. Multiple documents and tabs (FR-104).
  2. Screen splitting (FR-105).
  3. Wrapping and line-breaking rules (FR-106, OQ-04).
  4. Display of spaces, ideographic spaces and line breaks (FR-107).
  5. Command palette (FR-404).
  6. The rest of diff: side-by-side display, intra-line differences, taking and reverting hunks (FR-502, 503).
  7. Search that ignores full-width/half-width and hiragana/katakana differences (FR-203).
  8. Watching files of open documents (NFR-106, notify).
- **Decision (what is deferred)**: Syntax highlighting (FR-401, OQ-13), file tree (FR-403) and Linux support (OQ-20) go to v0.3. The previous v0.3 (Git operations, GitHub sign-in, LSP, project-wide search, multiple cursors) goes to v0.4. Showing Git changed lines (FR-501) also goes to v0.4 together with Git (the read-only part may be added first in v0.3).
- **Decision (specifications decided first)**: Before implementing v0.2, the following three are written in 04 and 05 and checked by the user.
  - Multi-document views: how the Workspace is held (document table, view table, split tree, tab order), where the state that was single in the core moves, the type that expresses side-by-side diff as a composite view with multiple source documents, and scrolling by aligned lines.
  - Command registry: ID namespaces, the name shown in the palette (message ID), category, enable conditions, argument schema, and context conditions of key bindings.
  - Shell notifications: only the file watching part used in v0.2. The event type that passes watch results to the core, and handling in places that cannot be watched (network drives, etc.).
- **Decision (specifications deferred)**: The list of extension point traits, the entry crate evo-api, and the layering of settings are not decided before v0.2. Layering of settings is decided before v0.3 together with the file tree; extension points and evo-api before starting the paid edition (08 §7).
- **Decision (wrapping, OQ-04)**:
  - Whether to wrap is toggled per view. The default is not to wrap (setting `display.wrap`).
  - Wrap at the screen width. Do not break in the middle of words in English and the like; break at spaces. When one word exceeds the width, break in the middle.
  - Line-breaking rules are enforced only by pushing out. Covered are characters that must not start a line (、。，．）」』】！？ etc.) and characters that must not end a line (（「『【 etc.). No hanging punctuation (putting punctuation outside the width). Can be turned off with the setting `display.kinsoku`.
  - Wrap markers (ADR-0033) are extended to display line markers and unified with v0.1's display column markers. The first move to the middle of a very long line also targets 16ms (NFR-202) (the conclusion of ADR-0026).
- **Unchanged**: Undo stays linear (ADR-0023). Large files stay read-only while loading (OQ-11, ADR-0051). macOS (OQ-07) and the AI split (OQ-21) remain undecided.
- **Reason**: As a solo developer, keep each version small. Tabs, splits, wrapping and side-by-side diff all sit on the same foundation of "multiple documents and display lines", so building them together means less rework. Syntax highlighting has many decisions (building tree-sitter's C code, the theme format, grammar distribution (NFR-304)), so a separate version is easier to test. Linux needs locations (OQ-20) and CI additions and has little to do with screen features.
- Option not chosen: Keep the table of 08 §6 and also put syntax highlighting, file tree and Linux into v0.2 (the version would be large and publishing would take long).

## ADR-0053 Multi-document views, command registry and file watching in v0.2

On 2026-12-17, the user decided as recommended the three specifications that ADR-0052 said to "decide before implementing v0.2". Details are in 05 §2.5, §2.6, §3.2.2, §3.3, §3.5, §7.1, 04 §5.6, and 06 §2, §6.4.

- **Decision (multi-document views)**: Held as a document table, a view table, panes (tab orders) and a split tree. One tab is one view. Of the state that was single in the core in v0.1, screen size moves per pane (the frontend measures it and sends it with `Resize`), search conditions are one per workspace, matching and counting jobs per document, highlights and starting points per view, and pending save per document. The temporary diff view is removed, and diff views open in tabs. Closing the last tab opens one empty document (does not quit). Multiple files on the command line all open in tabs. Splits are equal only, and moving between panes is only next/previous.
- **Decision (diff view)**: Expressed as one view with multiple source documents. Scrolling is by aligned line numbers, and left and right move together. Switch between side-by-side and inline; diff views do not wrap. Saved content is created as a read-only unnamed document and discarded when closed. Taking and reverting a hunk is one edit.
- **Decision (command registry)**: The registry holds ID, name message ID (`cmd-…`), category (namespace), menu placement, argument schema, enable conditions (AND of fixed conditions) and run function, removing the large branch. Results are one of three: success, failure, condition not met. The command palette lists only enabled commands, ordered by fuzzy match and how recently they were used during this run. `palette` and `diff` (inside `editor`) are added to the key binding contexts.
- **Decision (keys)**: Ctrl+N (new), Ctrl+W and Ctrl+F4 (close tab), Ctrl+Tab, Ctrl+PageDown and so on (switch tabs), F6 (move between panes), Alt+Z (wrap), Ctrl+Shift+P (palette), F7 (move between diff hunks), Alt+K in the search input field (ignore full-width/half-width and similar differences). Splits and hunk operations get no default keys.
- **Decision (file watching)**: Watch the parent folder of open documents non-recursively, batch for 300ms, and issue v0.1's check job. Watching only adds triggers for checking; the comparison values and the check right before saving do not change. Network drives, WSL's DrvFs and removable drives are not watched. Documents without unsaved changes are reloaded without asking when changed externally (setting `files.auto_reload`, default true; can be undone). Documents with unsaved changes are confirmed as in v0.1. Confirmations for background tabs are shown when that tab is brought to the front.
- **Impact**: The pane ID of `Resize`, panes and tabs in the shell model, and the columns of the diff view change the boundary types for the frontend, so `CONTRACT_VERSION` major is raised (B3. Boundary types stay 0.x until the GUI prototype, ADR-0048).
- Options not chosen: Confirm external changes every time as in v0.1 (more notifications from watching would be annoying). Quit when the last tab is closed (troublesome when closed by accident). Have the core compute pane sizes from ratios (tab strip and divider widths differ between TUI and GUI).

## ADR-0054 Scope of v0.3 and specifications to decide first

On 2026-12-18, after publishing v0.2.1, the scope of the three items that ADR-0052 moved to v0.3 (syntax highlighting, file tree, Linux) was narrowed, and the specifications to decide before implementation were gathered. The user decided as recommended. Revises the MSRV of ADR-0046 and the handling of folders in 04 §8.3. Details are in 04 §9, 05 §2.7, §3.3, §5.3, §7.1, 06 §1, §6.4, §6.5, §9, and 08 §6.3, §6.4.

- **Decision (scope of v0.3)**: v0.3 is only syntax highlighting (FR-401), file tree (FR-403) and Linux support. Showing Git changed lines (FR-501) is not added early in v0.3; it goes to v0.4 with Git. Built in this order:
  0. Foundation: raise the MSRV to 1.91. Fix tests that fail on Linux (those assuming Windows) and run Linux tests in CI. Remeasure movement in very long lines on real hardware and tighten what does not reach 16ms (addendum to ADR-0033).
  1. Layering of settings (default, user, per language).
  2. Themes (OQ-13).
  3. Syntax highlighting (evo-syntax).
  4. File tree (evo-workspace).
  5. Linux support (OQ-20).
- **Decision (syntax highlighting)**: tree-sitter is confined to evo-syntax (ADR-0018). 16 bundled languages (Rust, C, C++, C#, Python, JavaScript, TypeScript and TSX, JSON, TOML, YAML, Markdown, HTML, CSS, XML, Bash, PowerShell). Grammars are built into the executable and not fetched later. The language is decided by extension and file name, otherwise by `#!` on the first line; modelines are not read (NFR-307). Parsing is done in a background job, re-parsing only the differences using the previous tree on each edit. Colors are computed only around the visible range. Documents over the limits (ADR-0033) and documents whose parsing exceeds 500ms are not highlighted. Embedded languages (code inside Markdown, etc.) are not highlighted in v0.3.
- **Decision (themes, OQ-13)**: Themes are TOML files that specify foreground, background, bold, italic and underline per style name (05 §5). Colors are names of the terminal's 16 colors, `#rrggbb` or `default`. Names are looked up through the hierarchy, using the upper level if missing (`syntax.keyword` if `syntax.keyword.control` is missing). `inherits` can base one theme on another. The default is the built-in `default` (only the terminal's 16 colors, ADR-0046. ADR-0059 changed it to a calm 24-bit color scheme and kept the 16-color one as `terminal`). Chosen with the setting `display.theme`.
- **Decision (file tree)**: Open one folder and show a tree in the left pane. `evoeditor <folder>` opens a folder (replaces 04 §8.3's "folders are not opened"). In v0.3 you can view, open, create new files and folders, and rename. Delete, move and .gitignore handling are in v0.4. Folder contents are read by a job only when expanded, and only expanded folders are watched non-recursively (the same mechanism as ADR-0053). Only `.git` is hidden by default.
- **Decision (layering of settings)**: Layered in the order default, user, workspace, per language, with later ones winning (ADR-0040). Per-language settings are written in `[language.<name>]` tables, and the keys allowed are limited to `editor.*` and some display keys. The specification of workspace settings (`<folder>\.evoeditor\config.toml`) is decided here, but it is built in v0.4 together with the trust mechanism (NFR-302). No re-reading while running.
- **Decision (Linux, OQ-20)**: The target is the x86_64 TUI. A statically linked musl executable is distributed as tar.gz. Settings default to `$XDG_CONFIG_HOME/evoeditor/`, and if `evoeditor-config/` exists next to the executable, it is used (portable). Swap, saving markers and logs go to `$XDG_STATE_HOME/evoeditor/`, caches to `$XDG_CACHE_HOME/evoeditor/`. Saving uses `rename` and fsync of the folder, carrying over permissions and owner. The clipboard uses arboard, and OSC 52 when there is no display. macOS (OQ-07) and aarch64 come later.
- **Decision (keys)**: Ctrl+B shows and hides the tree. Inside the tree: arrows, Enter, F2 (rename). Other new commands get no default keys. Alt+P is added to the command palette (Windows Terminal by default uses Ctrl+Shift+P for its own palette, and many Linux terminals cannot distinguish Ctrl+Shift+P from Ctrl+P. The existing key is kept). On Linux, if the terminal supports it, the extension that sends keys distinctly (the kitty protocol) is enabled.
- **Decision (MSRV)**: Raise the MSRV from 1.88 to 1.91 (revises ADR-0046). tree-sitter 0.27 requires Rust 1.90, and notify 9 requires 1.91. The pinned toolchain (1.97) does not change.
- **Impact**: The file tree pane and themes change the boundary types for the frontend, so `CONTRACT_VERSION` minor is raised (the treatment while 0.x). The executable grows by the grammars. Startup memory (ADR-0039) and speed with highlighting enabled (NFR-2xx) are measured after implementation.
- **Reason**: As with v0.2, keep each version small. Delete and move handle the recycle bin differently per OS, and workspace settings need the trust mechanism, so both have less rework together with v0.4's Git and LSP. On Linux, executables are usually placed in `~/.local/bin` and the like, where settings next to them often cannot be written, so XDG is the default.
- Options not chosen: Add showing Git changed lines early in v0.3 (the version would be large). Narrow languages to about 8 (would drop C# and PowerShell, which are much used on Windows). Build workspace settings in v0.3 (v0.3 has no keys needing trust, so only the trust screen would be built early). Always put settings next to the executable on Linux too (often placed where they cannot be written).

## ADR-0055 Memory for syntax highlighting

**Confirmed** (2026-12-18, decided by the user). The v0.3 implementation found that the syntax tree for a 1MB Rust file is about 45MB (about 45 times the text) (09 §5).

- **Decision**: Documents to highlight are limited to 2MB (smaller than ADR-0033's 10MB large file limit). Documents over it are not highlighted. If editing takes a document over 2MB, highlighting stops at that point. The syntax tree is not included in NFR-204's memory guideline but counted separately (the tree is at most about 90MB). Discarding trees of documents that are not visible (04 §9.2) does not change.
- **Reason**: Ordinary source files fit in 2MB. Highlighting up to 10MB could make trees hundreds of MB in the worst case.
- Options not chosen: Keep the limit at 10MB (memory would grow too large). Set the limit to 1MB (generated sources and the like would more often go unhighlighted).
- **Addendum** (2026-12-18): 2MB remains the limit for highlighting with tree-sitter. Documents over 2MB up to 10MB are highlighted with basic highlighting from v0.4.2 (ADR-0058).

## ADR-0056 Scope of v0.4 and v0.5 and specifications to decide first

**Confirmed** (2026-12-18, decided by the user as recommended). After publishing v0.3.0, direct editing in diff views and automatic re-comparison (deferred to a later version in 05 §2.6; user instruction) and choosing from a list of drives (moved to v0.4 in 05 §2.7) were added to the v0.4 candidates of 08 §6.5, and the scope and split were organized. v0.4 of 08 §6.5 is split into v0.4 and v0.5. Revises the MSRV of ADR-0054. Details are in 04 §7.2, §10, 05 §2.6, §2.7, §3.3, 06 §6.5, §6.6, and 08 §6.5–§6.7.

- **Decision (split)**: v0.4 is "features that complete locally", and v0.5 is "features that connect outside".
  - v0.4: workspace settings and trust (NFR-302), .gitignore handling, delete and move in the file tree, drive list, project-wide search (FR-204), direct editing in diff views and automatic re-comparison, showing Git changed lines (FR-501), Git status, diff, stage and commit (FR-601 except push).
  - v0.5: LSP (FR-402), GitHub sign-in (FR-602), push and fetch (the rest of FR-601), multiple cursors and multiple selections (FR-103).
- **Decision (order of v0.4)**:
  0. Foundation: raise the MSRV to 1.95. Add Git status changes and job progress to shell notifications.
  1. Workspace settings and trust.
  2. .gitignore (a judgment shared by the tree and search).
  3. Delete and move in the tree, drive list.
  4. Project-wide search.
  5. Direct editing in diff views and automatic re-comparison.
  6. Git changed lines.
  7. Git status, diff, stage, commit.
- **Decision (trust, NFR-302)**: Opened folders are not trusted by default (the status display shows "Restricted mode"). Switch with `workspace.trust` and `workspace.untrust`, and ask only the first time a feature that needs trust is used. The unit is the absolute path of the folder, and trusting a parent also trusts what is below it. The list is `trust.toml` in the settings location. v0.4 has no features that need trust, so only the mechanism and screen are built, to be used by v0.5's LSP and external git.
- **Decision (.gitignore)**: The ignore crate reads `.gitignore`, `.git/info/exclude`, global excludes and `.ignore`. In the tree, ignored items are shown dimmed rather than hidden (setting `tree.show_ignored`, default true). They are excluded from project-wide search (can be included by a condition).
- **Decision (delete and move)**: Delete sends to the recycle bin (trash crate). Where there is no recycle bin, it shows "will be permanently deleted" and confirms. If the file of an open document is deleted, the tab stays in a "file deleted" state. Move is cut and paste in the tree (Ctrl+X, Ctrl+V), copy (Ctrl+C), and `tree.move` with a path. Moving to another volume copies, compares size and hash, and sends the original to the recycle bin only when they match.
- **Decision (drive list)**: `tree.drives`. `tree.parent` at the top of a drive also shows the list. Kinds are shown first, and labels are read by a background job (so it does not hang on unresponsive drives).
- **Decision (project-wide search, FR-204)**: Ctrl+Shift+F and Alt+Shift+F (`search.in_project`). Conditions are the same as the current search, plus a file name filter (glob). Results are shown in a read-only results tab. Open documents are searched with their unsaved content. Up to 10,000 results (draft). Files over 2MB and binaries are skipped. Replace is not included in v0.4.
- **Decision (diff view)**: The editable side can be edited directly, and edits go into the original document. Re-compare in the background 300ms after editing pauses (for documents over 2MB, only `diff.refresh`). Add comparison between open documents, and split `diff.apply_hunk` into two: to the left and to the right.
- **Decision (Git)**: Use only gix; v0.4 does not call external git. Changed lines compare the unsaved buffer with the index (marks disappear when staged). Tree rows get status marks, and the status display shows the branch name. `git.changes` opens a change list tab, hunks can be staged and unstaged, and `git.commit` opens a temporary document for the message and confirms it. Hooks do not run, and this is shown on screen. Name and email are read from the Git settings; if missing, it refuses. push, pull, fetch, switching branches, merge and stash are not included.
- **Decision (MSRV)**: Raise from 1.91 to 1.95 (revises ADR-0054). gix 0.91 requires Rust 1.95. The pinned toolchain (1.97) does not change.
- **Impact**: Tree marks, editing in diff views, results tabs and changed line marks change the boundary types for the frontend, so `CONTRACT_VERSION` minor is raised. gix, ignore and trash are added as dependencies (all pass the allow list of 07 §3.1).
- **Reason**: Keep each version small. v0.4's items do not communicate (NFR-301) and do not run external processes, so they are easy to test. gix does not yet support push, so deciding the form that uses external git in v0.5, together with trust, root certificates (OQ-18) and where tokens are kept, means less rework. Multiple cursors change how selections and undo are held, so their tests are grouped in the same version as LSP rename, which edits multiple places.
- Options not chosen: Put all 11 items into v0.4 (about four times the size of v0.3, long until publishing). Split into three versions (workspace and diff view, Git and GitHub, LSP and multiple cursors; more releases). Call external git in v0.4 and include push (the decisions on trust and communication would come into v0.4).

- **Addendum** (2026-12-19): Replacing Git with the git on the PC (ADR-0069) and updates (ADR-0070) are added to the v0.5 scope (decided by the user). Together with the trust confirmation screen, there are seven items (ADR-0068).

## ADR-0057 v0.4.1 rework (foundation for v0.5)

**Confirmed** (2026-12-18, decided by the user). After publishing v0.4.0, the code added in v0.2–v0.4 was reviewed. v0.5's LSP and external git put the most strain on the joints between features. So the following five are fixed before entering v0.5 and released as v0.4.1.

- **Decision (scope)**: Behavior as seen by users does not change. Settings, keys, screens, file formats and boundary types (`CONTRACT_VERSION`) do not change either.
  1. Special tabs (diff view, project-wide search results, change list, commit message, index content) are combined into one type for the document's "role" (04 §1.4).
  2. Path comparison (same, below, relative form) is gathered in one place (04 §1.5).
  3. An entry point for launching child processes, `ProcessSpawner`, is built in evo-platform (06 §6.3). In v0.4.1 only tests use it, not the editor (v0.4's condition of not running external processes does not change). LSP and external git use it in v0.5.
  4. The places that call each feature when a document finishes loading, changes, is saved or is closed are gathered into four functions (04 §1.4).
  5. Scenes for opening a folder and Git, opening a highlighted file, and project-wide search are added to measurement (`measure`) (09 §5).
- **Decision (version handling)**: Released as a patch (addendum to ADR-0047). The release notes say "internal rework; behavior does not change".
- **Reason**: v0.5 adds results tabs for LSP diagnostics and references, conversion to and from file URIs, and two kinds of child processes. In the current form, missed checks and duplicated processing are likely. Releasing rework that does not change behavior first leaves only features in v0.5's diff and makes bugs easier to isolate.
- Options not chosen: Do it in the first stage of v0.5 without releasing v0.4.1 (the recommendation during discussion; the user decided to release it as v0.4.1). Split evo-core or files.rs, or create evo-api (no reason now).
- **Details**: Written as **Proposed** in 04 §1.4, §1.5, 06 §6.3 and 09 §5. Confirmed after the user checks them after implementation.

## ADR-0058 Basic highlighting for large files (v0.4.2)

**Confirmed** (2026-12-18, the user decided the method and the proposals). ADR-0055 limited documents highlighted with tree-sitter to 2MB. Syntax trees use 31–44 times the memory of the text (measured 2026-12-18; one node is about 100 bytes), so raising the limit would make trees too large. So documents over 2MB are highlighted with a lightweight lexer that keeps per-line state. Details are in 04 §9.5.

- **Decision (method)**: Up to 2MB, the current tree-sitter (04 §9.2). Over 2MB up to 10MB (the limit of ADR-0033), a per-line lexer built with logos ("basic highlighting"). Over 10MB, no highlighting.
- **Decision (switching)**: If editing takes a document over 2MB, the tree is discarded and basic highlighting is used. Even if it drops below 2MB, basic highlighting stays until it is reopened (to prevent flip-flopping). When the language is chosen again with `view.set_language`, it is decided again by the size at that time. If editing takes it over 10MB, highlighting stops.
- **Decision (languages)**: All 16 bundled languages (04 §9.1). Which languages are highlighted does not change depending on whether the document exceeds 2MB.
- **Decision (granularity of colors)**: Comments, strings, escapes, numbers, keywords and built-in constants are highlighted in all languages. Built-in type names are taken from a table, functions are guessed as "an identifier followed directly by `(`", and types as "an identifier starting with an uppercase letter" (only in Rust, C#, TypeScript and JavaScript, which have this convention). Markup gets tags and attributes, headings and links. Keys in JSON, YAML and TOML are `property`. Variables, operators and punctuation are not highlighted. Names are unified into the roughly 20 of 05 §5.3.
- **Decision (status display)**: "(basic)" is appended after the language name (05 §7.3). It is output as part of the name string, without changing boundary types.
- **Decision (memory)**: Only the state at the start of lines is kept, at markers every 1000 lines, so it fits within the NFR-204 guideline (not counted separately like syntax trees).
- **Decision (settings)**: None added. A setting to change the limit values is added in a later version if needed.
- **Decision (dependencies)**: logos 0.16.2 (MIT OR Apache-2.0) is used only inside evo-syntax (07 §3.4).
- **Decision (version)**: Released as v0.4.2, a patch (addendum to ADR-0047). Boundary types (`CONTRACT_VERSION`), settings format and keys do not change. Implementation of v0.5 starts after v0.4.2 is released.
- **Reason**: Highlighting large files with a per-line lexer has long been used in many other editors and is proven. In the 2026-12-18 prototype, 10MB was read in about 70ms with almost no increase in memory. tree-sitter's accuracy is kept for ordinary source files up to 2MB.
- Options not chosen: Only raise the limit (trees would be hundreds of MB in the worst case). Parse in chunks with tree-sitter, discard trees and keep only colors (no precedent, and colors would shift at chunk boundaries). TextMate grammars (syntect, etc.; several seconds for 1MB, and license checks needed per grammar). Other libraries similar to tree-sitter (none usable from Rust with incremental parsing and all 16 languages). Narrow to 8 languages (which languages are highlighted would change by size).

## ADR-0059 Make the default color scheme calm

**Confirmed** (2026-12-19. Decided by the user after checking the purple-shifted colors on real hardware). ADR-0046 and ADR-0054 had the built-in `default` use only the terminal's 16 colors. Apart from syntax colors, that look was almost black and white, and menus, tabs and the status display were drawn only with reverse video. The user asked for "a bit more color overall, but not flashy, a calm color scheme".

- **Decision (default theme)**: The built-in `default` becomes a dark color scheme made with 24-bit color (`#rrggbb`). A base color is painted over the whole screen (style `ui.text`). Low-saturation colors are used, and the whole is shifted toward purple (user instruction). Menus, tabs, the status display, the tree and the palette also get base colors. Values are in 05 §5.4.
- **Decision (theme that follows terminal colors)**: The previous `default` (only the terminal's 16 colors, no base color painted) is kept as the built-in `terminal`. It can be chosen with `display.theme = "terminal"`.
- **Decision (terminals with few colors)**: When the terminal can use only 16 colors, `terminal` is put at the bottom instead of `default`. Converted to 16 colors, the differences between base colors would become almost black and indistinguishable. On 256-color terminals, `#rrggbb` is replaced with near colors and `default` is used (05 §5.3).
- **Decision (style names for screen parts)**: Screen parts get style names (`ui.*`) so they can be changed by themes. The list is in 05 §5.4. When a theme item has a background (`bg`), it is drawn in that color instead of reverse video (the same for `selection`).
- **Decision (color contrast, NFR-403)**: Text and syntax colors in `default` have a contrast of 4.5 or more against the base color. Auxiliary displays such as line numbers and whitespace symbols have 3 or more (except whitespace symbols and `~` after the document, which are excluded to keep them unobtrusive). Checked by tests.
- **Decision (version)**: Released as v0.4.3, a patch (decided by the user on 2026-12-19; addendum to ADR-0047).
- **Impact**: Boundary types (`CONTRACT_VERSION`), setting keys and the theme file format do not change. Adding `ui.*` names is a change inside the TUI. User themes are layered over the built-in `default` as before. Those who do not want base colors use `inherits = "terminal"`. The version number is decided by the user after checking on real hardware.
- **Reason**: The terminal's 16 colors look very different depending on the terminal's color scheme, and in Windows Terminal's default scheme blue and purple are vivid and dark. Deciding colors including the base color in 24-bit color gives the same calm look on any terminal and allows contrast to be checked.
- Options not chosen: Keep 16 colors and just color the parts (could become flashy depending on the terminal's scheme; cannot make calm colors). Use 24-bit color only for text without painting a base color (hard to read on terminals with light backgrounds). Add a light scheme at the same time (decide after first checking the dark scheme on real hardware).
- **Addendum** (v0.6.10, ADR-0089): The color values were decided again, and the assignment to parts was grouped by role. The purple tint is unchanged. On 256-color terminals, colors are replaced with ones that look close.

## ADR-0060 Show a vertical scrollbar in the TUI

**Confirmed** (2026-12-19, decided by the user; included in the same version as the color scheme change (ADR-0059)). Details are written as **Proposed** in 05 §4.7 and confirmed after checking on real hardware. The display model has had information for a scrollbar (total line count and current position, 05 §4.2) since v0.1, but the TUI did not draw it.

- **Decision**: A vertical scrollbar is shown in the rightmost column of the editing pane. The thumb's length and position are computed from the scroll information. Colors are decided by the theme's `ui.scrollbar` and `ui.scrollbar.thumb`.
- **Decision (scope)**: Display only. Clicking and dragging the bar is for a later version (proposal). The mouse wheel works as before.
- **Decision (version)**: Released as v0.4.3, a patch (decided by the user on 2026-12-19; addendum to ADR-0047).
- **Impact**: Boundary types (`CONTRACT_VERSION`), settings and keys do not change. The text width becomes one column narrower, so wrap positions shift by one column.
- **Reason**: You can see at a glance which part of the document you are viewing. The needed information is already in the boundary, and only the TUI drawing needs to be added.
- **Addendum** (v0.6.9, ADR-0088): Clicking and dragging the bar were added. A scroll to an absolute line was added to the boundary.
- Options not chosen: Also add clicking and dragging the bar now (in wrapped documents, the current "move by a number of lines" event cannot move to the right position, so an event would need to be added to the boundary). Hide it when the document fits on the screen (the text width would change and wrapping would move).

## ADR-0061 Open by file name (v0.4.4)

**Confirmed** (2026-12-19; the user decided the scope, version, key and specification). Details are in 05 §3.2.3. On 2026-12-19, features were compared with other editors. The user decided to release five features that were not planned, small in effort and large in effect, split across the patches v0.4.4–v0.4.6 (ADR-0062, ADR-0063).

- **Decision (feature)**: Add `file.find`, which opens a file under the folder by typing part of its name. Candidates are narrowed by fuzzy match and shown in the same frame as the palette.
- **Decision (key)**: Ctrl+P. Windows Terminal does not use Ctrl+P, and it arrives as is on Linux terminals. Also available from the "File" menu and the palette.
- **Decision (targets)**: Files under the tree root (05 §2.7). Those matched by .gitignore and `tree.exclude` are excluded (the same judgment as project-wide search, 04 §7.2).
- **Decision (memory)**: The file list is collected by a job when opened and discarded when closed. It stops at 100,000 entries.
- **Decision (version)**: Released as v0.4.4, a patch (addendum to ADR-0047). Boundary types (`CONTRACT_VERSION`) and the settings format do not change. The palette frame (`PaletteModel`) is used as is.
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.4.
- **Reason**: To open a file deep in a folder, the only ways now are to walk the tree or type the path with Ctrl+O. Many other editors have this feature, and it is used every day.
- Options not chosen: Keep the list after closing (faster the second time, but keeps using memory for large folders). Switch within the palette by prefix (e.g. files with no prefix, commands with `>`) (would change how the current palette is used).

## ADR-0062 Go to line and line operations (v0.4.5)

**Confirmed** (2026-12-19; the user decided the scope, version, keys and specification). Details are in 04 §2.1 and 05 §3.3.

- **Decision (features)**: Add the following four.
  1. Move to a given line number (`cursor.goto_line`). Enter `line` or `line:column` in the input field. Adding `:line` after the input of open by file name (ADR-0061) also moves to that line.
  2. Toggle comment (`edit.toggle_comment`). Adds or removes the language's line comment marker at the start of the selected lines (the cursor's line if there is no selection).
  3. Duplicate lines (`edit.duplicate_lines_down`, `edit.duplicate_lines_up`).
  4. Move lines (`edit.move_lines_up`, `edit.move_lines_down`).
- **Decision (keys)**: Ctrl+G (go to line), Ctrl+/ (comment), Alt+↑ and Alt+↓ (move lines), Alt+Shift+↓ and Alt+Shift+↑ (duplicate lines). All are bindings widely used on Windows. Windows Terminal has Alt+arrow (move pane focus) and Alt+Shift+arrow (resize pane) by default, so whether they reach evoeditor with a single pane is checked on real hardware. If they do not arrive, the keys are reviewed during implementation (the same treatment as ADR-0034).
- **Decision (undo)**: Every edit can be undone with one undo per operation. Not done in read-only documents, which is reported.
- **Decision (version)**: Released as v0.4.5, a patch (addendum to ADR-0047). Boundary types (`CONTRACT_VERSION`) and the settings format do not change.
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.5.
- **Reason**: All are operations used every day when writing code, which now can only be done by hand.
- Options not chosen: Use Ctrl+D for duplicating lines (leaving room to use it for "select the next same word" with v0.5's multiple cursors). Also toggle block comments (`/* */`) (used only for languages without line comments, 04 §2.1).
- **Addendum** (2026-12-19): `:line` after the input of open by file name (item 1) was missed in v0.4.5, so it is added in v0.4.6. `:line:column` also works.

## ADR-0063 Session restore (v0.4.6)

**Confirmed** (2026-12-19; the user decided the scope, version and specification. Unsaved content is not restored). Details are in 04 §8.7.

- **Decision (feature)**: Save the screen state at a normal exit, and restore it at the next start without files given. Restored are: the tree root and whether it is shown, the split layout, the tab order of each pane and the front tab, the cursor and display position of each tab, and the wrap and whitespace display toggles.
- **Decision (what is not restored)**: Unsaved changes. At exit, "Save / Don't save / Cancel" is asked as before (04 §8.6). Tabs of unnamed new documents, diff views, search results, change lists and commit documents are not restored either.
- **Decision (loading)**: Only the front tab of each pane is read immediately; other tabs are read when first brought to the front. Restoring many tabs does not increase startup time or memory (ADR-0039).
- **Decision (location)**: `session.toml` in the per-PC location (06 §6.1). It contains paths of opened files, so it is not carried along.
- **Decision (settings)**: Add `session.restore` (default true). If false, nothing is saved or restored.
- **Decision (version)**: Released as v0.4.6, a patch (addendum to ADR-0047). Boundary types (`CONTRACT_VERSION`) do not change. Settings only gain one key, and the settings file's `version` is not raised.
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.6.
- **Reason**: It removes the effort of reopening the same files every time. Unsaved content is kept by the current mechanism of restoring from swap (04 §6) only after abnormal termination, and the form where the user decides at exit whether to discard without saving does not change.
- Options not chosen: Keep unsaved changes in swap too and restore them without asking at exit (the Hot Exit form; the user did not choose it, to keep the current form where the user decides at exit whether to save). Read all tabs at startup (many tabs would affect startup and memory). Separate sessions per folder (the last one is enough in v0.4.6).

## ADR-0064 Inspect characters, convert them, and show unsavable characters (v0.4.7)

**Confirmed** (2026-12-19; the user decided the scope, version and details). On 2026-12-19, features that extend evoeditor's strengths compared with other editors (Japanese encodings, search that ignores full-width/half-width differences, saving that does not break files, diff views) were listed. The user decided to release five of them split across the patches v0.4.7 and v0.4.8 (ADR-0065). v0.4.7 covers character handling, and v0.4.8 covers saving and diffs. Folder-wide batch conversion of encodings and line breaks was deferred until after v0.4.8.

- **Decision (features)**: Add the following four.
  1. Character info at the cursor (`view.char_info`). For each grapheme, shows the character, code point (in the form `U+9AD9`; all of them for combining sequences), the byte sequence in the current save encoding (or that it cannot be represented) and the screen width (1 or 2) in the notice area.
  2. Character conversion. Converts the selected range. Without a selection, reports and does nothing.
     - `edit.to_halfwidth`: full-width alphanumerics and symbols (U+FF01–U+FF5E) and the ideographic space to half-width. Katakana is not changed.
     - `edit.to_fullwidth`: half-width alphanumerics and symbols (U+0021–U+007E) and the space to full-width.
     - `edit.to_fullwidth_katakana`: half-width katakana to full-width (voiced and semi-voiced marks are combined into one character).
     - `edit.to_katakana` and `edit.to_hiragana`: swap hiragana and katakana (characters without a counterpart, such as ヷ–ヺ, are not changed).
     - The mapping tables are the same as those of the search option "ignore full-width/half-width differences" (04 §7).
  3. Show unsavable characters. In documents whose save encoding is other than UTF-8 and UTF-16, characters that cannot be represented in that encoding get a mark (`Decoration::Diagnostic("unencodable")`, theme `diagnostic.unencodable`). Only lines visible on screen are checked; the whole document is checked when saving, as before (NFR-104). `search.next_unencodable` moves to the next unrepresentable character after the cursor (searching the whole document with a job). Can be turned off with the setting `display.show_unencodable` (default true).
  4. Compare with the clipboard (`diff.with_clipboard`). Opens a diff view with the clipboard content on the left (a read-only unnamed document) and the current document on the right. Editing on the right and automatic re-comparison are the same as other diff views (v0.4).
- **Decision (keys)**: None get default keys; they are used from the palette and menus ("Edit" and "View"). They are used infrequently, and there are few free keys that do not conflict with Windows Terminal. Users can assign keys in the key settings (`[[bind]]` in keymap.toml, 05 §3.5).
- **Decision (undo)**: Conversions can be undone with one undo per operation. Not done in read-only documents, which is reported.
- **Decision (version)**: Released as v0.4.7, a patch (addendum to ADR-0047). Boundary types (`CONTRACT_VERSION`) do not change (the mark uses the existing `Decoration::Diagnostic`). Settings only gain one key, and the settings file's `version` is not raised.
- **Reason**: Users handling Shift_JIS or EUC-JP documents first notice unrepresentable characters when saving. If they are visible when entered, and tools to inspect and fix them are available, the strength of handling Japanese encodings without breaking them grows. Comparing with the clipboard only adds one more counterpart to the current diff view and lets you compare with a revised version received by mail or chat.
- Options not chosen: Always count unrepresentable characters in the whole document and show them in the status area (the whole document would be checked on every keystroke for large documents). Convert the whole line when there is no selection (easy to change an unexpected range).
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.7.

## ADR-0065 Local history and project-wide replace (v0.4.8)

**Confirmed** (2026-12-19; the user decided the scope, version and details). Continuation of ADR-0064. Before rewriting many files with replace, a mechanism to undo (local history) is added first.

- **Decision (local history)**:
  - Before saving replaces a file, the content of the file being replaced (as bytes) is copied to `history\` in the per-PC location (06 §6.1). This keeps the original version at opening and every version saved since. The copy is made inside the save job, before the replacement. Even if the copy fails, saving does not stop; this is reported.
  - Up to 20 versions per file and 200MB in total are kept (oldest deleted first). Files over 10MB and files matching `swap.exclude` are not kept. The folder is readable only by the user, like swap (NFR-108). It is not carried along.
  - `file.history` shows the list of versions of the current document (time saved and size) in the palette frame, and choosing one opens a diff view between that version and the current document. To restore a whole version, use "take left" on the whole diff view (`diff.take_left`), or open the version and save as.
  - Settings `history.enabled` (default true), `history.max_versions` (default 20), `history.max_total` (default `"200MB"`).
- **Decision (project-wide replace)**:
  - Using `search.replace_in_project` in the results tab of project-wide search (04 §7.2) asks for the replacement string and shows each result line with the line after replacement. Lines can be excluded one by one with Space. After checking, `search.replace_in_project_apply` rewrites them.
  - Open documents only have their text rewritten, without saving (can be undone; once per document). Files that are not open are read, rewritten and saved with the current save procedure (04 §5.1: keeping encoding, BOM and line breaks, replacing from a temporary file). Before saving, they are copied to local history.
  - Files that changed after the search, would gain unrepresentable characters, or are read-only are skipped and reported in a list at the end. It can be used in restricted mode (ADR-0056) (because it runs no outside programs).
  - Up to 1,000 files are rewritten. Beyond that, it reports and stops.
- **Decision (keys)**: No default keys. In the results tab, the draft binds `search.replace_in_project` to `r` and apply to Ctrl+Enter.
- **Decision (version)**: Released as v0.4.8, a patch (addendum to ADR-0047). Boundary types (`CONTRACT_VERSION`) do not change (the version list uses the palette frame, and replace confirmation uses the results tab). Settings only gain keys, and the settings file's `version` is not raised.
- **Reason**: It lets you recover from "noticed after saving" even for files outside Git, extending the strength of saving without breaking files. Batch replace combining search that ignores full-width/half-width differences with saving that keeps encodings and line breaks is strong when fixing Japanese documents together. With history, even batch rewrites can be undone.
- Options not chosen: Confirm replace in a per-file diff view (with many files, it cannot all be checked; after rewriting, it can be viewed with `diff.with_saved` or history diffs). Open files that are not open as tabs and leave saving to the user (tabs would multiply). Take history of the version after saving (the version at first opening would not be kept).
- **Addendum** (2026-12-19): While checking v0.4.8, the user asked to make the folder chosen in the tree the root (the target of project-wide search and replace) directly, and decided to include it in v0.4.8 (**Confirmed**). The command is `tree.set_root`. If the chosen row is a folder, that folder becomes the root; if a file, its parent. The key is Alt+↓ in the tree (paired with Alt+↑ for `tree.parent`; **Confirmed** after the user checked it on real hardware on 2026-12-19). It is also in the "View" menu and the palette. Details are in 05 §2.7.
- **Addendum** (2026-12-19): At the user's request while checking v0.4.8, it was decided (**Confirmed**) that when a file is opened from the results of project-wide search, that match is selected, and other matches in the file are highlighted the same as in-file search. Details are in 04 §7.2.
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.8.

## ADR-0066 Keys that arrive on Linux terminals, and per-OS line breaks for new documents (v0.4.9)

**Confirmed** (2026-12-19; the user decided to fix them). When checking the Linux version of v0.4.8 inside tmux, two inconveniences were found.

- **Decision (keys)**: Ctrl+D is also bound to the two operations confirmed with Ctrl+Enter: running project-wide replace (`search.replace_in_project_apply`, context `results`) and confirming a commit (`git.commit_confirm`, context `commit`). Guide texts also mention Ctrl+D. Ctrl+Enter is kept. The key was **Confirmed** after the user checked it on real hardware on 2026-12-19. The first proposal was Ctrl+S, but the user decided Ctrl+S should be used for saving, so it became Ctrl+D (2026-12-19).
- **Decision (line breaks)**: The default line break for new documents (`editor.eol_default`) is split by OS. Windows stays CRLF; other OSes such as Linux use LF. If written in the settings, that value is used on any OS. This carries out ADR-0022's "per-OS defaults are reviewed when Linux / macOS are supported".
- **Decision (version)**: Released as v0.4.9, a patch (addendum to ADR-0047). The settings file format does not change.
- **Reason**: On many Linux terminals and tmux, Ctrl+Enter arrives the same as Enter, so replace and commit cannot be confirmed by key (only from the palette). Ctrl+D is not used by Windows Terminal or tmux and arrives on Linux terminals. Function keys were not chosen because laptops need Fn for them. LF is normal for text on Linux, and new files with CRLF are awkward for other tools.
- Options not chosen: Ctrl+S (used for saving). Ctrl+J (may arrive the same as Enter on terminals). Alt+Enter (Windows Terminal uses it to toggle full screen). A single letter key (a mistyped key could rewrite many files).
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.9.

## ADR-0067 Folder-wide batch conversion of encodings and line breaks (v0.4.10)

**Confirmed** (2026-12-19; decided by the user as recommended). Continuation of ADR-0064, the last of the candidates that extend strengths. What had been deferred until after v0.4.8 is started at the user's signal.

- **Decision (operation)**: Add the command `file.convert_folder` (change the encodings and line breaks of a folder). The target folder is the folder of the row chosen in the tree (its parent if it is a file). If the tree is not shown, the tree root. The input fields ask for:
  - Encoding: "Do not change" or the list of save encodings (the same as `file.set_save_encoding`, including whether to use a BOM).
  - Line break: "Do not change", CRLF, LF.
  - File name filter: the same glob as project-wide search (e.g. `*.txt, *.csv`). All if empty.
- **Decision (target files)**: The same list as project-wide search (ignore crate; files matched by .gitignore and `tree.exclude`, over 2MB, or not text are excluded, 04 §7.2). The current encoding is decided by the same detection as when opening (04 §4.2).
- **Decision (check before doing)**: It does not rewrite immediately; it shows a list in a results tab. One file per line, in the form `[x] path  Shift_JIS CRLF -> UTF-8 LF`. Files already as desired are not shown. Files with characters that cannot be represented in the new encoding are shown with `[!]`, not counted, with the reason. Exclude a row with Space, run with Ctrl+Enter or Ctrl+D, cancel with Esc (the same keys as project-wide replace, ADR-0065, ADR-0066).
- **Decision (rewriting)**: Files that are not open are written with the save procedure (04 §5), like project-wide replace, keeping the previous version in local history (ADR-0065). Open documents without unsaved changes have their encoding and line breaks changed (rewriting line breaks can be undone with one undo) and are saved with the current save procedure. Documents with unsaved changes are skipped and reported (the user saves and tries again). Files that changed after the list was built are skipped. Up to 1,000 files at a time.
- **Decision (keys and menu)**: No default key. Used from the "File" menu and the palette.
- **Decision (version)**: Released as v0.4.10, a patch (addendum to ADR-0047). Boundary types do not change.
- **Reason**: Tasks such as converting old Shift_JIS materials to UTF-8, or unifying line breaks between Windows and Linux, take effort when files are opened and fixed one by one. Combining the existing mechanisms (detection and saving that do not break encodings, checks for unrepresentable characters, and local history) makes it safe to do them together.
- Options not chosen: Rewrite immediately without checking (mistakes in detection would go unnoticed). Also change open documents with unsaved changes (would mix with the user's edits). Ask whether to include subfolders (always included, as in search, and separated with the filter).
- **Addendum** (2026-12-19): The user checked it on real hardware and decided to release it as v0.4.10.

## ADR-0068 Scope and order of v0.5

**Confirmed** (2026-12-19; decided by the user as recommended). ADR-0056 made v0.5 "features that connect outside" (LSP, GitHub sign-in, push and fetch, multiple cursors). On 2026-12-19 the user decided to add fully replacing Git with the git on the PC (ADR-0069) and automatic updates (ADR-0070). This makes seven items. Revises the v0.5 part of ADR-0056. Details are in 04 §2.2, §10.6, §11, 05 §2.9, §2.10, 06 §6.6, §6.8–§6.10, and 08 §6.7, §6.8.

- **Decision (scope)**: v0.5.0 is the following seven.
  1. LSP (FR-402): diagnostics, completion, go to definition, references, hover, rename. Uses language servers installed on the PC.
  2. Replace Git with the git on the PC (ADR-0069). Without git, Git features are shown as "unsupported".
  3. push and fetch (the rest of FR-601). Done with the git of item 2, using git's credentials.
  4. GitHub sign-in (FR-602, ADR-0071).
  5. Multiple cursors and multiple selections (FR-103).
  6. A confirmation screen for whether to trust the workspace (NFR-302).
  7. Checking for and installing updates (ADR-0070).
- **Decision (not included)**: pull, switching branches, merge, stash, resolving conflicts (done with outside git). LSP code actions, formatting, signature help, automatic installation of language servers. Rectangular selection. Automatic download of updates.
- **Decision (order)**: Earlier items are the foundation for later ones.
  0. Foundation: gather setting keys into a table, align the dispatch of `tree.` and `git.` commands, and add property tests (proptest) of the core's editing before multiple cursors (items moved into v0.5 during the v0.4.0 refactoring review). The HTTP entry point (06 §6.8).
  1. The trust confirmation screen, and gathering trust checks into one place in the core.
  2. Replace Git with the git on the PC (the same features as v0.4; remove gix).
  3. fetch and push (nesting of Git jobs is built here).
  4. GitHub sign-in.
  5. Checking for and installing updates.
  6. Multiple cursors and multiple selections.
  7. LSP (diagnostics → completion → go to definition, references, hover → rename). Rename edits multiple places, so it comes after multiple cursors.
- **Decision (trust confirmation screen, NFR-302)**: When a feature that needs trust (git, language servers) is first run in a folder that is not trusted, a confirmation is shown in the middle of the screen. The choices are "Trust this folder", "Trust the parent folder" (one level up; not offered for the user's home and the top of a drive), "Trust only this time" and "Do not trust". If "Do not trust" is chosen, the same folder is not asked again during that run. The status display's "Restricted mode" stays as it is. `workspace.trust` and `workspace.untrust` also stay.
- **Decision (multiple cursors)**: Selections are already held as a list of ranges and a primary selection (04 §2). v0.5 makes them usable. Keys: Ctrl+D to add the next match (inside the editing pane; Ctrl+D in results tabs and the commit document stays as it is), Ctrl+Shift+L to select all matches, Ctrl+Alt+↑↓ to add cursors above and below, and Alt+click to add or remove. Esc returns to only the primary cursor. Typing, deleting, pasting, IME commit, indenting, toggling comments and line operations apply to all cursors and are undone with one undo. Up to 10,000 cursors.
- **Decision (LSP)**: Language servers are looked up on PATH from a built-in table (command names per language). Commands can be changed in user settings (`[lsp.<language>]`) but not in workspace settings (so a repository cannot make arbitrary commands run). They are started only in trusted folders, when a document of that language is first opened. No help with installing language servers (if not found, reported only once). Keys: completion Ctrl+Space, go to definition F12, references Shift+F12, hover Ctrl+K, rename F2, next and previous diagnostic F8 and Shift+F8. Rename is done after checking in a results tab, like project-wide replace.
- **Impact**: Drawing multiple cursors, floating elements for completion and hover, and diagnostic marks change the boundary types for the frontend, so `CONTRACT_VERSION` minor is raised. gix and gix-fs are removed, and ureq, rustls-platform-verifier, keyring, lsp-types, sha2, minisign-verify, zip, flate2 and tar are added (all pass the allow list of 07 §3.1). The MSRV stays 1.95.
- **Reason**: Features that connect outside (git, language servers, HTTP) share decisions about trust, child processes and communication, so deciding them together in one version means less rework. Building the trust confirmation screen first lets git and LSP use the same entry point.
- Options not chosen: Split v0.5 into two (Git and updates in v0.5, LSP and multiple cursors in v0.6). More releases, and the decisions on trust and child processes would span two versions. Include pull (conflict handling would need to be decided, and the version would grow).
- **Addendum** (2026-12-20): The user checked it on real hardware and decided to release it as v0.5.0.
- **Addendum** (2026-12-20): The user decided to add the Git part of "not included" (pull, switching branches, merge, stash, resolving conflicts) in v0.6. The version split and details are in ADR-0074–ADR-0076.

## ADR-0069 Replace Git with the git on the PC

**Confirmed** (2026-12-19. The user decided to replace it, and also confirmed the details as recommended). Revises ADR-0014's "Git operations are done with gix" and ADR-0056's "v0.4 uses only gix and does not call external git". Details are in 04 §10.6 and 05 §2.8.

- **Decision (method)**: All Git operations are done with git commands on the PC. gix is dropped. git is resolved from PATH to an absolute path with `find_program` (06 §6.3). The location can be specified with the setting `git.path` (user settings only). git older than 2.30 is "unsupported" (draft).
- **Decision (when there is no git)**: If git is not found, the status display shows `git:unsupported`, Git commands are shown dimmed, and choosing one reports "git was not found". Tree marks and changed lines are not shown. Other features work as usual.
- **Decision (trust)**: git is not run in untrusted folders (NFR-302, NFR-307). v0.4 showed changed lines and marks without trust, but from v0.5 they require trust, because git may run external commands from repository settings (fsmonitor, filters, hooks, etc.). When a folder of a Git repository is opened, the confirmation screen (ADR-0068) is shown.
- **Decision (commit hooks)**: In trusted folders, hooks run as with ordinary git. A command that skips hooks, `git.commit_no_verify`, is also added (no default key). If a hook fails, no commit is made and the hook's output is reported. The guide line of the commit document changes to "hooks will run". Signing (`commit.gpgsign`) also follows the git settings (v0.4 refused it).
- **Decision (no input from the terminal)**: git is not allowed to ask anything from the terminal (`GIT_TERMINAL_PROMPT=0`; the child is detached from the terminal). Credentials come from git's settings (Git Credential Manager, ssh-agent, etc.) or from GitHub sign-in (ADR-0071). If asking is needed and fails, guidance on how to set it up is shown.
- **Decision (what stays the same)**: v0.4's screens, commands, keys, how changed lines are shown, the change list, hunk-level staging and the commit document do not change.
- **Impact**: Line break conversion, filters (Git LFS, etc.), credentials and settings behave exactly as with ordinary git. The exe becomes smaller and builds faster. Each git launch takes tens of ms on Windows. For changed lines, the base for comparison is read from git once per document and compared locally while editing, so typing speed is not affected.
- **Reason**: The user's decision. gix does not support push, and with line break conversion and filters it sometimes looked different from outside git (04 §10.4).
- Options not chosen: Keep gix and use external git only for push and fetch (discrepancies between two implementations would remain). In untrusted folders, run read-only operations with dangerous settings turned off (the risk of forgetting to turn something off remains; can be added in a later version if the user wants).

## ADR-0070 Checking for and installing updates

**Confirmed** (2026-12-19. The user decided to include it in v0.5 and also confirmed the details as recommended). Revises NFR-305's "no automatic updates". Details are in 06 §6.9.

- **Decision (how it starts)**: The command `app.check_update` (the "Help" menu and the palette), and `evoeditor --update` from the terminal. By default it does not check at startup. With the setting `update.check_on_start = true`, it checks in the background at startup (at most once a day) and only reports in the status display that a new version exists.
- **Decision (how it checks)**: Compare the version of the latest release of hiromimie/evoeditor on GitHub (excluding drafts and pre-releases) with the current version. Only when it is newer, show the version and the headings of the release notes and ask whether to update. It never goes back to an older version.
- **Decision (for safety)**: Download the distribution for that OS (zip on Windows, tar.gz on Linux) and SHA256SUMS, and match the hashes. In addition, verify the signature of SHA256SUMS (`SHA256SUMS.minisig`) with the public key embedded in the exe (draft). If either does not match, nothing is changed. The signature is added on the PC with minisign when publishing. The secret key never leaves the PC.
- **Decision (replacement)**: Write the new exe in the same folder as the exe as `evoeditor.exe.new`, rename the current exe to `evoeditor.exe.old`, then make the new exe `evoeditor.exe`. If something fails midway, restore the original. `.old` is deleted at the next start. On Linux, replacement is done by renaming. Accompanying files in the distribution, such as LICENSE, are also replaced. `evoeditor-config\` next to the exe is not touched. When the folder cannot be written (such as when installed by a Linux package), nothing is done and the release page is suggested.
- **Decision (after replacement)**: The running editor continues with the previous version. It reports "The new version will be used from the next start". It does not restart automatically (because of unsaved documents).
- **Decision (communication)**: Communication happens only when the user chooses the check command (or enables the startup check in the settings) (NFR-301). Proxies follow environment variables and Windows system settings.
- **Reason**: For the portable edition (ADR-0041), downloading the zip and replacing it by hand takes effort. It should be possible to replace it safely while keeping the settings next to the exe. SHA256SUMS is in the same release, so it can detect corruption during download but not a replaced release itself. Adding a signature also detects that.
- Options not chosen: Check at every start by default (unrequested communication). Download in the background and silently replace at the next start (it would change without the user knowing). Verify with SHA256SUMS only (if the user wants, the signature may be dropped).

## ADR-0071 GitHub sign-in and HTTP communication

**Confirmed** (2026-12-19; decided by the user as recommended). Decides the details of ADR-0014's GitHub communication and sign-in, and closes OQ-18. Details are in 06 §6.8 and §6.10.

- **Decision (root certificates, OQ-18)**: Use the OS certificate store (rustls-platform-verifier). webpki-roots (CDLA-Permissive-2.0) is not included. In environments where a company proxy uses its own certificate, it works if the OS trusts it. The cryptography implementation is ring (aws-lc-rs needs a C build).
- **Decision (HTTP entry point)**: An HTTP entry point is built in evo-platform with ureq and rustls. Used by the GitHub API, sign-in and updates. Communication by git and language servers is done by those programs themselves.
- **Decision (sign-in)**: `github.sign_in` starts the OAuth device flow and shows the code and `https://github.com/login/device`. When the user authorizes it in the browser, the token is saved in the OS credential store (Credential Manager on Windows, Secret Service on Linux). Without Secret Service, it is not saved and is kept only during that run. `github.sign_out` deletes it. The scope is `repo` (needed to push to private repositories).
- **Decision (how the token is used)**: In v0.5, it is passed for HTTPS push and fetch to github.com as the last candidate of git's credential mechanism (evoeditor itself is added to `credential.helper` and answers only when git asks). If git's settings have other credentials (Git Credential Manager, etc.), those are used first. It is not embedded in remote URLs (ADR-0040). PR and Issue screens (paid edition) use this token in a later version.
- **Decision (registration)**: Register a GitHub OAuth app under hiromimie (with device flow enabled) and embed the client ID in the exe (device flow does not use the client secret). The user does the registration.
- **Reason**: The OS certificate store avoids adding exceptions to the allow list and works in company environments. Passing the token through git's credential mechanism leaves it in neither URLs nor files.
- Options not chosen: Add webpki-roots as an exception to the allow list. Use a GitHub App (installing the app per repository takes effort). Defer sign-in to a later version (the user decided to include it in v0.5).

## ADR-0072 v0.5.1 rework (speed and memory)

**Confirmed** (2026-12-20; the user decided the scope). After publishing v0.5.0, the code added in v0.5 was reviewed, and speed and memory were measured. Everyday operations were all within targets. However, with very many cursors (the limit of 10,000), it took about 76ms from typing one character to the screen, exceeding NFR-202's 16ms. Even just building an unchanged screen took 18.5ms. So the following six are fixed and released as v0.5.1.

- **Decision (scope)**: Behavior as seen by users does not change. Settings, keys, screens, file formats and boundary types (`CONTRACT_VERSION`) do not change either.
  1. The processing that shifts positions after a change (selections, search matches, diagnostics, Git changed lines, syntax colors) is gathered into one entry point in evo-text. Sorted positions are mapped in one forward pass (04 §1.3).
  2. Display line decorations (selections, search matches, diagnostics, syntax colors, intra-line differences) are computed in order, limited to the range of the display line. Not all selections or diagnostics are scanned for each grapheme (the content of the display model in 05 §2.2 does not change).
  3. Measurement (`measure`) is brought up to date with v0.5. The folder and Git scenes open after trusting, and report failure if cut off. Scenes with 10,000 cursors and with a running language server (a fake for testing) are added (09 §5).
  4. A size limit is added to the recent changes (64 entries) that a document keeps for mapping positions (04 §1.4).
  5. How setting keys are read (type, value range, where they can be written) is gathered into one table (06 §6.4).
  6. The order in which key contexts are resolved is gathered into one place (05 §3.5).
- **Decision (version handling)**: Released as a patch (addendum to ADR-0047). The release notes say "internal rework; behavior does not change. Faster with very many cursors".
- **Reason**: The same mapping existed separately in six places, five of which cost (number of things to map) × (number of changes). Gathering them into one reduces duplication and also improves speed. If the measurement scenes stay broken in v0.5, the effect of the rework cannot be checked.
- Options not chosen: Only the four about speed and memory (the settings table and key contexts help when adding features next, so they were included). Not building the screen when nothing needs drawing, not holding each terminal cell as a string, splitting jobs.rs (small effect now; when building the GUI or adding the next large feature). Changing the type of syntax color names (would touch boundary types).
- **Details**: Written as **Proposed** in 04 §1.3, §1.4, 05 §3.5, 06 §6.4 and 09 §5. Confirmed after the user checks them after implementation.
- **Addendum** (2026-12-20): The user checked it on real hardware and decided to release it as v0.5.1.
- **Addendum** (2026-12-20, user instruction): The details (04 §1.3, §1.4, 05 §3.5, 06 §6.4, 09 §5) were confirmed.

## ADR-0073 Make the README and docs Japanese and English

**Confirmed** (2026-12-20; the user chose the recommended option. The user's request: make README, CONTRIBUTING and SECURITY primarily English, available in both Japanese and English, and make docs/ available in both Japanese and English too).

- **Decision (the three entry documents)**: `README.md`, `CONTRIBUTING.md` and `SECURITY.md` are written in English. Japanese is placed in `README.ja.md`, `CONTRIBUTING.ja.md` and `SECURITY.ja.md`. Both have a link to the other language at the top (`English | 日本語`). GitHub shows the English side (the original names).
- **Decision (docs)**: The Japanese `docs/*.md` remain authoritative, and English translations are placed in `docs/en/` with the same file names. Each English document says at the top "This is a translation of the Japanese version; if they differ, the Japanese is correct". ADR numbers, section numbers (§), requirement numbers (FR-, NFR-) and OQ numbers are the same as the Japanese version. The location of the Japanese documents does not change (code tests read `docs/06-platform.md`, and code comments refer to documents and section numbers).
- **Decision (how they are kept)**: A PR that changes the Japanese docs also fixes the English translation in the same PR. The three entry documents are also fixed in English and Japanese in the same PR. Release notes stay as before and are not covered by this ADR.
- **Decision (order of work)**: In one PR, committed in four stages.
  1. This ADR, the three entry documents, and the English version of `docs/README.md` (`docs/en/README.md`).
  2. English versions of 01, 02, 07, 08, 09 and manual-checks (documents for understanding the whole).
  3. English versions of 04, 05 and 06 (design details).
  4. English version of 03 (all ADRs).
- **Addendum to ADR-0042**: `README.ja.md`, `CONTRIBUTING.ja.md`, `SECURITY.ja.md` and `docs/en/` are added to what goes in the repository.
- **Reason**: As a public repository, an English entry suits people visiting for the first time. The docs are decided and written by the author in Japanese (ADR-0017), and making English authoritative would put every decision through translation. Placing the translations in a separate folder does not break links to the Japanese documents or references from code.
- Options not chosen: Write both languages in one file (docs are long and would be hard to read). Split into `docs/ja/` and `docs/en/` (current links and test references would break). Make English authoritative for docs (decisions would be slower). Translate only some docs (01, 02, etc.) (the user asked for all of docs).
- **Details (Proposed)**: `TRADEMARKS.md` is not covered this time and stays Japanese. English translations are written in plain short sentences, like the Japanese. The entry documents say that issues, pull requests and vulnerability reports are accepted in English or Japanese.

## ADR-0074 Scope and version split of v0.6 (the rest of Git)

**Confirmed** (2026-12-20. The user decided the scope: all Git features that ADR-0068 put off, and the Git features that were not yet in the specification, become targets for implementation. The user also confirmed the version split and the details as recommended on the same day). This revises the Git part of the "not included" list of ADR-0068 (pull, switching branches, merge, stash, resolving conflicts). Details are in 04 §10.7, 05 §2.8.1, and 08 §6.9–§6.11.

- **Decision (scope)**: v0.6 completes the set of Git features. The targets are these 15 items.
  1. pull
  2. Switching branches
  3. Merge
  4. stash
  5. Resolving conflicts (ADR-0076)
  6. Creating, deleting, and renaming branches
  7. Discarding changes in the working tree
  8. Amending the last commit (amend)
  9. Showing the history (log) and comparing with past commits
  10. blame (the last commit for each line)
  11. Creating, deleting, and pushing tags
  12. Managing remotes, clone, init
  13. rebase (including interactive rebase), cherry-pick, revert
  14. Submodules
  15. reset (such as undoing the last commit. Added after the survey)
- **Decision (version split)**: Split into four versions. Each version is the base for the next.
  - v0.6.0 Branches and integration: the common rules (ADR-0075), the branch list (create, switch, delete, rename), pull, merge, resolving conflicts, continuing and aborting an operation in progress, stash, discarding changes, amend, force push (`--force-with-lease`), and the commit contents tab (used to view the contents of a stash).
  - v0.6.1 Viewing history: the history list (with a graph), file history, comparing with past versions, blame, switching to a past commit (detached HEAD).
  - v0.6.2 Managing repositories: tags, remotes, clone, init, submodules.
  - v0.6.3 Rewriting history: rebase (including interactive rebase), cherry-pick, revert, reset.
- **Decision (version numbers)**: v0.6.0 is a minor version. v0.6.1–v0.6.3 are patch versions that add features (the addendum to ADR-0047. Same treatment as v0.4.4–v0.4.10).
- **Decision (still not included)**: Git LFS operations (lock and so on), worktree, bisect, a reflog screen, creating and applying patches (format-patch, am), partial clone and sparse checkout. LSP code actions and formatting, and rectangular selection, are not Git, so they stay after v0.6.
- **Impact**: The blame column, the decorations for conflict blocks, and the history graph add frontend-facing boundary types, so the minor part of `CONTRACT_VERSION` goes up (only additions, so the paid edition does not break. ADR-0002). No dependencies are added (everything is done with git commands on the PC. ADR-0069). MSRV stays at 1.95.
- **Reason**: pull, switching, merge, and applying a stash all share how unsaved documents and conflicts are handled. If the first version decides that, later versions build on the same rules. Operations that rewrite history are hard to undo, so they come last, after the handling of conflicts and operations in progress has been checked on a real machine. Splitting the versions keeps the range to check on a real machine small for each version.
- Rejected options: putting all 15 items in v0.6.0 (the range to check is large and release takes longer). Splitting into v0.6 and v0.7 (two minor versions for Git alone).
- **Addendum** (2026-12-20. After reviewing gaps in everyday features, the user decided to add the following. The user also confirmed the details on the same day. 04 §10.7.8):
  - v0.6.0: stage all and unstage all, removing untracked files at once (clean), adding to `.gitignore`, choosing the merge method (`--no-ff`, `--squash`), deleting remote branches.
  - v0.6.1: comparing the list of changed files between branches or commits, filtering the history (message, author, path), ignoring whitespace differences in diff views, line-level staging (some lines inside a hunk).
  - v0.6.2: cleaning up remote branches that disappeared on fetch (prune), setting the name and email (`user.name`, `user.email`).
  - Line-level staging is put in v0.6.1 so that how selected lines are handled in diff views is decided together with the ignore-whitespace display.
- **Addendum** (2026-12-20): The user checked it on real hardware and decided to release v0.6.0 (the v0.6.0 scope of ADR-0074, ADR-0077 and ADR-0078). v0.6.1 to v0.6.3 follow.
- **Addendum** (2026-12-21): The user checked it on real hardware and confirmed v0.6.1 (the v0.6.1 scope of ADR-0074, ADR-0079 and ADR-0080).
- **Addendum** (2026-12-21): The user checked it on real hardware and confirmed v0.6.2 (the v0.6.2 scope of ADR-0074, and ADR-0081).
- **Addendum** (2026-12-21): The user checked it on real hardware and confirmed v0.6.3 (the v0.6.3 scope of ADR-0074, and ADR-0082).
- **Addendum** (2026-12-21): The user checked it on real hardware and decided to release v0.6.4 (ADR-0083).
- **Addendum** (2026-12-22): The user decided to add the Git features listed under "still not included" in v0.6.7 (ADR-0086).

## ADR-0075 Rules for Git operations that rewrite the working tree and history

**Confirmed** (2026-12-20, confirmed by the user as recommended). Rules shared by the operations of ADR-0074. Added on top of ADR-0069 (the PC's git, trust, no terminal prompts). Details are in 04 §10.7 and 05 §2.8.1.

- **Decision (trust)**: Every operation runs only in trusted folders (ADR-0069). clone does not yet read any repository settings, so it does not ask for trust, but the confirmation screen (ADR-0068) is shown when the new folder is opened. init also shows the confirmation screen when reading the status after it is made.
- **Decision (unsaved documents)**: Before an operation that rewrites files in the working tree (switching, pull, merge, stash and applying it, discarding changes, rebase, cherry-pick, revert, reset), if there are unsaved documents inside that repository, ask "Save and continue" or "Cancel". There is no option to continue without saving (the files git writes and the unsaved contents would differ).
- **Decision (after rewriting)**: Open documents are reloaded with the same rule as external changes (ADR-0053: reload automatically if there are no unsaved changes). A document whose file disappeared is handled like the loss of the original file (04 §5.1).
- **Decision (follow git settings)**: The method follows git's settings, and evoeditor does not make its own defaults (`pull.rebase`, `pull.ff`, `merge.ff`, `merge.conflictStyle`, `rebase.autoStash`, `commit.gpgsign`, `tag.gpgSign`, and so on). The exception is pull: only when there is no git setting and the local and remote branches have diverged, it asks (04 §10.7.2).
- **Decision (confirming operations that are hard to undo)**: Show a confirmation box whose default button is "Cancel". This covers discarding changes, deleting an unmerged branch, force push, deleting a stash, deleting a tag (local and remote), deleting a remote, operations that rewrite pushed commits (amend, rebase, reset), and `reset --hard`.
- **Decision (copy to local history before discarding)**: Operations that discard changes (discarding changes, `reset --hard`, taking one side for a whole file in a conflict) first copy the current contents of the files to be rewritten into the local history (ADR-0065). They can be restored with `file.history`. Untracked files being discarded are sent to the recycle bin (same as `tree.delete`). If some file cannot be copied to the history, such as one over 10MB, the confirmation box says so.
- **Decision (operations in progress)**: When a merge, rebase, cherry-pick, or revert stops on a conflict or on a rebase `edit`, the status bar shows `|MERGING`, `|REBASING 2/5`, `|CHERRY-PICKING`, or `|REVERTING` after the branch name. Continue `git.continue`, abort `git.abort`, and skip the current commit `git.skip` (rebase and cherry-pick only) choose the git command for the current operation. Operations started with git outside are also recognized from files inside `.git` (`MERGE_HEAD`, `rebase-merge/`, and so on).
- **Decision (messages)**: git is not allowed to open an editor (`GIT_EDITOR=:`; git's default message is used as is). Where a message is written (a merge after resolving conflicts, amend, `reword` in interactive rebase), evoeditor's commit document is opened first, and the confirmed contents are passed with `-F`.
- **Decision (keys)**: No default keys are added. The operations are used from a new menu heading "Git" and the palette. Only the keys inside list tabs (branches, stashes, history, tags, remotes) are defined for those contexts. Clicking the branch name in the status bar opens the branch list. The exception is moving between conflict blocks (ADR-0076). → Revised by ADR-0077 (entry keys, letter keys in list tabs, Alt+digit for conflicts, menu rework).
- **Decision (jobs)**: As in ADR-0069, write operations in one repository run one at a time in order. Operations that use the network (pull, clone, `git.fetch_all`, pushing tags, force push) show progress in the status bar and can be stopped with `git.cancel`.
- **Reason**: Not letting files rewritten by git differ from open documents continues the safe saving of NFR-1xx. Making discard operations restorable from the local history protects them with the same safety net used outside Git. Following git's settings gives the same results as git outside (same reason as ADR-0069).
- Rejected options: running the operation and leaving unsaved documents as they are (on reload they differ from the unsaved contents, and one of them is lost). Making a stash before discarding (the stash list gets cluttered, and users rarely notice).
- **Addendum** (2026-12-20. Follows the addendum to ADR-0074. Confirmed): Removing untracked files at once (clean) and deleting remote branches are also operations that show a confirmation box. clean sends the files to the recycle bin.

## ADR-0076 Resolving conflicts (the free edition resolves with markers; the three-way screen stays paid)

**Confirmed** (2026-12-20, confirmed by the user as recommended). FR-504 (the three-way merge screen) stays paid and does not change. The free edition resolves conflicts by handling, inside the document, the conflict markers that git writes (`<<<<<<<`, `=======`, `>>>>>>>`, and `|||||||` in the diff3 style). Details are in 04 §10.7.3 and 05 §2.8.1.

- **Decision (conflict blocks)**: In the document of a file with a conflict (`U` in the Git status), Core holds each set of markers as a "conflict block". A block holds the ranges of the current side (ours), the base (diff3 only), and the incoming side (theirs). Decorations are put on the marker lines and on each side (styles `conflict.marker`, `conflict.ours`, `conflict.base`, `conflict.theirs`). Edits map the block positions, and a block whose markers are broken is dropped. Blocks are searched even in documents over 2MB (only marker lines are examined, so it is light).
- **Decision (operations)**: `conflict.take_ours` (keep the current side), `conflict.take_theirs` (keep the incoming side), `conflict.take_both` (both, current side first, then the incoming side), `conflict.take_base` (go back to the base. diff3 only). They act on the block under the cursor, as one edit that undo reverts. F7 and Shift+F7 move to the next and previous block (`conflict.next`, `conflict.previous`. Only in documents with conflict blocks. Same feel as F7 in diff views).
- **Decision (per file)**: On a conflict row of the change list, the whole file can be set to one side (`git.take_ours_file`, `git.take_theirs_file`. `git checkout --ours` or `--theirs`. The previous contents are copied to the local history). Non-text files are resolved only this way. The current side and the incoming side can be compared in a side-by-side diff view (two-way, read-only) (`git.compare_conflict`).
- **Decision (marking resolved)**: Pressing Space (`git.stage`) on a conflict row marks it resolved (`git add`). If markers remain in the document, a confirmation is shown. For a conflict where one side deleted the file, ask "Keep" (`git add`) or "Delete" (`git rm`).
- **Decision (boundary with the paid edition)**: The conflict block model (ranges and the contents of each side) is exposed as a boundary type. The paid edition's three-way merge screen (FR-504) is built with this type and the composite view (05 §2.6). The contents of the paid screen are not written here (ADR-0002).
- **Reason**: If the free edition cannot resolve conflicts, pull and merge are not practical. Resolving on marker lines is the basic method widely used with ordinary git, and it can be kept separate from the three-way screen (FR-504).
- Rejected options: putting all conflict resolution in the paid edition (pull and merge in the free edition would not be practical). Moving the three-way screen to the free edition (changes the decision of FR-504; needs the user's judgment). Not handling markers and leaving it to outside tools (ADR-0068 as is; does not match this request).

## ADR-0077 Using Git with the keyboard alone (revises the key decision of ADR-0075)

**Confirmed** (2026-12-20. The user decided the direction: put the key and menu fixes into v0.6.0. The user also confirmed the key table on the same day). Revises "Decision (keys)" of ADR-0075 (no default keys are added). One reason for choosing a TUI is that it can be used without a mouse. The v0.6.0 review found that there is no key to enter Git, that merging from the "Git" menu takes about 22 key presses from F10, that choosing a side of a conflict block needs the palette, and that list tabs do not show which keys work. Details are in 04 §10.7.2, 05 §2.8.1, §3.3, and §7.1.1.

- **Decision (entry)**: Ctrl+Shift+G opens the change list (`git.changes`). Alt+F, Alt+E, Alt+S, Alt+V, Alt+G, and Alt+H open that menu heading directly (`menu.open_file` and so on). In terminals where Ctrl+Shift+G cannot be told apart from Ctrl+G (many Linux terminals), Alt+G opens the Git menu and Enter picks "Change list" at the top.
- **Decision (keys in list tabs)**: In list tabs (read-only), one letter key performs an operation.

  | Context | Keys |
  |---|---|
  | `changes` (change list) | Enter open, Space stage (as before), A stage all, U unstage all, D discard, C commit, F fetch, P pull, H push, B branch list, S stash, I add to `.gitignore`, O and T on a conflict row take the current side or the incoming side for the whole file |
  | `branches` (branch list) | Enter switch, F2 rename, Delete delete (as before), N create, M merge the branch on this row, F fetch, P pull |
  | `stashes` (stash list) | Enter contents, Delete delete (as before), A apply, P pop, S stash |
  | `conflict` (a document with conflict blocks) | F7, Shift+F7 next and previous (as before), Alt+1 current side, Alt+2 incoming side, Alt+3 both, Alt+4 base (with diff3) |

  When Japanese input is on, letter keys are taken by the terminal's conversion and do not arrive (full-width letters typed in full-width alphanumeric mode are treated like half-width ones). Upper and lower case are not bound to different operations (a letter made upper case by Caps Lock is treated as the lower-case key when it has no binding of its own). Enter, Space, F2, Delete, and Alt+digit arrive even when Japanese input is on.
- **Decision (key hints)**: The first line of a list tab (above the heading rows) shows the keys that work in that context. It is made from the current key bindings and follows changes in `keymap.toml`. The end of the line adds "turn Japanese input off to use letter keys". When the cursor is inside a conflict block, the left of the status bar shows the conflict keys.
- **Decision (menu)**: Separators are added to menus. "Git" is narrowed to everyday operations, split by separators: change list, commit, amend / fetch, pull, push / branch list, create, switch, merge / stash, stash list / continue, abort / Other Git operations…. "Other Git operations…" (`git.more`) opens the palette filtered by `git`. Operations removed from the menu can still be used from the palette and `keymap.toml`.
- **Decision (when unavailable)**: The palette and menus show Git commands that cannot be used now in a dim color, and choosing one reports why. When the open folder is not trusted, choosing one shows the trust confirmation (05 §2.10). Continue, abort, and skip are dim when no operation is in progress. When no repository is found, they are not shown, as before.
- **Decision (more confirmations)**: `git.abort` and `git.skip` also show a confirmation box (default button "Cancel"), because conflicts resolved partway are lost. Added to "confirming operations that are hard to undo" of ADR-0075.
- **Reason**: Operations that can be done with the mouse must also be reachable with the keyboard alone, in few key presses (the reason for choosing a TUI). One-letter operations do not clash with editing in a read-only list. Alt+letter menus match the Windows convention. With hint lines, the keys can be used without memorizing them.
- Rejected options: Alt+letter for keys in list tabs (arrives even with Japanese input on, but clashes with the Alt+letter menu headings and takes more effort). Nested Git menus (a large change to how menus are built). Only Ctrl+Shift+G (does not arrive in many Linux terminals).
- → ADR-0078 adds keys that arrive on every OS and terminal (Ctrl+Shift+G becomes Ctrl+K G, Alt+letter keys become aliases, Alt+digit for conflicts becomes Ctrl+K digit).
- → ADR-0080 removes the Alt+letter and conflict Alt+digit default keys.

## ADR-0078 Using the same keys on every OS and terminal (reworking the default keys and widening the key settings)

**Confirmed** (2026-12-20. The user decided the direction: use the same keys on every OS as far as possible, Mac included; the default keys may change for this; keys can be changed freely in a settings file. The user also confirmed the key table and the details of the settings on the same day, after trying them on the PC). Revises the default keys of ADR-0036, ADR-0046 and ADR-0053 to ADR-0077. Widens the key settings (ADR-0046). Details are in 05 §3.3, §3.5, §7.1.1 and 06 §6.4.

Until now the keys followed common Windows editors, and other keys were added for terminals where they did not arrive. A survey showed that terminals and OSes take many keys.

- Windows Terminal: Ctrl+Shift+P, Ctrl+Shift+F, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+Shift+Home/End. With two or more panes, Alt+arrows and Alt+Shift+arrows.
- Linux terminals: GNOME Terminal and Konsole do not send Ctrl+Shift+letter apart from Ctrl+letter (Ctrl+Shift+Z arrives as Ctrl+Z, so redo becomes undo). Both use Alt+1 to 4 for their own tabs. kitty, WezTerm and Konsole use Ctrl+Shift+letter and Ctrl+Shift+arrows for their own features. tmux takes Ctrl+B and does not tell Ctrl+Enter from Enter.
- Desktops and OSes: GNOME uses Ctrl+Alt+Up/Down to switch workspaces. macOS uses Ctrl+Space (input source), Ctrl+Up/Down and Ctrl+Left/Right (Mission Control and Spaces).
- macOS terminals: Option often does not arrive as Alt by default. F keys are pressed with Fn. Cmd is taken by the terminal app.
- Other apps: Chrome's Gemini takes Alt+G.

- **Decision (keys that arrive everywhere)**: The following keys are "keys that arrive everywhere".
  - Ctrl+letter (without Shift; except Ctrl+Space)
  - F1 to F12 (on a Mac, pressed with Fn)
  - Arrows, Home, End, PageUp, PageDown and each with Shift
  - Enter, Tab, Shift+Tab, Esc, Backspace, Delete, Space, letters
  - One of the keys above pressed after the prefix key Ctrl+K (below)

  Everything else (Ctrl+Shift+…, Alt+…, Ctrl+Alt+…, Ctrl+Tab, Ctrl+Enter, Ctrl+Space, Ctrl+PageUp/PageDown, Ctrl+arrows, Ctrl+/, Ctrl+F6 and so on) is a "key that does not arrive in some terminals".
- **Decision (how default keys are built)**: Every operation that has a default key gets at least one key that arrives everywhere. Keys that do not arrive in some terminals are kept as "aliases" of the current keys (they still work where they arrive). Menus, the palette, help and the hint lines of lists show the keys that arrive everywhere first. Every command can be used from the menu or the palette, and both open with keys that arrive everywhere.
- **Decision (prefix key)**: Adds sequences where Ctrl+K is pressed and released, then one more key is pressed (for example Ctrl+K G). Ctrl may be held for the second key (Ctrl+K Ctrl+G is the same). After Ctrl+K, the status shows "Ctrl+K …", and Esc cancels. A key with no binding is reported and does nothing. When Japanese input is on, letters do not arrive, and this is reported. There is no timeout. The former Ctrl+K (hover) moves to Ctrl+K I.
- **Decision (key table)**: Main changes (left is now, right is the proposal. The current keys stay as aliases):

  | Operation | Now | Key that arrives everywhere |
  |---|---|---|
  | Command palette | Ctrl+Shift+P, Alt+P | **F1**, Ctrl+K P |
  | Help (key list) | F1 | Ctrl+K H |
  | Menu | F10, Alt | F10, Ctrl+K M. Once open, the heading's first letter (F, E, S, V, G, H) moves to that heading |
  | Save as | Ctrl+Shift+S | Ctrl+K S |
  | Redo | Ctrl+Y, Ctrl+Shift+Z | Show **Ctrl+Y** in hints |
  | Search the whole project | Ctrl+Shift+F, Alt+Shift+F | Ctrl+K F |
  | Change list (Git) | Ctrl+Shift+G | Ctrl+K G |
  | Next tab, previous tab | Ctrl+Tab, Ctrl+PageDown/PageUp, Ctrl+F6 and others | Ctrl+K Tab, Ctrl+K Shift+Tab |
  | Show or hide the tree | Ctrl+B | Ctrl+B, Ctrl+K T (inside tmux) |
  | Wrap | Alt+Z | Ctrl+K Z |
  | Move and select by word | Ctrl+Left/Right, Ctrl+Shift+Left/Right | Ctrl+K Left/Right, Ctrl+K Shift+Left/Right |
  | Select to the start and end of the document | Ctrl+Shift+Home/End | Ctrl+K Shift+Home/End |
  | Delete by word | Ctrl+Backspace, Ctrl+Delete | Ctrl+K Backspace, Ctrl+K Delete |
  | Go back to the previous position | Alt+Left | Ctrl+K B |
  | Move lines up, down | Alt+Up/Down | Ctrl+K Up/Down |
  | Duplicate lines down, up | Alt+Shift+Down/Up | Ctrl+K D, Ctrl+K Shift+D |
  | Toggle comment | Ctrl+/ | Ctrl+K / |
  | Select all matches | Ctrl+Shift+L | Ctrl+K L |
  | Add a cursor above, below | Ctrl+Alt+Up/Down | Ctrl+K Shift+Up/Down |
  | Completion | Ctrl+Space | Ctrl+K Space |
  | Hover | Ctrl+K | Ctrl+K I |
  | List of keys in effect | none | Ctrl+K K (new command `help.keys`) |
  | Choose a conflict block | Alt+1 to 4 | Ctrl+K 1 to 4 |
  | Toggles in the search input | Alt+C, Alt+W, Alt+K, Alt+R, Alt+I | Ctrl+K C, W, K, R, I |
  | Replace all | Ctrl+Alt+Enter, Alt+A | Ctrl+K A |
  | Confirm a commit or a replacement | Ctrl+Enter, Ctrl+D | Show **Ctrl+D** in hints |
  | In the tree, go to the parent, make the chosen folder the root | Backspace, Alt+Up, Alt+Down | Backspace, Ctrl+K Up, Ctrl+K Down |

  The letter keys of list tabs (ADR-0077), Ctrl+letter keys and F keys stay as they are.
- **Decision (key settings)**: `keymap.toml` (ADR-0046) is widened as follows.
  - `key` can hold two keys pressed in sequence, separated by a space (`"ctrl+k g"`). Only a key with Ctrl or Alt can be a prefix.
  - `os` limits the binding to some OSes (`"windows"`, `"linux"`, `"macos"`, as a string or an array). When omitted, the binding is used on every OS.
  - `when` accepts the names of all contexts (`editor`, `input`, `confirm`, `menu`, `palette`, `diff`, `tree`, `results`, `changes`, `commit`, `completion`, `hover`, `branches`, `stashes`, `commit_view`, `conflict`).
  - The new command `help.keys` shows the keys in effect (defaults plus `keymap.toml`) in a new tab, in a form that can be pasted into `keymap.toml` as is. `evoeditor --keys` prints the same from a terminal.
  - The new command `settings.open_keymap` opens `keymap.toml` in a tab ("File" menu). On the first start, a template with only explanations is written (no bindings; until bindings are written, the defaults apply).
  - Saving does not apply the file while running; it applies on restart (as before).
    - Addendum (v0.6.9, ADR-0088): This was changed so that saving rereads the file at once.
- **Decision (Mac)**: Keys are built so that they also arrive in Mac terminals (Cmd is not used, because the terminal app takes it). No setting that sends Option as Alt is needed (every Alt key is an alias). When to start distributing a Mac build stays OQ-07.
- **Reason**: One rule (Ctrl+letter, F keys, keys after Ctrl+K) gives the same steps on every OS and terminal. The current keys stay as aliases, so current habits keep working. With few free Ctrl+letter keys, a prefix key lets operations grow without changing how they are remembered.
- Rejected options: Different default keys per OS (the steps would differ). Building around Alt+letter (does not arrive on a Mac or with Chrome). Esc as the prefix (Esc is used to cancel, and some terminals make it hard to tell from Alt). Removing the current keys (current habits would change). Using Cmd (taken by the terminal app).
- → ADR-0080 removes every default alias key that uses Alt.

## ADR-0079 Details of the v0.6.1 history operations

**Confirmed** (2026-12-21. The scope was confirmed in ADR-0074. This records the details decided during implementation and the changes from 04 §10.7.4 and 05 §2.8.1. The user confirmed it after trying it on the PC). Details are in 04 §10.7.4, §10.7.8, 05 §2.8.1, §3.3, §3.5, §5.4, §7.1.1, §7.3, and 06 §6.4.

- **Decision (history list)**: Read 500 entries at a time. Instead of reading automatically when scrolled to the bottom, pressing Enter on the last row "… read more" adds the next 500 and reads again (the graph stays connected). When the status changes and the list is read again, it reads as many as were read. A row shows the graph, short hash, time, author, ref names, and subject in that order. The graph changes color every two columns, and the hash, time, author, and ref names are colored too (borrowing syntax color names). The file history has no graph (`--follow`). The history is read from the current HEAD.
- **Decision (keys in context `log`)**: Enter opens (commit contents, or read more), F filters, N creates a branch from the row, C switches to the row, D compares with the row's version (file history only), R compares ranges. They are letter keys, so they reach on every OS and terminal (ADR-0078). The first row shows a hint (ADR-0077).
- **Decision (menu)**: Add "History" to the "Git" menu (before the branch list, after a separator). Add "Toggle Ignore Whitespace in Diff" to the "View" menu. The other v0.6.1 commands are used from the palette and `git.more`.
- **Decision (filter)**: Three fields in the input box (message, author, path). Empty fields are not used. Fixed strings, case-insensitive. Used in a history list tab, it filters that tab; used elsewhere, it opens the repository history. The heading row and the tab name show the condition.
- **Decision (switch to a past commit)**: On a history row, the row's commit; elsewhere, the input box asks for a version. The confirmation box defaults to "Cancel". Uses `git switch --detach`.
- **Decision (compare with a past version)**: The input box starts with `HEAD`. Used on a row of a file history, it opens that file (after loading, if it was not open) and compares it with the row's commit version. If the file does not exist in that version, the left is empty.
- **Decision (compare ranges)**: Two fields in the input box (left version, right version). The first field may also hold `A..B` or `A...B` (from the fork point). Used on a branch list row or a history row, the left is filled with `HEAD` and the right with that row. When comparing from the fork point, the left version used to open a file is the fork-point commit (`git merge-base`).
- **Decision (version names)**: Entered version names that start with `-` or contain whitespace or control characters are refused. They are passed to git after `--end-of-options`.
- **Decision (ignore whitespace)**: Toggled per diff view. Differences in trailing whitespace and line endings are ignored, and runs of spaces and tabs (including leading indentation) count as one space. Lines treated as equal are shown in the document's form. While ignoring, the title shows "(ignoring whitespace)", and hunk and line staging are refused (because the lines would not match what is applied to the index). Comparing again keeps ignoring.
- **Decision (line-level staging)**: The lines in the selected range (if the range ends at the start of a line, that line is not included; multiple cursors are combined). The index content is rebuilt by walking the diff lines in order. A last line without a line ending is kept as is. If only unchanged lines are selected, a notice is shown.
- **Decision (blame)**: The column shows "short hash, date, author". Only the first of consecutive rows from the same commit. Uncommitted rows and edited rows show "Uncommitted". Nothing is shown on the empty line after the last line ending. The column width is `git.blame_width` (28 by default, 8 to 80) plus one separator column. Style `ui.gutter.blame`. When the cursor row is committed, the status bar shows its short hash and subject. If git cannot compute it, the column is removed and a notice is shown.
- **Decision (boundary)**: Add `ViewModel::blame_width` and `Gutter::blame` to the view model (additions only. Following ADR-0002, the paid edition keeps drawing as before with the default values).
- **Reason**: Reading more automatically runs git every time the view reaches the bottom and moves the cursor. Reading with Enter does the same with the keyboard alone. Applying a hunk of a whitespace-ignoring diff to the index would also bring in the ignored whitespace differences.
- Rejected options: Reading the history with `--all` (differs from the spec and changes what the filter means). Coloring blame by commit boundaries (hard to tell apart with few terminal colors).


## ADR-0080 Removing every default key that uses Alt (revises ADR-0077 and ADR-0078)

**Confirmed** (2026-12-21. Chosen by the user). Revises the default keys with Alt that ADR-0077 and ADR-0078 kept as aliases. Details in 05 §2.8.1, §3.3, §7.1.1.

- **Background**: On Windows, Alt+G and others are taken by another app (an AI launcher) and never reach evoeditor. The v0.6.1 test steps also wrongly used Alt+G. Alt keys do not arrive on a Mac or with Chrome either (ADR-0078).
- **Decision (keys removed)**: Remove every default key that includes Alt (Alt+letter, Alt+digit, Alt+arrows, Alt+Shift+…, Ctrl+Alt+…). This covers Alt+F, Alt+E, Alt+S, Alt+V, Alt+G and Alt+H for menu headings, Alt+P for the palette, Alt+Shift+F for project search, Alt+Z for wrap, moving and duplicating lines, Ctrl+Alt+↑↓ to add cursors, Alt+← to go back, Alt+↑↓ in the tree, Alt+1 to 4 for conflicts, Alt+C, W, K, R and I for search options in input fields, and Alt+A and Ctrl+Alt+Enter for replace all. Each still has a key that arrives everywhere under ADR-0078 (a key after Ctrl+K, an F key, or a letter after the menu opens).
- **Decision (kept)**: Pressing and releasing Alt alone still opens the menu (05 §3.3). It is not combined with another key, so other apps rarely take it. Alt+click to add a cursor (a mouse operation) also stays.
- **Decision (hints)**: Key labels in help, menus and the palette are built from the current key bindings. Commands that open a menu heading are shown as "F10 → G" and "Ctrl+K M → G" (the menu key followed by the heading letter). Alt alone is not shown in these pairs.
- **Decision (settings)**: Anyone who wants Alt keys can add them in `keymap.toml` (ADR-0046, ADR-0078). The removed keys do nothing by default, even in terminals where they arrive.
- **Reason**: Using aliases that some terminals never receive in hints or test steps leads to the same mistake again. With only keys that arrive as defaults, the steps are the same on every OS.
- Rejected options: Removing only Alt+G (other Alt keys can fail to arrive for the same reason). Keeping them as aliases but hiding them from hints (they would still appear in help and the key list, and not work when tried).

## ADR-0081 Details of tags, remotes, clone, init, submodules, and name and email in v0.6.2

**Confirmed** (2026-12-21. Decided by the user after trying it on the PC). Sets the details of the v0.6.2 scope of ADR-0074. Details in 04 §10.7.1, §10.7.5 and 05 §2.8, §2.8.1, §3.3, §5.4.

- **Tags**: `git.tags` opens a list tab (context `tags`). Annotated tags get `@`. Keys: Enter opens the commit, N creates, H pushes to the remote, Delete deletes. In the history (context `log`), T creates a tag on the selected commit. The create input has two fields, name and message. With a message the tag is annotated (`git tag -a -m`); without one it is lightweight. Deleting a remote tag (`git.tag_delete_remote`) asks first.
- **Target remote**: Pushing a tag or deleting a remote tag uses the upstream remote of the current branch, else `origin`, else the first remote. With no remote, a notice is shown.
- **Remotes**: `git.remotes` opens a list tab (context `remotes`). Keys: N adds, E changes the URL, F2 renames, Delete removes (asks first), F fetches from all remotes. Displayed URLs show the password part as `***`. The URL input starts empty (so a masked URL is never copied back). A URL with a password or token is refused, with a hint to use the credential mechanism (ADR-0071).
- **prune**: The setting `git.fetch_prune` (default false) applies to both `git.fetch` and `git.fetch_all`.
- **clone**: The `git.clone` input has three fields: URL, parent folder and folder name. `owner/repo` becomes a GitHub URL. The default parent is the same place as init (see init below; when that is inside a repository, the repository's parent). When done, the folder becomes the tree root and the trust confirmation screen appears.
- **init**: The target of `git.init` is the folder selected in the tree when the tree is shown (the parent for a file), else the tree root, else the current document's folder. The confirmation box shows the target's full path, and it runs after asking (chosen by the user on 2026-12-21. The first proposal used only the tree root, which was hard to check on screen). It refuses inside an existing repository. When done, the folder is opened again.
- **Finding the commands**: clone and init work without a repository. "More" in the Git menu (`git.more`) also opens without a repository.
- **Submodules**: The change list and the tree show `S` (`S*` when its contents changed; color name `tree.git.submodule`). Enter on an S row in the list moves the tree root to that submodule (Backspace goes back). The branch in the status bar reads `git:name:branch`. `git.submodule_update` (`--init --recursive`) and `git.submodule_add` (two fields, URL and path) are added. Choosing the repository per document, as the spec said, is left for a later version; v0.6.2 moves the root instead.
- **Name and email**: `git.set_identity` shows a two-field input filled with the current values, then asks "This repository", "All repositories (--global)" or "Cancel". The notice shown when a commit lacks a name points to this command.
- **Boundary**: Adds `Submodule` and `SubmoduleModified` to `GitMark` (additive only, so `CONTRACT_VERSION` stays, as in v0.6.1).
- Rejected options: Passing the tag message through a file (`-F`) (a one-line input is enough). Treating each opened document of a submodule as a separate repository (that would turn Core's single Git state into several, a large rework). Prefilling the remote URL input with the current URL (only the masked form is held).

## ADR-0082 Details of rebase, cherry-pick, revert, and reset in v0.6.3

**Confirmed** (2026-12-21. Decided by the user after trying it on the PC). Sets the details of the v0.6.3 scope of ADR-0074. Details in 04 §10.7.6 and 05 §2.8.1, §3.3, §3.5.

- **History list keys**: Adds to context `log`: P cherry-picks (`git.cherry_pick`), V reverts (`git.revert`), X resets (`git.reset`), I starts an interactive rebase (`git.rebase_interactive`, using that row as the base). The first line of the list shows them too. Outside the history list, each of them asks for a commit in an input field. The default base of an interactive rebase is `@{upstream}` when there is an upstream, else `HEAD~3`.
- **Cursor when a list opens**: When a Git list tab (history, branches, stashes, tags, remotes, and so on) opens with the cursor on the first line (the key guide), the cursor moves to the first item row, so that letter keys act on that row right away (2026-12-21: in the check on the PC, pressing V right after opening the history showed an input field, which was confusing).
- **rebase**: `git.rebase` chooses the target in the branch box (the same as merge). When it finishes, a notice says "Rebased". When it stops on conflicts, resolve them with the markers in the document and continue with `git.continue`, as in v0.6.0.
- **Todo list document**: The tab is named "Rebase plan (after <base>)". `#` lines at the top give the confirm keys, the words that can be used (the short forms `p`, `r`, `e`, `s`, `f`, `d` also work), and, when the list has pushed commits, a note about that. Before confirming (Ctrl+Enter, Ctrl+D), the text is checked: a line with an unknown word or a commit that is not in the list gets "Cannot read line N", an empty list asks to use drop, and squash or fixup as the first entry is refused. A commit whose line is deleted is dropped (as in git). Closing this document does not ask to save.
- **Passing the plan to git**: The edited plan is written to `.git/evoeditor-rebase-todo`, and `GIT_SEQUENCE_EDITOR` is set to `"<evoeditor executable>" --git-sequence-editor "<that file>"`. This entry point of evoeditor copies the file over git's todo file and exits. The file is removed afterward.
- **reword**: `reword` in the plan is passed as `edit`. When the place where git stopped (the last line of `rebase-merge/done`, which keeps the original hash) is a commit marked reword, the commit document opens in amend form ("Edit the commit message and press Ctrl+Enter to continue"). After the commit, the rebase continues automatically. When it stops at an `edit` that is not a reword, a notice says to continue with "Git: Continue" after the changes.
- **Pushed check**: Decided by whether the oldest commit of the range to rewrite (`<target>..HEAD`) is in the upstream. Without an upstream, nothing counts as pushed. When pushed, rebase, interactive rebase, and undoing the last commit show a confirmation box (default "Cancel"). When not pushed, they run directly.
- **reset**: A confirmation box offers `soft`, `mixed`, `hard (discard changes)`, and "Cancel" (default "Cancel"). Below the box, the meaning of each, and a pushed note when pushed, are shown. `hard` first copies the tracked files with changes to be discarded (`git diff --name-only <target>`) to the local history. In git 2.43, `reset` does not accept a revision after `--end-of-options`, so a revision starting with `-` is refused and the command is `git reset -q --<mode> <revision> --`.
- **Undo the last commit**: `git.undo_last_commit` is `git reset --soft HEAD~1`. When not pushed, it runs without asking and says "The changes stay staged".
- **Operations that rewrite the working tree**: rebase, interactive rebase, cherry-pick, revert, and `reset --hard` first ask to save unsaved documents (ADR-0075).
- **Boundary**: The boundary types do not change.
- Rejected options: Letting git edit the plan directly in the evoeditor screen (the screen would have to wait until git finishes). Editing reword messages inside the todo list (messages longer than one line could not be handled).

- **Addendum** (2026-12-21): The todo list document and the handling of reword are revised into a list by ADR-0083 (v0.6.4).

## ADR-0083 Make the interactive rebase plan a list (v0.6.4)

**Confirmed** (2026-12-21. The user chose the form and confirmed it after trying it on the PC). Revises "todo list document" and "reword" in ADR-0082. Details in 04 §10.7.6 and 05 §2.8.1, §3.3.

- **Why**: In v0.6.3 the plan was a text document, and the word at the start of a line was retyped by hand. The check on the PC found that typing the words is tedious, that with Japanese input on they become full-width, that it is not visible what squash or fixup melds into, and that reordering, starting, and cancelling are hard to find (2026-12-21, the user). Review: https://claude.ai/artifact/YZRdAtuvCoC6E4YbXu9drv . The user chose option A (a list).
- **List form**: The plan is a read-only list like the other Git lists (context `rebase_todo`). The first line is the key guide, the second the heading "Rebase plan (after <base>): N → M commits" (M is the number of commits afterward). Plan lines are "action hash subject". Lines that meld into the line above are indented with `└`, and dropped lines are dimmed. When it opens, the cursor is on the first plan line.
- **Keys**: P pick (`git.todo_pick`), R change the subject (`git.todo_reword`), E stop there (`git.todo_edit`), S squash into the line above (`git.todo_squash`), F fixup into the line above, dropping the message (`git.todo_fixup`), D drop (`git.todo_drop`), Space cycles the action (`git.todo_cycle`; reword, which asks for a subject, is skipped), Shift+↑↓ and Ctrl+K ↑↓ move the line (`git.todo_move_up`, `git.todo_move_down`), Ctrl+Z undoes one step (`git.todo_undo`), Enter opens the commit (`git.todo_show`), Ctrl+D and Ctrl+Enter start (`git.rebase_todo_confirm`), Esc cancels (`git.todo_cancel`; nothing changes). Full-width letters and Caps Lock capitals count as the same keys. All of them are in the palette as "Git: Rebase plan: …".
- **Preventing mistakes**: Making the first non-dropped line S or F is refused at once with a notice. When reordering leads to that, a notice is shown, and starting is refused too. When everything is dropped, it does not start.
- **reword in place**: R shows an input field filled with the current subject. The new subject is shown at the right of the line as `→ 「…」`. After the start, when the place git stopped (the last line of `rebase-merge/done`) is a commit whose subject is to change, evoeditor changes the subject of HEAD (`commit --amend`; the lines from the second stay; hooks run) and continues automatically. No commit document opens.
- **Starting**: Ctrl+D shows a confirmation box "Rebase N commits into M. Start?" (with a pushed note when pushed). After the start, the list closes.
- **Pressing an unused character**: In Git lists (the change list, list tabs, and the rebase plan), an unused letter shows `"Q" is not used in this list`, and a non-letter character (when Japanese input is on) shows "Japanese input seems to be on. Turn it off …" instead of "This document cannot be edited". A single character committed by Japanese input counts as the key (2026-12-21: in the check on the PC, only "read-only" was shown, which was confusing).
- **Boundary**: The boundary types do not change.
- Rejected options: Keeping the text document form as well (option B; more to build and test). Keeping the document form and adding a guide and keys (option C; the view of the melding and the consistency with other lists do not improve). Editing reword subjects in the commit document (the v0.6.3 form; a document opening suddenly after the start is confusing).

## ADR-0084 Strengthen the file tree as a file manager (v0.6.5–v0.6.8)

**Confirmed** (2026-12-21. The user decided the scope, the version split, and the split between the free and paid editions). Details such as keys and wording were also confirmed after checking on real hardware (2026-12-22). Details are in 05 §2.7.1, §7.1.1, and 08 §6.10.1.

- **Reason**: In v0.6.4 the tree can show, open, create, rename, delete, move, and copy. However, several rows cannot be selected, typing letters does nothing, an existing name is only refused, the operations are spread over the "File" and "View" menus and are hard to find, and the tree cannot be used with the mouse. The user asked to add and organize file manager features (2026-12-21). Proposal: https://claude.ai/artifact/4BkMQeNpeZWCwFHxpw9dP4 .
- **Review viewpoints**: Each feature was checked from five viewpoints: A, whether it suits a TUI (keys that reach the app in terminals, whether it means anything inside SSH, whether it is visible in a 30-column pane); B, whether it may go into the free edition; C, safety (no lost files, no trouble on a mistaken key); D, lightness (ADR-0039); E, overlap with existing features.
- **Version split**: released as patches (addendum to ADR-0047).
  - v0.6.5, organizing so things are easy to find: the tree's context menu, the menu heading "Tree(T)", a key guide on the tree's first row, keys for new items and creating intermediate folders, duplicate, copy path, toggling ignored and hidden files, and keys for reload, collapse all, and width.
  - v0.6.6, selecting and acting on many: marks and bulk operations, jumping by the first letters, opening while staying in the tree, choices when the same name exists, undo, mouse.
  - v0.6.7, information and navigation: show in the OS file manager, open with the default app, file information, sort order, back and forward for the root, favorite folders and recent folders.
  - v0.6.8, comparing: compare two files, compare two folders.
- **Keys**: New default keys work only inside the tree (context `tree`). Alt and Ctrl+Shift+letter are not used (ADR-0078, ADR-0080). Every F key gets a Ctrl+K pair as well. The tree takes no text input, so letter keys are used for "jump by the first letters", and no destructive operation is put on them. Keys after Ctrl+K match their meaning in the editor where possible (D duplicate, C copy, I information). Every operation is available from the menu and the palette.
- **Safety**: Bulk deletion shows the count and the names and asks. Overwriting sends the previous version to the recycle bin. Undo covers only rename, move, and new, and does nothing if another program changed the same place. Moving by mouse drag is not added. The default app is not used to open executables and scripts.
- **Free and paid**: Everything listed here goes into the free edition. Folder comparison is free up to viewing the list and the diff of each file. "Sync", which copies files in bulk to make folders match, and exporting comparison results are kept as candidates for the paid edition (not decided here).
- **Not included**: a name filter box (Ctrl+P and jumping by first letters are enough), opening a terminal here (we are already in a terminal, and terminal apps differ), size and date columns (names get cut in 30 columns and every row's attributes must be read; the information box is enough), exchanging files with the OS clipboard, viewing inside archives, moving by drag.
- **Boundary**: The context menu is built as a generic element of the public side (a floating element) so the paid GUI can use it too. Boundary types change (marks on tree rows and so on), so the minor of `CONTRACT_VERSION` is raised.
- **Addendum** (2026-12-22): The content of the four versions is released together as v0.6.5. The user decided this after checking on real hardware, because everything is in one PR and one check and one signing are enough. The "Version split" above remains as the order of implementation.
- Rejected alternatives: splitting into three minor versions v0.7.0–v0.7.2 (the first proposal; the user decided on patches from v0.6.5). Putting all folder comparison into the paid edition (comparison extends the diff view, a strength of the free edition).

## ADR-0085 Show detailed version information in the Help menu (v0.6.6)

**Confirmed** (2026-12-22. The user decided to add detailed version information to the "Help" menu and to show it in a new tab in the editing area. Details such as the items shown and the wording were also confirmed when the release was decided). Details are in 05 §2.11.

- **Reason**: There was no way to see the version from inside the screen. `--version` also shows only the version number and the settings folder, not which commit it was built from or which environment it runs in. This is a problem when trying a local build and when reporting a bug.
- **Decision (entry)**: The command `help.about` ("Version Information"). It is shown at the end of the "Help" menu and in the palette. It has no default key (it can be reached with H and the arrow keys after opening the menu).
- **Decision (where)**: Shown in the editing area by adding a read-only tab (2026-12-22, at the user's direction. The first proposal was the confirmation frame at the bottom of the screen). If it is already open, that tab is brought to the front. It is closed like any other tab, without asking to save. It is not included in session restore.
- **Decision (contents)**: The version number, commit (short hash and date, with a mark if there are uncommitted changes), build (release or debug, target, rustc version), OS, terminal and number of colors, license, repository URL, executable location, settings folder, and swap and log folder.
- **Decision (copy)**: There is no dedicated copy operation; the text is selected and copied like any other document. The three location lines may contain the user's name, so they are put together at the end under a heading, so that they can be left out when pasting into a public issue.
- **Decision (build information)**: The build script of the executable's crate asks git and rustc and embeds the answers. Without git, or when built outside this repository, it shows "unknown" and does not stop the build. The build time is not included (so that the same source gives the same executable; the commit date is shown instead).
- **Boundary**: The boundary types (evo-ui) do not change. The executable passes the text through evo-app, so other executables can show their own version.
- Rejected options: Showing it in the confirmation frame with a "Copy" choice that leaves out the locations (the first proposal; the user decided on a tab). Also checking online for a new version (no silent communication; "Check for Updates" is right next to it). Also showing the versions of git and language servers (this would start child processes, which fits neither the rule of not running them in untrusted folders (ADR-0068) nor showing the information at once).

## ADR-0086 Add the remaining Git features (v0.6.7)

**Confirmed** (2026-12-22. The user decided to build first the Git features that ADR-0074 again left out, and to release them as v0.6.7. The details below were drafted during implementation, and the user confirmed them on the same day). Details are in 04 §10.7.9 and 05 §2.8.1, §3.3, §3.5.

- **Decision (scope)**: Add the following seven. A reflog screen, worktree, bisect, creating and applying patches, partial clone, sparse checkout, and Git LFS operations. All go into the free edition.
- **Decision (shared rules)**: The rules for the existing Git operations (ADR-0069, ADR-0074 to ADR-0077) apply unchanged. The PC's git is called, only in trusted folders; unsaved documents are asked about before the working tree is rewritten; and deleting or discarding is confirmed first (the default is "Cancel").
- **Decision (entry)**: No items are added to the "Git" menu; the features are opened from "More" (`git.more`) and the palette. In list tabs, single-letter keys operate on rows, and the first row shows the hints. No default key with Alt or Ctrl+Shift+letter is added (ADR-0080). The history list gets W (worktree), B (bisect), and E (patch), and the branch list gets W.
- **Decision (reflog)**: Only the movements of HEAD are shown, newest first, 500 at a time. To go back, the same "create a branch", "switch", and "reset" as in the history are used. There is no operation that deletes the reflog.
- **Decision (worktree)**: The default place for a new one is `<repository>-<branch>` next to the repository. When removing, the folder is sent to the recycle bin and then the record is cleaned up (ADR-0075). Where the recycle bin cannot be used, it asks again whether to delete completely. The branch stays. The main worktree, the worktree open now, locked ones, and ones with unsaved documents are not removed.
- **Decision (bisect)**: A dedicated tab shows the list of candidates and an estimate of the remaining steps. Good, bad, and skip are single-letter keys. Before starting, it checks that the good revision comes before the bad one. `bisect run`, which runs a command automatically, is not included (because it would run arbitrary commands).
- **Decision (patches)**: There are two ways to create one: from commits (mail format; keeps the author and message) and from local changes (the diff only). When applying a patch in mail format, "Apply as commits" or "Apply changes only" is chosen. If it does not apply as is, nothing is changed and it asks whether to try a 3-way apply. Existing patch files of the same name are not overwritten.
- **Decision (partial clone)**: It is a separate command, `git.clone_partial`, with a choice of "Fetch old contents when needed" (`--filter=blob:none`) and "Also choose which folders to check out" (`--sparse`). `--depth`, which cuts the history short, is not included (history, blame, and merges would stop partway).
- **Decision (sparse checkout)**: Only the folder-based form (cone) is handled. Folders are marked in a list, and everything changes at once when applied. If folders being removed contain files that Git ignores, the count and names are shown in the confirmation (because they can disappear with the folder and may not be recoverable). In a repository set up with patterns, only going back to everything is available.
- **Decision (Git LFS)**: Available only on a PC with git-lfs installed (otherwise a hint is shown; evoeditor does not install it). It covers tracked patterns, the file list, locks, fetching contents, setup, and cleaning up old contents. Opening the tab does not use the network. Other people's locks are asked of the remote only when R is pressed. `migrate`, which rewrites history, is not included.
- **Boundary**: The boundary types (evo-ui) do not change. Five context names are added (`reflog`, `worktrees`, `bisect`, `lfs`, `sparse`).
- **Dependencies**: To read the output of git-lfs (JSON), serde and serde_json are added to evo-vcs. Both are the same versions other crates already use, so no new crate enters the distribution (07 §3).
- Rejected options: Splitting the output by hand to avoid serde_json (file names with quotes or Japanese would be misread). Removing worktrees with `git worktree remove` (nothing stays in the recycle bin, and ignored files are deleted too). A screen for writing sparse checkout patterns (git does not recommend that form, and choosing folders is enough). Splitting the seven into several versions (all follow the existing rules and are independent of each other, so they can be checked together).

## ADR-0087 Fix defects and make small editing improvements (v0.6.8)

**Confirmed** (2026-12-22. The scope, and releasing it all as one version v0.6.8, were decided by the user. The details below were drafted during implementation, and the user tried them on a real machine and confirmed them on the same day). Details are in 04 §2.1.1, §8.1, §9.1, 05 §2.12, §3.3, and 06 §6.4, §6.5.

- **Reason**: Reviewing all the screens added up to v0.6.7 turned up small defects in the input fields, notices, and lists, and gaps in basic editing behavior that other editors have.
- **Decision (scope, defects)**: Select the text of an input field when it opens, make the titles of input fields match the situation, fix missing values in notices, do not lose notices that overlap, scroll the key list and the palette with the wheel, shorten the status text of the change list, and bring the README in line with the current behavior.
- **Decision (scope, improvements)**: Keep the indentation on a new line; match the indentation to the file and `.editorconfig`; delete, join, and sort lines and convert upper and lower case; select with double and triple click and scroll when dragging past the edge; go back and forward; give a line in the startup arguments; count characters; choose the language by hand. All go into the free edition.
- **Decision (input fields)**: A field has a selection. A field that opens with text in it has all of it selected, and typing replaces it. Arrows, Home, and End clear the selection. Fields meant to be continued (a place ending with a separator, such as the folder in "Open", and the revision `HEAD`) are not selected and have the cursor at the end. Renaming in the tree selects up to the extension.
- **Decision (notices)**: Not only the last one but the latest 100 since startup are kept, and `view.notices` (Ctrl+K W) lists them. When notices overlap with no user action in between, the most serious one (errors, then warnings, then information) stays on screen, followed by the number of hidden ones and the key.
- **Decision (checking messages)**: `xtask i18n-keys` also checks that no message argument is left out and that Japanese and English use the same arguments.
- **Decision (how indentation is decided)**: The order of strength is `.editorconfig`, what is detected from the contents of the file, then the settings (06 §6.5). Only what the Tab key inserts (tab or spaces) and the width of one level are detected; the display width of tab characters does not change. From `.editorconfig`, only `indent_style`, `indent_size`, and `tab_width` are read. Items that change the contents on save (trimming trailing whitespace, adding a final newline, line endings, and encoding) are not read, because they conflict with the rule of keeping the original bytes (NFR-104). Both can be turned off in the settings.
- **Decision (relation to trust)**: `.editorconfig` is read even in folders that are not trusted, in the same way as the display and editing keys (06 §6.5). It runs no commands.
- **Decision (keys)**: Delete lines Ctrl+K X, join lines Ctrl+K J, upper case Ctrl+K U, lower case Ctrl+K Shift+U, forward Ctrl+K Shift+B, list of notices Ctrl+K W. No Alt or Ctrl+Shift+letter is added (ADR-0080). Sorting, counting characters, and choosing the language have no key (use the menu and the palette).
- **Decision (back and forward)**: Besides going to a definition, the position before going to a line, searching, opening by file name, and opening a project search result is remembered. When F3 is pressed repeatedly, only the starting position is remembered. Unnamed documents and result tabs can also be returned to while they are open.
- **Decision (startup arguments)**: `file:line` and `file:line:column` are accepted. If a file with exactly that name exists, it is treated as a name.
- **Boundary**: Three things are added to the boundary types (evo-ui): the selection of an input field (`InputField::selection`), the text about hidden notices (`ShellModel::notice_more`), and the number of rows the pointer is above or below the pane (`PointerEvent::overflow`). The contract version is 0.7. Code that builds these types has to write the added fields.
- Rejected options: The remaining items of `.editorconfig` (for the reason above). Going one level deeper when a line ends with `{` or `:` (it needs rules for each language; to be considered in a later version). Showing several notices on several rows (the editing area would get smaller). Keeping input fields with a cursor at the end of the text as before (this was the source of the defect where typing after the existing line number or search text gave a different value).

## ADR-0088 The remaining small improvements to editing and the screen (v0.6.9)

**Confirmed** (the scope and the version. On 2026-12-22 the user decided to put everything among the candidates collected for ADR-0087, except the ones that are not urgent, into v0.6.9. The details below were drafted during implementation, and the user tried them on a real machine and confirmed them on the same day). Details are in 04 §2.1.2, §7, §7.2, §8.8, §10.1, 05 §2.13, §3.3, §4.7, §5.4, and 06 §6.4, §6.5.

- **Reason**: ADR-0087 fixed defects and the basics of editing. What remained was operating the screen (mouse, splits, colors) and reducing the steps needed in search and input fields.
- **Decision (scope, editing)**: Home and End in wrapped lines, editing in the middle of the palette and input fields, matching brackets, and trailing whitespace and the final newline on save.
- **Decision (scope, moving and searching)**: Completion in path fields, searching for the word at the cursor and for earlier terms, replacing only inside the selected range, and project-wide search and Git without an open folder.
- **Decision (scope, tabs and the screen)**: Reopen a closed tab, recent files, save all, close other tabs, pane sizes, mouse operation of tabs, the scrollbar, menus and the status bar, the line with the cursor, a light color scheme, and applying settings at once. All go into the free edition.
- **Decision (mouse and keys)**: Every mouse operation that is added is another way into an operation that can be done with keys alone. No mouse-only features are made.
- **Decision (keys)**: Only keys after Ctrl+K are added (ADR-0078, ADR-0080). No Alt or Ctrl+Shift+letter is added.
- **Decision (settings that change the contents on save)**: `editor.trim_trailing_whitespace` and `editor.insert_final_newline` are both off by default. The rule of keeping the original bytes (NFR-104) is relaxed only when the user turns them on. The cleanup is an edit that one undo reverts. The items of the same names in `.editorconfig` are not read, as in ADR-0087, so that just opening a folder does not change what is saved.
- **Decision (recent files)**: Only the names are kept, in the per-PC location. The contents are not kept. With `session.recent_files = 0`, nothing is kept.
- **Decision (without an open folder)**: Project-wide search and Git use the folder of the current file as the root. Git is looked for only when the user uses a Git operation. Just opening a file does not ask about trust either.
- **Decision (showing the tree)**: When no folder is open, Ctrl+B opens the tree with the current directory at startup as the root, without asking for a path. Being asked for a path first is hard to understand (decided by the user on 2026-12-22).
- **Decision (applying settings)**: When settings, key bindings, or themes are saved in evoeditor, they are reread and applied. When they are changed outside, `settings.reload` rereads them. They are not reread on their own. A restart is needed for `ui.language`, `git.path`, `[lsp.*]`, and `syntax.enabled`.
- **Boundary**: Size ratios in the split tree (`SplitModel::Node::weights`), scrolling to an absolute line (`ScrollAmount::ToLine`), and the selection of the palette input (`PaletteModel::selection`) are added. The contract version is 0.8. No decoration kind is added; the names of `Named` (`bracket.match`, `current_line`, `search.scope`) express them.
- Rejected options: Turning on the cleanup of trailing whitespace by default (it goes against NFR-104). Cleaning up on save according to `.editorconfig` (for the reason above). Reordering tabs and the tree by dragging (there is no matching key after Ctrl+K yet). Watching the settings files and rereading them automatically (behavior would change with half-written settings). Telling strings and comments apart when matching brackets (it needs a syntax tree, so it would behave differently in documents without highlighting and in large documents).

## ADR-0089 Make operations consistent and make focus and colors easier to see (v0.6.10)

**Confirmed** (the scope and the version. On 2026-12-22 the user decided to put these into v0.6.10: unifying how things are operated, making focus easier to see, reviewing the TUI colors, and adding more themes that can be switched. The details below were drafted during implementation, and the user confirmed them on the same day). Details are in 05 §3.6, §5.4, §5.5, §5.6, and 06 §6.4.

- **Reason**: As the kinds of lists grew, the meaning of the same key differed from list to list (F was fetch in some lists and filtering in another, Esc closed some lists and did nothing in others, and F5 worked in some lists and not in others). The selected row had only a thin mark or an underline, so it was hard to tell where keys go now. Colors had been added part by part, so the number of colors grew, and the same meaning had different colors.
- **Decision (scope)**: Unify how things are operated, how focus is shown, review the colors, add themes, and switch them from the screen. All go into the free edition.
- **Decision (common keys)**: In every list, Enter opens, Space marks, N creates, F2 renames, Delete deletes or discards, F5 refreshes, Esc closes, `/` searches or filters, and `?` shows the list of operations for the place. `list` is added to the key contexts and is looked at after the context of each list.
- **Decision (changed key)**: F in the history list changes from filtering to fetch. Filtering is `/`. F is fetch in every other Git list, so this follows them. Those who want the previous binding back can change it in `keymap.toml`.
- **Decision (list of operations)**: A box `view.actions` is added that lists the operations available in the place with their keys (`?` in lists and the tree, Shift+F10 anywhere). Operations can be chosen and run without remembering the keys.
- **Decision (focus)**: One color is decided for the focus fill, and it is used only where keys go now. The only things on the screen that get the fill are the selected row of the focused part and its heading. While a box is on top, the fill of the parts below is removed.
- **Decision (surface colors)** (**Confirmed**. Decided by the user on 2026-12-22): The background of the tree and the editing panes differs between the side with focus and the side without. Only the tree side used to change, so it was hard to tell which had focus.
- **Decision (how colors are made)**: A theme is defined by a set of thirty-odd colors with roles (grounds, text, accent, syntax, colors with meaning). The assignment to style names is the same in all themes. Color values are decided in a color space where perceived lightness is even (OKLCH), and the following rules are checked by tests: text contrast of 4.5 or more, auxiliary text 3 or more, 7 or more and 4.5 or more for high-contrast themes, a contrast of 3 or more between the focus fill and its surroundings, an upper limit on the saturation of grounds and text, at most five syntax colors, and added, removed and changed can be told apart with type 1 and type 2 color vision too.
- **Decision (eye strain)**: Pure black and pure white are not used for grounds (except white in the light high-contrast theme). Large surfaces keep low saturation, and vivid colors are used only on small surfaces.
- **Decision (themes)**: There are ten built-in themes. Dark `default` (purple), `midnight` (blue), `forest` (green), `graphite` (gray); light `light` (gray), `paper` (the color of paper), `mist` (blue); high-contrast `contrast-dark`, `contrast-light`; and `terminal` with the terminal's 16 colors. The tint of `default` stays the purple tint the user decided in ADR-0059.
- **Decision (switching)**: `view.set_theme` (Ctrl+K Y, "View" in the menu) shows a box for choosing. While choosing, the screen is shown in that color scheme; Esc restores the previous one and Enter decides. Once decided, only `display.theme` in `config.toml` is rewritten. Comments, other lines, and line endings do not change.
- **Decision (writing to settings)**: evoeditor rewrites `config.toml` only when the user decides a color scheme in the box. The result of the write is read back, and the file is replaced after checking that only this one item changes. When the way it is written cannot be checked, nothing is written, this is reported, and the chosen color scheme is used only for that run.
- **Decision (256-color terminals)**: The nearest color is chosen by how close it looks (OKLab), not by the difference in RGB. With the difference in RGB, pale ground colors turned into another tint.
- **Boundary**: Boundary types do not change. The selected row of a list is passed as `Named` decorations (`list.current`, `list.current.inactive`). The contract version stays 0.8.
- Rejected options: Detecting whether the terminal is light or dark and changing the theme automatically (startup becomes slow in terminals that do not answer. ADR-0088). Surrounding the focused pane with a border line (it becomes one column narrower on each of the top, bottom, left and right). Remembering the chosen color scheme in a file separate from the settings (it disagrees with the value in the settings, and it becomes unclear which is in effect). Changing the assignment to parts per theme too (the look differs from theme to theme, and it is hard to check the rules by tests).

## ADR-0090 Rework of background work and file operations, and renaming together (v0.6.11)

**Confirmed** (on 2026-12-22 the user decided to put seven reworks and two features into the next version. The version number and the details below were drafted during implementation, and confirmed by the user on 2026-12-23 after testing on a PC). For details see 04 §1.5, §5.6, §7.2, §8.6, 05 §2.7.1, §6.2, 06 §6.6, and 09 §4, §5.

- **Reason**: a review of the structure found places where the editor stays stuck, places where what one of two running evoeditors wrote is lost, and places that become slow with many items. The measured values are in 09 §5.
- **Decision (scope, rework)**: always return the end of background work. Put file operations in one queue. When writing the trust list and the favorite folders, do not erase what another evoeditor wrote. Search the whole project with several threads in parallel. Rebuild the tree rows less often. Reread the tree less often on watch notifications. Add checks of the rules to CI.
- **Decision (scope, features)**: progress and stopping of file operations. Renaming together. Both go into the free edition.
- **Decision (end of background work)**: even if a job crashes partway, or its thread cannot be started, a failure that fits the kind of job is always returned to the Core. A load becomes "could not open" and a save becomes "could not save", so nothing stays waiting. When a job thread crashes, the terminal screen is not closed. The failure for each kind is decided in one function that lists every kind, so that forgetting it when adding a kind does not build.
- **Decision (one queue)**: file operations from the tree run one at a time, in the order requested. An operation on several items is one job, not one job per item. A rename placed behind a long copy runs after the copy finishes. This is to avoid touching the same place at once and changing the order.
- **Decision (progress and stopping)**: an operation that takes longer than 0.3 seconds shows the number done, the total, and the current name in the status bar. `tree.stop` (Ctrl+K Q) stops the current operation and those waiting behind it. When stopped, no half-written file is left, finished items stay as they are, and the number finished is reported.
- **Decision (exit)**: when exiting during a file operation, let the user choose "Wait, then quit", "Stop it and quit", or "Go back".
- **Decision (undo)**: moving together and renaming together are fully undone with one `tree.undo`.
- **Decision (renaming together)**: F2 with two or more marks opens a tab with one name per line. Rewrite it, also with multiple cursors and replace, and confirm with Ctrl+Enter or Ctrl+D. For a different number of lines, an unusable name, a duplicate name, or a name that already exists, nothing is changed; the cursor moves to that line and the reason is shown. Items are first given a temporary name and then the new one, so a and b can be swapped. If it fails partway, everything goes back to the original names.
- **Decision (merging writes)**: for the trust list and the favorite folders, pass "what to add" and "what to remove" instead of the whole list, and reread the file just before writing to merge them. If the file is broken and cannot be read, do not write, and say so (so as not to erase the user's list).
- **Decision (number of search threads)**: follow the number of CPUs, up to 8. The order of results, the limit on their number, and what is skipped are the same as with one thread.
- **Decision (checks)**: list the functions that must not be used in the clippy settings file `clippy.toml`: `Path::starts_with`, which compares paths as they are (use the functions of ADR-0057); `std::thread::spawn`, which hides that a thread crashed or could not be started; and `encode_wide`, the Windows string conversion (use the one shared function). Places where they may be used are marked with a reason. No new CI job is needed. `clippy.toml` is not a Cargo configuration file, so it may be in the repository (ADR-0042).
- **Boundary**: the boundary types do not change. Progress is passed as a job item of the status bar. The contract version stays 0.8.
- **Addendum (Ctrl+V in the tree)**: testing on a PC showed that Ctrl+V in the tree does not work with the default settings of Windows Terminal. The terminal takes Ctrl+V and delivers a text paste instead of the key. Copy and cut in the tree also write the path to the clipboard, and a paste of the same text is treated as pasting the files (**confirmed**. 05 §2.7.1). Adding a different key for the tree was not chosen, so that the same key works as in the text.
- Rejected: running file operations in parallel (the order of touching the same place is not fixed, and it is not faster on a slow disk). Also undoing finished items when stopped (more failures while undoing; `tree.undo` can undo them). A dedicated screen for naming rules such as numbering and regular expressions (the editing features are enough). Locking the settings file and waiting in turn (if a lock is left behind, nothing can be written).

## ADR-0091 Distribute deb and rpm packages for Linux (v0.6.12)

**Confirmed** (2026-12-23, user instruction: from v0.6.12, deb and rpm packages for Linux are also part of the release. On the same day the user also confirmed the details below as implemented). This changes the Linux part of ADR-0041 and the Linux replacement in ADR-0070. Details are in 06 §6.9, §9.4 and 09 §4.

- **Decision (distributions)**: each release provides, in addition to the zip and tar.gz so far, an x86_64 deb (`evoeditor_X.Y.Z-1_amd64.deb`) and rpm (`evoeditor-X.Y.Z-1.x86_64.rpm`). The executable inside is the same as in the tar.gz (statically linked with musl), so there are no required dependencies. Only git, used by the Git features, is "recommended". The tar.gz stays.
- **Decision (settings)**: `$XDG_CONFIG_HOME/evoeditor/` is used, as with the tar.gz (ADR-0054). Removing the package does not delete the user's settings.
- **Decision (updates)**: when installed from a package, evoeditor does not replace itself. `app.check_update` and `evoeditor --update` only show the new version and the command to install it (such as `sudo apt install ./….deb`). This also applies when running as root, where writing would be possible.
- **Decision (how to tell)**: only the packages contain a marker file, `/usr/share/evoeditor/package-type` (its content is `deb` or `rpm`). It is read as `../share/evoeditor/package-type` from the executable, so a tar.gz version placed in `~/.local/bin` or `/usr/local/bin` can still update itself as before.
- **Decision (build tool)**: nfpm (MIT). It makes both from one settings file, and works in CI without the rpm tools. It is downloaded with a fixed version and SHA256. It is not part of the distribution. The settings and scripts are in `.github/package/` (the "CI definitions" of ADR-0042).
- **Decision (signing)**: the deb and rpm are also listed in SHA256SUMS, so they can be verified with the existing minisign signature. The GPG signature inside the rpm is not added. From Fedora 45, rpm refuses unsigned packages by default, but `dnf install ./….rpm` installs them with only a warning (checked on Fedora 45 on 2026-12-23). `rpm -i` needs `--nosignature`. zypper on openSUSE asks for confirmation because there is no signature.
- **Reason**: if evoeditor rewrites a file of the package, it no longer matches the package manager's records, and looks broken at the next update or verification.
- Not chosen: cargo-deb and cargo-generate-rpm (the settings are split in two). Telling by whether it is in `/usr/bin/` (cannot be distinguished from a version placed by hand). evoeditor downloading the package and installing it with `sudo` (the editor would ask for administrator rights). Adding a GPG signature right now (needs managing a new secret key: either moving it to GitHub, or a procedure to rebuild on the PC).
- To decide later: apt and dnf repositories, the GPG signature, aarch64.

## ADR-0092 Fixing defects, slow places, and duplication found in a full review (v0.6.12)

**Confirmed** (on 2026-12-23 the user decided to put the 21 items below into v0.6.12). The details below were decided during implementation, and confirmed by the user together with the version number on the same day after testing on a PC. For details see 04 §1.5, §5.2, §5.3, §5.5, §6, §7, §8.3, §10.6.1, §11.1, 05 §3.2.3, §3.5, 06 §5, §6.2, §6.7, §9.2, and 09 §4, §5.

- **Reason**: a review of the whole code found a defect where saving on Linux widens permissions, a case where searching a large file becomes very slow, and places where the same processing exists in several copies and only one was fixed. It also showed that a large rebuild is not needed, so the places found are fixed one by one.
- **Decision (scope, defects)**: fix these nine.
  1. On Linux, saving after removing read-only makes the file writable by everyone. Other users can read the temporary file while saving.
  2. On Linux, OS error numbers are read with the Windows table, and a wrong reason is reported.
  3. On Linux, special files such as named pipes make the editor hang.
  4. When the folder cannot be written, a file that can be written cannot be saved either.
  5. With two or more tabs open, the "in use" marker of the file opened first disappears.
  6. On Windows, something too large for the recycle bin may be deleted permanently without asking.
  7. With a language server that does not respond, exiting does not return.
  8. In Git, blame shows line 1 of a file with a BOM as "not committed". A commit does not appear in an open history. Change markers and blame do not appear for a path that differs only in case.
  9. In the list for renaming together and in the commit message, Shift+F10 shows no actions.
- **Decision (scope, speed and memory)**: four items: search, tab names, writing the swap, and opening by file name.
- **Decision (scope, tidying)**: eight items: the base for tests, the old and new Git paths, turning the text into bytes, comparing paths, key contexts, how Git operations are classified, what happens when a long-running thread crashes, and small fixes.
- **Decision (permissions of temporary files)**: when replacing an existing file, the temporary file and the backup are created with 0600 on Linux, and the original file's permissions are copied after the contents are written. A new file follows the user's umask as before.
- **Decision (when the folder cannot be written)**: when the temporary file cannot be created because of "no permission" and the file itself can be written, move to the direct-write procedure (04 §5.2). The backup cannot be made in the same folder, so it is put in the per-PC location, readable only by the user.
- **Decision (recycle bin)**: before sending, check the size limit of the recycle bin and the "delete without the recycle bin" setting. Something that does not fit is treated like a "place without a recycle bin", and the user is asked whether to delete it permanently.
- **Decision (writing to language servers)**: writing is done on a dedicated thread, and the side that asks does not wait. When more than 64 MB is waiting for a language server that does not respond, that language server is stopped.
- **Decision (when a thread crashes)**: a long-running thread continues with the next request even if handling one request crashes. The screen is not closed. Only the input thread, which cannot continue, restores the terminal and exits.
- **Boundary**: the boundary types do not change. The contract version stays 0.8.
- Rejected, or left for a later version: the memory of the diff view, large pastes, the speed of each character in the search field, how git is waited for, how special tabs are swapped, and how the palette keeps its state. All of them either fit the targets at today's sizes or need wide changes. Putting the backup in the OS temporary folder (not chosen, because that place is shared with other users).

## ADR-0093 Add Go, Java and PHP, and make completion faster (v0.6.13)

**Confirmed** (the scope and the version number. On 2026-12-23 the user decided to put Go, Java and PHP into v0.6.13, and to include all of the measures for faster completion below). The details decided during implementation were also confirmed by the user on the same day after testing on a PC. For details see 04 §2.1, §9.1, §9.5, §11.1 to §11.3, and 05 §2.9.

- **Reason (languages)**: among commonly used languages, Go, Java and PHP had no highlighting and could not use a language server.
- **Reason (completion)**: measurement showed that language servers answer in 5 to 45 ms, but when typing continuously the list did not appear until typing stopped. The slowness was on evoeditor's side, with these four causes.
  1. In the middle of a name, completion was not requested until typing paused for 150 ms. Each character restarted the wait.
  2. Typing while waiting for an answer canceled the request and asked again, and the answer that arrived was discarded.
  3. The whole answer was copied before reading it, including descriptions that are not used.
  4. Candidates were cut to 1,000 before filtering. A candidate after the 1,000th never appeared, however much was typed (a defect, not only a matter of speed).
- **Decision (languages)**: add Go, Java and PHP to syntax highlighting, simple highlighting, line comments (`//`), and the built-in table of language servers. The languages go from 16 to 19. The grammars are crates.io crates (all MIT) built into the executable.
- **Decision (language servers)**: Go uses `gopls`, Java `jdtls`, and PHP `intelephense --stdio` (if missing, `phpactor language-server`). As before, the ones installed on the PC are used, and evoeditor does not download them.
- **Decision (ask without waiting)**: request completion at the first character of a name, without waiting. The 150 ms wait is removed.
- **Decision (do not discard answers)**: while the same name is being typed, do not cancel the request, and map the answer that arrives onto the current text and use it. Only when the list is incomplete or no candidate matches, ask again while keeping the list shown.
- **Decision (lighter reading)**: read only the items of the answer that are used. Descriptions are not shown in the list, so tell the language server that they can be sent later, and it does not send them.
- **Decision (many candidates)**: when there are more than 1,000, keep the ones that match what was typed. Remember that there are more, and ask again when typing continues.
- **Decision (care for a list that appears early)**: since the list appears from the first character, do the following so that it does not get in the way. After closing it with Esc, do not show it automatically until that name is finished. Put a candidate equal to what was typed first, and while it is selected, Enter is a line break. Do not report failures of automatic requests (requests with Ctrl+Space are reported).
- **Addendum (asking for trust)**: testing on a PC showed that in a folder that is not a Git repository, opening a document that has a language server did not ask whether to trust the folder, and completion did not appear without any reason given. The implementation did not follow the rule in 06 §6.6, so fix it to ask when the document is opened, as the rule says. When the PC has no language server, do not ask.
- **Result**: when typing continuously (every 80 ms), the time from the first character until the wanted candidate appears went from 657 ms to 19 ms for Rust, 572 ms to 27 ms for Go, 566 ms to 83 ms for Java, 475 ms to 5 ms for PHP, and 405 ms to 14 ms for TypeScript (measured in a container on 2026-12-23 with real language servers; one example each).
- **Boundary**: the boundary types do not change. The contract version stays 0.8. The setting `lsp.auto_completion` works as before.
- Rejected: only shortening the wait (typing continuously restarts the wait, so the list still would not appear until typing stops). Asking again at every character and using only the last answer (with a language server slower than the typing, the list would never appear). Keeping all candidates (some language servers return more than 10,000, which increases memory and filtering time). evoeditor downloading and installing language servers (they are large, and it adds responsibility for updates and safety).

## ADR-0094 Seven basic features for writing code (v0.6.14)

**Confirmed** (the scope and the version number. On 2026-12-23 the user decided to put the seven features below into v0.6.14). The details under "Decision" below were also confirmed by the user on the same day after testing on a PC. For details see 01 FR-115 to FR-117 and FR-406 to FR-409, 04 §2.1.3, §2.3, §2.4 and §11.3.1, 05 §2.14, and 06 §6.4.

- **Reason**: formatting, suggested fixes, function parameters, a list of symbols, automatic closing of brackets, column selection and folding are ordinary in an editor for writing code. Without them, the editor is dropped from consideration before its strengths in Japanese and encodings are seen.
- **Decision (formatting)**: use the formatting of the language server, for the whole document and for the selection. Formatting on save is turned on with the setting `editor.format_on_save` (off by default). The answer is not applied as is; it is first turned into edits of only the parts that changed. Line endings are aligned with those of the document, and the encoding and BOM do not change. One undo takes it back.
- **Decision (suggested fixes)**: list the code actions of the language server in a picker. An edit of only the current document is applied at once. An edit that also covers other files is applied after checking it in the same list as rename. Of the commands of the language server, only those attached to the suggestion the user chose are run. Organizing imports is a command of its own.
- **Decision (function parameters)**: typing `(` or `,` shows the form of the function on one line above the cursor, with the current parameter highlighted. It is in a different place from the completion list, so both can be seen at once.
- **Decision (symbols)**: the symbols of the current document are made from the language server, or else from the syntax tree; in Markdown, from the headings. evoeditor has its own short rules for each language for picking names from the syntax tree (the rules that come with the grammars lack things in some languages). Even without a language server, this can be used in Bash, C, C++, C#, Go, Java, JavaScript, TypeScript, TSX, PHP, PowerShell, Python and Rust. Searching the whole project uses only the language server.
- **Decision (automatic closing)**: in a document whose language is known, typing `(`, `[`, `{` or a quote also inserts the closing one. In files of prose (no language) nothing is done. Full-width brackets are not covered either (Japanese input methods sometimes commit them as a pair). It is turned off with the setting `editor.auto_close`.
- **Decision (column selection)**: a mode that selects a rectangle by display columns. Inside, it is the existing multiple cursors, with one selection made for each line. When a full-width character lies across an edge, the edge is moved to the start of that character. Short lines are skipped, and selecting alone does not add spaces. What was copied as a rectangle can be pasted as a rectangle (pasting adds the spaces needed to align the columns).
- **Decision (folding)**: the ranges to fold are decided from the indentation, and in Markdown from the headings. It can be used in any language, and without a language server. Folds are held by each view and are not saved. When a search or go to definition lands inside, the fold opens by itself.
- **Decision (keys)**: Alt is not used; each is one key after Ctrl+K (ADR-0080).
- **Boundary**: items are only added to the boundary types, so the contract version becomes 0.9. Added are the fold mark in the line number area (`Gutter::fold`), the function parameters (`ShellModel::signature`), and the display column of the mouse (`PointerEvent::col`).
- Options not taken: calling formatting tools (rustfmt, prettier and so on) directly (this adds settings for each language and the danger of running arbitrary commands). Asking the language server for the folding ranges (they cannot be used until it is connected, and answers arrive late. This is considered after seeing whether indentation is enough). Adding spaces to short lines in column selection (lines that were not touched would change). Also inserting full-width closing brackets. Turning on formatting on save by default (unintended differences would appear).

## ADR-0095 Strengths in Japanese and encodings (v0.6.15)

**Confirmed** (the scope and the version number. On 2026-12-24 the user decided to put the three items below into v0.6.15 and to keep winget on hold). The details under "Decision" below are also **confirmed** (the user tried them on a PC and approved them on 2026-12-24). For details see 01 FR-118, FR-119, FR-205 and FR-305, 04 §2.1.4, §2.5, §7.3 and §7.4, 05 §2.15, and 06 §6.4.

- **Reason**: full-width and half-width characters, vendor-specific characters, and CSV files in Shift_JIS come up every day in work in Japanese. In other editors and spreadsheets, characters change unnoticed, leading zeros disappear, and even lines that were not edited are rewritten. Handling these reliably is made a reason to choose this editor.
- **Decision (table view)**: show CSV and TSV with aligned columns. Nothing is added to the text; only the drawn width of the delimiters changes. Editing is ordinary editing of the text, so the bytes of parts that were not touched do not change. `.csv`, `.tsv` and `.tab` are shown as a table from the start, which can be turned off with the setting `table.auto`. Other files can also be switched with a command.
- **Decision (editing in a table)**: the contents of a cell are treated as a "value". Typing a delimiter or `"` surrounds the cell with `"` automatically so that the columns do not shift. Backspace and Delete do not cross the edge of a cell. Tab and Enter move between cells. To add a column by typing the delimiter itself, turn the table view off first.
- **Decision (character check)**: list five kinds, and fix only the marked ones in one edit. Only those whose reading and appearance do not change are marked from the start (separated voicing marks, half-width katakana, and, among the characters that cannot be saved, those with a character of the same appearance). The user chooses the rest.
- **Decision (lines)**: of duplicate lines, the first is kept and the others are removed. Lines apart from each other are also compared. Extracting matching lines does not change the original document, and the result goes to a new tab. In table view, both work on records (one entry, including line endings inside cells) rather than lines.
- **Decision (keys)**: Shift and a letter after Ctrl+K (ADR-0080). Shift+C for the character check, Shift+V for the table view, Shift+X for removing duplicate lines, and Shift+F for extracting lines.
- **Decision (width of symbols and half-width katakana)**: testing on a PC showed that the character after ① overlapped and that the columns after "ﾃﾞ" shifted, so both are fixed. Ambiguous-width symbols used in Japanese text, such as ① and ※, are counted as two columns whatever the setting is. A half-width voicing mark adds one column. The position is given again after drawing them, so that what follows does not shift even if the terminal counts differently (06 §4.5).
- **Boundary**: the boundary types do not change (still contract 0.9). The line between columns is the named decoration `table.separator`, and the column name is shown with the general status item.
- **Not included**: filtering, sorting and totals in tables, adding and removing columns, and checking the characters of a whole folder. These are considered in later versions.
- Options not taken: a screen only for tables (search, replace, undo and multiple cursors would have to be made again, and it would be hard to keep the original way of writing when saving). Reading into cells and writing them again when saving (quotes and line endings would change). Adding a column when a delimiter is typed (just typing `1,000` would shift the columns). Marking vendor-specific characters from the start as well (some must not be changed, such as "髙" and "﨑" in names). Applying Unicode normalization (NFKC) to the document (even things whose meaning changes would change at once, such as "①" becoming "1"). Counting every ambiguous-width character as two columns by default (box-drawing lines and arrows would get extra space, making tables and code hard to read).

## ADR-0096 Strengths in the terminal (v0.6.16)

**Confirmed** (the scope and the version number. On 2026-12-24 the user decided to put the four items below into v0.6.16). The details under "Decision" below are also **confirmed** (the user tried them on a PC and approved them on 2026-12-24). For details see 01 FR-120 to FR-122 and FR-410, 04 §2.6, §5.7, §8.9 and §12, 05 §2.16, and 06 §6.3.1 and §6.4.

- **Reason**: people who use an editor in the terminal build, test, `grep`, `sort` and check logs in the same terminal. This removes the need to close the editor or move to another tab each time, and connects it with the other tools in the terminal. It also fills the largest gap from a typical IDE: going from the result of a build to the place to fix.
- **Decision (tasks)**: commands written in `.evoeditor\tasks.toml` of the folder and in `tasks.toml` at the settings location are chosen from a frame and run. Even when nothing is written, the usual commands are offered, based on `Cargo.toml`, `package.json` and so on. The output goes to a dedicated tab, and among forms such as `path:line:column`, only those whose file actually exists are treated as lines to go to. One task runs at a time.
- **Decision (passing through an external command)**: the selection (or the whole document if there is none) is passed to standard input as UTF-8 and replaced with standard output. If the exit code is not 0, nothing is changed and the reason is reported.
- **Decision (standard input)**: opened with the argument `-`. It becomes an unsaved document without a name. Because the contents cannot be read again, closing it asks, and it is written to swap as well.
- **Decision (following the end)**: switched per document. While following, the document is read-only and only what was added is read. It does not rely on watch notifications alone but also checks at a short interval (no notification may come for a file that is kept open while written). The text held is limited to 10 MB, and the oldest lines are dropped beyond that.
- **Decision (shell)**: a command is taken as one line of text and run with `cmd.exe` on Windows and `/bin/sh` on Linux. Other shells can be called inside the command (`powershell -c "…"`).
- **Decision (trust)**: both tasks and external commands run only in trusted folders (NFR-302). The same goes for commands the user typed, because many tools read settings and scripts in the folder. Even if "Do not trust" was chosen for a folder before, using these asks again.
- **Decision (keys)**: Shift and a letter after Ctrl+K (ADR-0080). Shift+R runs a task, Shift+A runs it again, Shift+O shows the output, Shift+Q stops, Shift+P passes through an external command, and Shift+L follows the end. The next and previous results are F4 and Shift+F4. A heading "Run (R)" is added to the menu.
- **Decision (short Shift_JIS)**: Shift_JIS with only a few Japanese characters is no longer mistaken for a European encoding (04 §4.2). Files passed through external commands and command output are often short, which led to the confirmation screen and garbled text. Always giving the detector the hint "a Japanese document" is not taken, because it would treat European text such as `élève` and short Chinese as Japanese.
- **Boundary**: the boundary types do not change (contract 0.9 as before). The output is an ordinary display model, and progress uses the generic status items.
- **Not included**: an integrated terminal (running programs that take keys inside the screen), a debugger, a screen listing tests, ordering between tasks, running several tasks at once, and colors in the output. They are considered for later versions. Distribution with winget is not in this version either (still on hold).
- Alternatives not taken: coloring the output (it needs a part that reads color sequences, and they do not match the theme colors; the color sequences are dropped). Replacing even when the exit code is not 0 (a mistyped command would erase the text). Treating the standard input document as saved (once closed, it can never be read again). Allowing edits while following (the order of additions and edits cannot be decided). Writing tasks in `config.toml` (workspace settings are read at startup, so a new task could not be run right after writing it).

## ADR-0097 Local completion, snippets, the error list, and highlighted languages (v0.6.17)

**Confirmed** (the scope and the version number. On 2026-12-25 the user decided to put the five items below into v0.6.17). The details under "Decision" below are also **confirmed** (the user approved them on 2026-12-25). For details see 01 FR-123, FR-124 and FR-411, 04 §2.7, §9.1, §9.6, §11.3.2 and §11.3.3, 05 §2.17 and §3.2.3, and 06 §6.4 and §6.5.

- **Reason**: to make writing easier on PCs without language servers, and in languages such as SQL and batch files that are often written without one. In languages that have a language server, to use what is thrown away today (the positions of arguments, and the diagnostics of files that are not open).
- **Decision (word completion)**: in documents not connected to a language server, words from the same document and from open documents in the same language are offered. They appear automatically only in documents whose language is known (except Markdown), after two characters are typed. They do not appear inside Japanese text. In a list that appeared automatically, Enter stays a line break until ↑ or ↓ is used to choose, so that Enter at the end of a line does not insert an unexpected word.
- **Decision (snippets)**: the language server is told that snippets can be used. After one is inserted, Tab moves through the places to fill in. Your own snippets are written in `snippets.toml` at the settings location and in `.evoeditor\snippets.toml` of the folder. They only insert text and run nothing, so they are read in untrusted folders too.
- **Decision (error list)**: the list of `lsp.diagnostics` also shows diagnostics that language servers report for files that are not open. The manager holds them and passes them to the core only when the list is shown. How much is reported depends on the language server.
- **Decision (highlighted languages)**: SQL, INI, Properties (including `.conf` and `.env`), Batch, Dockerfile, Makefile and Visual Basic are added. None of them uses a syntax tree; they are colored only with simple highlighting (ADR-0058). The colors do not change with the size of the file, so "(simple)" is not shown in the status display.
- **Decision (order in Ctrl+P)**: files opened in earlier runs also come first, newest first. What is remembered is the same as the list of recent files (ADR-0088). Nothing new is written to disk.
- **Decision (keys)**: after Ctrl+K, Shift+S opens the frame for choosing a snippet and Shift+M opens the list of diagnostics. Inside a snippet, Tab, Shift+Tab and Esc are used (context `snippet`).
- **Boundary**: the boundary types do not change (contract 0.9 as before). The places to fill in are shown with a generic named decoration.
- **Not included**: choosing from the choices of a place in a list (the first one is inserted), replacement rules inside snippets (`${1/…/…/}`), completion of Japanese words, and automatic updates of the list of diagnostics. They are considered for later versions.
- Alternatives not taken: adding tree-sitter grammars for the seven languages (the executable grows, and SQL and batch files break easily because of their dialects). Mixing in words in documents that have a language server (more candidates that do not fit the type). Passing the diagnostics of files that are not open to the core each time they arrive (in large projects, more copies that are never used). Writing snippets in `config.toml` (long text would be mixed into the settings).

## ADR-0098 Memory, size, speed, and safety fixes (v0.6.18)

**Confirmed** (the scope and the version number. On 2026-12-25 the user decided to release, as v0.6.18, fixes that put weight on efficient memory use, a lighter program, speed and safety). The details below are also **confirmed** (the user approved them on 2026-12-25). For details see 04 §1.3, §2.2, §2.4, §2.7, §3, §5.5, §7, §7.1 and §10.7.1, 06 §9.2, and 09 §2 and §5.

- **Reason**: all targets (09 §5) are met in the scenes measured so far. Scenes that had not been measured were therefore measured, and memory or time grew a lot in these: the diff of large documents, reloading, rewriting a whole document, Markdown with many headings, and searching for a word that is not there. In addition, long random sequences of operations and of input were run to find places that crash and places that use memory without limit.
- **Decision (diff)**: before comparing, the equal parts at the start and the end of the two texts are taken off. When the differing parts are over 20,000 lines on both sides, a method that does not slow down on texts with many equal lines (Myers) is used. The parts of the left text that equal the right text share its tree. The kind and the number of each line are held in one small value per line.
- **Decision (how equal lines are recognized)**: the value used to check whether lines are equal (a hash) changed with the chunk boundaries of the tree of the text, for lines that cross a chunk. Because of this, equal lines could appear as "changed" in the diff view, in the Git marks for changed lines, and in reloading (a bug in earlier versions too). The value no longer depends on the boundaries. This was also a large part of why diffs were slow and used much memory.
- **Decision (change sets)**: the history and the "recent changes" share the same change set instead of holding two copies. When many small changes are scattered, the tree of the text is not fixed one by one but built again from the start.
- **Decision (how the size of undo is counted)**: the size compared with the limit (64 MB by default) also counts the space allocated for strings, the list of operations, and the lists of selections. Until now only the length of the strings was counted, and in edits with many cursors the memory really used could be several times the limit. The value of the limit does not change.
- **Decision (saving)**: the save request kept for sending again does not hold the text, so that the old text does not stay in memory after later edits.
- **Decision (search while typing)**: only 4 MB from the starting point is searched on the spot. If nothing is there, the result of the counting job is waited for and then selected. Typing does not stop while waiting. Once counting is finished, moving to the next and previous match also picks from the counted matches.
- **Decision (folding and headings)**: the headings and the hidden lines that were found are remembered and used again until the text or the ranges change. "Fold all" finds the ranges by going through the text once.
- **Decision (width of characters)**: ordinary characters that are known not to join with the next one, such as ASCII letters and digits, kana and kanji, are split without looking at the grapheme tables. The result is the same as with the tables (checked by a test).
- **Decision (asking the terminal)**: on Linux, asking whether the extension that tells keys apart can be used is done in the background and does not hold up the first screen.
- **Decision (the executable)**: the whole program is optimized together (`lto = "fat"`). Dependencies that run only now and then, such as networking, archives and key storage, are built for size rather than speed. Those used for startup, the screen, editing, search and completion are built as before. The Linux executable becomes about 6% smaller (35.8 MB → 33.7 MB).
- **Decision (refusing too much input)**: when the text to put in at several cursors at once is over 256 MB in total, it is not put in, and this is reported. Expanding a snippet stops at about 1 MB.
- **Decision (saving and names)**: files with long names could not be saved, because the name of the temporary file went over the limit of the OS. Only the start of the name is kept, and a hash of the whole name is added. On Linux, a rename that must not replace anything is left to the OS, so that a file made by another program just after the check is not lost.
- **Decision (names given to git)**: names of branches, tags and remotes that start with `-` are passed so that they are not read as options.
- **Decision (crashes)**: two were fixed. The editor crashed when the text became shorter while the mouse button was held down. In a Windows terminal, it crashed when Japanese text followed a key sequence that was cut off. To keep finding mistakes of the same kind, tests with random operations and random terminal input are added.
- **Boundary**: the boundary types do not change. The contract version stays 0.9. No dependencies are added.
- **Not decided here (considered for later versions)**: moving up and down with 10,000 cursors (about 30 ms), line operations with several MB all selected, the wait when moving to the end of a very long line, and how the end of a git process is waited for. All of them stay within the targets in ordinary use.
- Alternatives not taken: changing the memory allocator (operations in the distributed Linux build become 2 to 3 times faster, but memory use grows by 10 to 20 MB, and searching the whole project went from 13 MB to 90 MB. ADR-0039, which keeps the standard allocator, stands). Reducing the grammars for highlighting (they are about half of the executable, but fewer languages could be used). Building every part for size (the screen and editing become slower).

## ADR-0099 Preventing garbled text in Japanese files (v0.6.19)

**Confirmed** (the scope and the version number. On 2026-12-26 the user decided to release, as v0.6.19, fixes that remove as far as possible the garbled text in files that contain Japanese in Shift_JIS, EUC-JP, UTF-8 and so on). The details below are also **confirmed** (the user approved them on 2026-12-26). For details see 04 §2.6, §4.1–§4.3, §4.5, §5.6, §5.7, §8.7, §8.9, §10.4 and §10.7.1, and 09 §2.4.

- **Reason**: this was examined from nine viewpoints: reading, detection, reloading, restoring, comparing, Git, configuration files, the output of external commands, and saving. Long Shift_JIS and UTF-8 files were read correctly, but text was garbled or read-only in these scenes.
  - Japanese appears only after the first 64 KB of the file.
  - The Japanese is short (a few characters of EUC-JP, a single kanji, only half-width katakana). The question offered only an encoding for a European language or Chinese.
  - UTF-16 without BOM, with text that is almost all Japanese.
  - Some bytes of a UTF-8 file are broken, or it is cut off. The whole file was read in another encoding.
  - The encoding changed after the file was opened (another tool changed it to UTF-8, or the user saved it in another encoding). Reloading, session restore, the history and the comparison with the saved version read it in the old encoding.
  - In Git, comparing a Shift_JIS file that is not open. Unstaging from the diff of staged changes could write garbled text to the index.
  - Settings, tasks, snippets and `.editorconfig` written in Shift_JIS. Commit messages in Shift_JIS.
  - Shift_JIS with user-defined characters, and EUC-JP with JIS X 0212 characters. They were shown correctly but could not be edited.
- **Decision (read Japanese wherever it starts)**: if the first 64 KB does not decide, lines with non-ASCII characters are gathered from the rest of the chunk that was read. If the whole chunk is ASCII, reading goes on without an encoding, and it is decided where the first non-ASCII character appears.
- **Decision (how Japanese it looks)**: when chardetng returns a non-Japanese encoding, and when the bytes can be read as both Shift_JIS and EUC-JP, the text is read in each and compared by the share of common kanji, kana and symbols. If it is clearly Japanese, it opens without asking. The table of common kanji (about 1,300) is our own.
- **Decision (declarations in the file)**: `charset` in HTML, `encoding` in XML, `@charset` in CSS, `coding:` and `fileencoding=` are used as clues. They are followed only when the whole text can be read in the declared encoding.
- **Decision (how to ask)**: when it is not clear, the encodings that can be read as Japanese come first, each with one line read in it, and the user picks one. Until now there was only one choice, and the result could not be seen.
- **Decision (places that cannot ask)**: search, replace, batch conversion, comparison, Git and command output do not ask, and choose the encoding that can be read as Japanese.
- **Decision (the earlier encoding is a clue)**: reloading, restoring, the history, comparison and Git use the encoding of the document as a clue, not as a fixed choice. If the file can no longer be read in it, detection runs again, and the change is reported. The encoding chosen with "Reopen with encoding" and `--encoding` is always followed, as before.
- **Decision (broken UTF-8)**: a file that is mostly valid UTF-8 is UTF-8. Only the unreadable bytes become `�`, and it opens read-only as before.
- **Decision (Git)**: the contents on the two sides are detected separately. Writing back to the index uses the encoding and BOM of the index. Git output is received in UTF-8, and lines that are not UTF-8 are detected and read. The text is not garbled even if the user's Git settings (`i18n.*`) differ.
- **Decision (user-defined and JIS X 0212 characters)**: user-defined characters in Shift_JIS (F040–F9FC) and JIS X 0212 characters in EUC-JP can be written back to the original bytes. Files with them can be edited.
- **Decision (names)**: `cp932`, `sjis-win`, `eucjp-win`, `cp51932`, `jis` and others are accepted as names of encodings.
- **Boundary**: the boundary types do not change. The contract version stays 0.9. No dependencies, keys or settings are added.
- **Remaining limits**: these may still be garbled or not editable.
  - A file of only a few characters sometimes cannot be decided. Opening asks. Search and similar places may read short Korean or Chinese as Japanese.
  - If one file mixes encodings, one of them is garbled (it opens read-only if some bytes cannot be read, and otherwise saves the original bytes, so saving does not break it).
  - UTF-32, and JIS X 0212 characters in ISO-2022-JP, cannot be read. Half-width katakana in ISO-2022-JP, and Shift_JIS characters that have two codes (such as the NEC selection of IBM extensions), are shown correctly but the file is read-only. From v0.6.21, files with characters that have two codes can be edited (ADR-0103).
  - On Linux, names of files that are not UTF-8.
- Not adopted: replacing the detection library (for Japanese, adding the check above to the current one is more certain and adds no dependency). Always taking an unclear file as Shift_JIS (files in other languages would be garbled without asking). Always examining the whole file (opening large files becomes slow).

## ADR-0100 The line break kind applies to the whole file (v0.6.19)

**Confirmed** (on 2026-12-26 the user decided that changing the line break kind applies to the whole file by default). This replaces "ask whether to unify existing line breaks" of ADR-0048. The place of "New lines only" and how undo restores the kind are also **confirmed** (the user approved them on the same day). For details see 04 §8.5 and 05 §3.3.

- **Reason**: when changing the line break kind, one almost always wants the whole file unified. Being asked again after choosing a kind is extra work, and choosing "New lines only" makes a file with mixed line breaks.
- **Decision**: choosing a kind with `file.set_eol` unifies all line breaks of the file without asking. As before, it is one edit and can be undone with one undo.
- **Decision (new lines only)**: this is kept, but as "New Lines Only..." near the end of the box that asks for the kind. Choosing it asks for the kind once more. The command argument is `align = false`.
- **Decision (undo)**: when undo or redo restores the line breaks of the text, the line break kind of the document and the "mixed" mark are restored too. Otherwise, LF would be typed into a file that went back to CRLF.
- Not adopted: removing "New lines only" (there would be no way to avoid adding to the diff of existing lines). Asking as before with "unify" as the first choice (that would not make it the default).

## ADR-0101 Trial version for Macs with Apple silicon (v0.6.20)

**Confirmed** (the target, making it a trial version, no Apple signing or notarization, the version number, the location of the settings, the supported versions, how names are compared, and saving. Decided by the user on 2026-12-26). Closes OQ-07 and the rest of OQ-20. Details in 06 §9.3.

- **Reason**: since v0.6 the keys also arrive on a Mac (ADR-0078), but the editor had never been built and run on a Mac.
- **Decision**: from v0.6.20, an executable for Macs with Apple silicon (arm64) is distributed as tar.gz. Intel Macs are not targeted.
- **Decision (trial version)**: it is released with automated tests only and is labeled a trial version. The README and the release notes say what was checked and what was not. The Windows and Linux versions are handled as before.
- **Decision (signing)**: no Apple signing or notarization. When it is downloaded with a browser, macOS stops it from starting, so the README explains how to allow it. Downloads are verified in the same way as on other operating systems (`SHA256SUMS` and the minisign signature).
- **Decision (locations)**: the settings and the per-PC location are the same as on Linux (`~/.config/evoeditor/` and `~/.local/state/evoeditor/`; portable if `evoeditor-config/` is next to the executable). Paths under `~/Library` are hard to type in a terminal and are hidden in Finder. Settings can be shared with Linux as they are.
- **Decision (supported versions)**: macOS 14 or later. The automated tests run on macOS 15 and 26.
- **Decision (comparing names)**: following the default of the Mac file system, upper and lower case are not distinguished. Names given by Finder and others write "が" as "か" plus a voiced mark, so they are treated as the same as the name written with one character. In search and in filtering by file name, a separated voiced or semi-voiced mark is treated as the same as the single character on every OS.
- **Decision (saving)**: replacing a file on save keeps its extended attributes (such as Finder tags), ACL and creation time.
- **Boundary**: the boundary types do not change, and the contract version stays 0.9. The added dependencies are security-framework for the keychain and unicode-normalization for unifying how names are written. Both are used only on a Mac (07 §3.4).
- **Remaining limits**: the screen of a real Mac, Japanese input, and working together with Finder have not been checked by hand. After a GitHub token is stored in the keychain and evoeditor is updated, macOS may ask for permission when the token is read (because there is no Apple signature).
- Not adopted: distributing for Intel Macs too (all new Macs have Apple silicon, and there would be more environments to check). Homebrew (one way of updating is enough during the trial). An application bundle (`.app`) (not needed, because it runs in a terminal).

## ADR-0102 AI integration is paid only, and the basics of folder comparison are free

**Confirmed** (the split and the location of the crates. Decided by the user on 2026-12-26). Closes OQ-21.

- **Decision (AI)**: All AI integration goes only into the paid edition. The free edition gets neither the screens nor the entry points for connecting. This covers all of FR-701–706 in 01: completion, generating and changing code, operation from external agents (MCP), running agents (ACP), starting without a screen (`--headless`), and choosing the connection target.
- **Decision (folder comparison)**: The basics are free and advanced diff is paid (FR-505).
  - Free: the list comparing two folders, and viewing the diff of each file. What was released in v0.6.5 (ADR-0084) stays as it is.
  - Paid: detection of moved lines, and the overview map of differences.
- **Reason**: FR-505 still said that folder comparison was paid, which did not match what the free edition already has (ADR-0084).
- **Unchanged**: The generic types already on the public side (origin of edits, the `Suggestion` decoration, semantic queries, argument schemas of commands. ADR-0043) stay. The paid edition uses them through the extension points. The current features of the free edition and the boundary types do not change.
- **Decision (location)**: evo-ai and evo-automation are placed only in the evoeditor-pro repository. On the public side they would be distributed under MIT OR Apache-2.0 and would not be paid-only features.
- **Not decided yet**: "Sync", which makes folders match, and exporting comparison results remain candidates for the paid edition (ADR-0084).

## ADR-0103 Editing Shift_JIS with vendor-specific characters, CSV columns, macros, marking the same name, and going to implementations and type definitions (v0.6.21)

**Confirmed** (the scope, that it is free, and the version number. On 2026-12-27 the user decided to put the five features below into the free edition as v0.6.21). The details under "Decision" are also **confirmed**. For details see 01 FR-125–127 and FR-412, 04 §2.5, §2.8, §2.9, §4.1 and §11.3, 05 §2.18 and §3.3, and 06 §6.4.

- **Reason**: in data with names and addresses, Shift_JIS files with characters such as "髙" were sometimes read-only (a remaining limit of ADR-0099). The other four are basic operations for one person editing one file, and were missing.
- **Decision (characters that have two codes)**: in Shift_JIS and EUC-JP, some characters have two or more codes ("髙" is FBFC and EEE0). The code used in the file is remembered for each character, and saving writes the same code. Saving without a change gives back the original bytes. Newly typed characters are also written with the code used in that file. Characters that are not in the file are written with the same code as Windows, as before.
- **Decision (files that mix the codes)**: when one file uses two codes for the same character, it opens read-only as before. The place of each character is not remembered, so the original bytes could not be given back. Choosing "Enable Editing" makes it editable, and saving makes the codes the same.
- **Decision (CSV columns)**: in the table view, add an empty column to the right or left of the column at the cursor, and delete the column at the cursor (the columns the selection covers). One undo takes back either. Rows with too few columns are not changed, and their number is reported.
- **Decision (macros)**: record cursor movement and editing, and play them in the same order. They can be repeated a chosen number of times. There is only one recording, and it is gone when evoeditor closes. One undo takes back one playback, including its repeats. When it cannot go on, such as when there is no next line or no next match (the search passed the edge of the document), it stops there.
- **Decision (undo in macros)**: undo while recording also removes the steps it took back, so a slip can be fixed on the spot. It cannot go back past the start of the recording.
- **Decision (what macros leave out)**: operations that wait for an answer (language servers, external commands, replace all) and redo cannot be used while recording. Operations on files, tabs and the screen, and the mouse, work but are not recorded. The completion list is not shown automatically while recording and playing, so that the result does not depend on how fast answers arrive.
- **Decision (marking the same name)**: mark with its own background color, in the visible part, the same name as the one at the cursor (a run of letters, digits and `_`). No language server is used. Nothing is marked in Japanese text, keywords, strings and comments. The setting `display.highlight_word` (on by default) turns it off.
- **Decision (implementations and type definitions)**: ask the language server and go there. With one answer it goes at once, and with several they are listed in a results tab. This is the same as "Go to Definition".
- **Decision (keys)**: after Ctrl+K, Shift+K starts and stops recording (also Shift+F9), Shift+G plays (also F9), and Shift+H plays a chosen number of times. Ctrl+K Shift+J (also Ctrl+F12) goes to the implementation, and Ctrl+K Shift+Y to the type definition. In a table, Ctrl+K + adds a column to the right and Ctrl+K - deletes the column.
- **Boundary**: the boundary types do not change (the contract stays 0.9). No dependencies are added.
- **Not included**: filtering, sorting and totals of columns. Saving macros, managing them by name, and running them over many files. Both are candidates for the paid edition.
- **Remaining limits**: half-width katakana in ISO-2022-JP is still read-only, as before.
- Not adopted: remembering the different code at each place in the text (positions must be mapped through every edit and undo, and the code of a character that was deleted and restored is easily wrong). Holding characters with a different code as other characters (in the user-defined area; search, display and copy would see another character). Recording the pressed keys as they are (their meaning changes with the key assignments and with the frame that is shown). Asking the language server for the same name (every cursor movement would cause communication, and it would not work in documents without a server).

## ADR-0104 The cursor after formatting, faster project search, in-line diff, going by name, indent of wrapped lines, and \uXXXX (v0.6.22)

**Confirmed** (the scope, that it is free, and the version number. On 2026-12-27 the user decided to put the seven items below into v0.6.22). The details of the "Decision" items below are also **confirmed**. Details: 01 FR-128, FR-413 and FR-503, 04 §2.10, §4.2, §7.2, §11.3.1 and §11.3.4, 05 §2.6 and §4.5, 06 §6.4.

- **Reason**: running and measuring the editor showed these problems. Formatting moves the cursor to a different word. Almost all the time of a project search goes into decoding files that do not have the word. When an English name changes, the in-line diff breaks into small pieces. The other items were missing on PCs without a language server, and for files that write Japanese as `\uXXXX`.
- **Decision (the cursor after formatting)**: after formatting, a code action, replacing the whole document with an external command, or reloading a file, a cursor or selection that was inside a changed range goes to the same character, found by comparing the characters before and after without spaces and line breaks. If more than half of the content changed, no match is made and the placement is as before.
- **Decision (project search)**: before decoding, look for the word in the raw bytes, and leave out files that certainly do not have it. Files where this is not certain (they have NUL or ESC, and so on), and regular expressions, matching full-width with half-width, and words with line breaks, are decoded and searched in full as before. What is found, the counts and the number of skipped files do not change.
- **Decision (encoding detection)**: if the part being looked at has no NUL and is only ASCII, skip the step that tries to read it as UTF-16. In that case this step never decides on UTF-16.
- **Decision (in-line diff)**: a run of half-width letters, digits and `_` is compared as one word. Other characters are compared one at a time as before.
- **Decision (going by name)**: in documents not connected to a language server, `lsp.goto_definition` (F12) and `lsp.references` (Shift+F12) search by name in the files of the same language under the open folder. Definitions are found with the rules that make symbols from the syntax tree (the 13 languages of §11.3.1). If there is one, go there at once; if there are several, list them from the nearest file. It is always reported that the result was found only by name.
- **Decision (indent of wrapped lines)**: the continued display lines of a wrapped line are drawn indented by the width of the spaces at the start of the line. If the indent is more than half the text width, there is no indent. The setting `display.wrap_indent` (on by default) turns it off. The text does not change.
- **Decision (\uXXXX)**: add a command that turns the non-ASCII characters in the selection into `\uXXXX`, and one that turns them back: `edit.to_unicode_escape` and `edit.from_unicode_escape`. They have no default keys and are used from the menu and the palette.
- **Boundary**: the boundary types do not change (still contract 0.9). No dependencies are added.
- **Not included**: showing `.properties` files as characters automatically when they are opened. This needs a way to remember the original form of each line for saving, so it is decided after seeing how the commands are used.
- **Remaining limits**: going by name does not tell apart different things with the same name. Definitions of variables inside functions and of parameters are not found (they do appear in the list of uses).
- Not adopted: splitting the line edits of formatting into edits of characters (the undo record becomes fine-grained, and the cursor problem can be fixed by the placement, not by how the change is made). Building an index for project search (it uses memory and disk and becomes stale). Comparing all characters by word in the in-line diff (Japanese has no word breaks, so unchanged parts would be painted too). Searching for the form of definitions with regular expressions (hard to tell from strings and comments, and rules for the syntax tree already exist).

## ADR-0105 Fixes for the problems found in the full review (v0.6.23)

**Confirmed** (the scope and the version number. On 2026-12-28 the user decided to fix everything found, including the minor ones, in v0.6.23). The details of the "Decision" items below are also **confirmed**.

- **Reason**: all of v0.6.22 was reviewed for missing implementation, problems caused by added features, algorithms and safety. No features are added. Only places that did not work as specified are fixed.
- **Decision (recovery)**: when recovering several documents in a row, do not replace one recovered earlier. If there is no untouched tab, recover into a new tab (04 §8.2). If the path in the header of a swap file has a line break, it is written escaped. Swap files in the earlier form are still read.
- **Decision (project-wide replace)**: even if the search conditions change while the list is being checked, replace with the conditions the list was made with (04 §7.2).
- **Decision (search)**: when replacing with a regular expression inside a range, the contents of `$1` and so on also stay inside the range. Matching full-width with half-width works together with case-sensitive search. "カ" does not match the first half of the half-width form of "ガ" (two characters) (04 §7).
- **Decision (when the path or language changes)**: when a file is renamed or moved in the tree, the swap file, the "open" mark, the Git marks and the language server follow the new path. When a language is chosen again, the document is handed to the server of that language (04 §11.1).
- **Decision (language servers)**: when the connection is lost, waiting queries are ended. Diagnostics for an earlier version of the text are not applied to the current text. Line breaks inserted by a rename follow the line breaks of each file (04 §11.2, §11.3).
- **Decision (read-only)**: a document that is read-only because another process has it open stays read-only after reloading, until the other process closes it.
- **Decision (Git)**: symbols in names added to `.gitignore` are escaped so that only that file matches. The root is found correctly when opening through a link that points inside a repository. Switching works for branches of remotes with `/` in their names. Environment variables that change which repository is used are not passed to git. Messages from git are received in English to tell the reasons for failure (04 §10.6, §10.7).
- **Decision (diff)**: add the setting `diff.ignore_whitespace`, which was in the specification but missing (04 §10.7.8). While ignoring whitespace, leading indentation is ignored entirely: not only its width but also whether there is any. This replaces, on this point only, the rule in ADR-0079 that leading indentation counts as one space, because adding indentation to a line that had none is also a whitespace-only difference. When a line is moved in a diff view, the neighbouring line it swapped with is updated at once.
- **Decision (terminal input)**: Linux also waits for terminal input in the same way as macOS (`use-dev-tty` of crossterm). With the earlier way, a key typed at the moment the window was resized was not read until the next key was typed (06 §9.2).
- **Decision (saving)**: when the owner cannot be copied, the group still is (06 §9.2).
- **Decision (updates)**: check that the name of the distribution matches the version. Downloads have a size limit (256MB), and only https is used (06 §6.9).
- **Decision (dependency checks)**: RUSTSEC-2026-0724 is added to the exceptions in `deny.toml`, because the dependencies in use cannot yet use the fixed zbus 6. The exception is removed once they can (07 §3.2).
- **Addendum** (2026-12-30): a fixed version is now available in the zbus 5 series (5.19.2), so `Cargo.lock` was updated to it and the exception for RUSTSEC-2026-0724 was removed. The same update also fixes RUSTSEC-2026-0740 and RUSTSEC-2026-0741. This fix is released on its own as v0.6.26 (decided by the user on 2026-12-30).
- **Decision (others)**: on Windows, `:` cannot be used in names given in the tree. When "Compare with Clipboard" cannot read the clipboard, the next paste is not affected. The new scan after converting a folder waits until open documents are saved.
- **Boundary**: the boundary types do not change (still contract 0.9). No new dependencies are added. filedescriptor, already used on macOS, is now also used on Linux (07 §3).
- **Remaining limits**: because environment variables are removed for git, starting the editor with your own `GIT_DIR` and `GIT_WORK_TREE` is not supported.
- Not adopted: releasing only the serious fixes first (checking once covers the minor ones too).

## ADR-0106 Fixes for crashes from cutting the text in the middle of a character (v0.6.24)

**Confirmed** (fixing the problem with conflicted files in v0.6.24. Decided by the user on 2026-12-28). Including the fix for "go to the next character that cannot be saved" in the same version, and the details under "Decision" below, are also **Confirmed**.

- **Reason**: from v0.6.0 to v0.6.23, opening a file in a Git conflict that has lines in Japanese or similar text crashed the editor. When looking for conflict markers, the start of each line was cut at 8 bytes, which could be in the middle of a character. Checking for the same mistake elsewhere found one more, in going to the next character that cannot be saved (`search.next_unencodable`). It cut 64 bytes from the character found, and could crash when Japanese text followed.
- **Decision (conflict markers)**: whether a line is a marker is decided by looking at the bytes at the start of the line one by one, without cutting out a string (04 §10.7.3). The conditions for a marker do not change. All marker characters are ASCII, so looking at bytes does not confuse them with part of another character.
- **Decision (going to a character that cannot be saved)**: the end of the selection is decided by finding the grapheme boundary, not by a number of bytes.
- **Boundary**: the boundary types do not change (still contract 0.9). Dependencies do not change either.
- Not adopted: making the function that cuts out text move a position in the middle of a character to a boundary by itself (it would no longer crash, but mistakes in positions would be hidden, and the wrong range could be edited).

## ADR-0107 An icon for the Windows executable (v0.6.25)

**Confirmed** (the design of the icon, and using it on the website and in the Windows executable. Decided by the user on 2026-12-29). Releasing it as v0.6.25, and the details under "Decision" below, are also **Confirmed**.

- **Reason**: `evoeditor.exe` has no icon, so it is hard to tell from other commands in Explorer and on the taskbar.
- **Decision (design)**: two overlapping character tiles, with an "e" built up from small squares on the front one. It shows garbled text becoming readable. The color is the same violet as the website.
- **Decision (sizes)**: one ICO (`bins/evoeditor/evoeditor.ico`) holds nine sizes: 16, 20, 24, 32, 40, 48, 64, 128 and 256. Sizes of 24 and below use a drawing for small display, with untilted tiles and larger squares.
- **Decision (embedding)**: the build script turns the ICO into a resource file (`.res`) and passes it to the linker. This applies only to Windows with MSVC. No dependency is added, and `rc.exe` is not used.
- **Decision (rights)**: the icon counts as the logo. Its use is not licensed by the code licenses, and follows the rules in TRADEMARKS.md (07 §5).
- **Boundary**: the boundary types do not change (still contract 0.9). Dependencies do not change either.
- **Remaining limits**: the Linux deb and rpm packages and the macOS tar.gz get no icon. They are commands started from a terminal and are not registered in a menu.
- Not adopted: using a crate that embeds resources (it adds a dependency, along with code that looks for `rc.exe`. All that is needed is rearranging the ICO, which is short).

## ADR-0108 Keep the README a short entrance, with the details on the website

**Confirmed** (adding the icon, tidying the contents, and pointing to the website for details. Decided by the user on 2026-12-30). The user also **confirmed** the "Details" below on the same day.

- **Reason**: the README grew longer as features were added with each version, and it became hard for newcomers to find what they need. The full explanations of features, keys and installation are now on the website (https://evoeditor.evoref.com/en/).
- **Decision**: put the icon at the top of `README.md` and `README.ja.md`. The README does not list every feature, every key, or the installation steps for each OS. It points to the pages of the website instead.
- **Details (icon)**: the image is `.github/icon.svg`. It is the same design as ADR-0107 and counts as the logo (07 §5).
- **Details (what stays in the README)**: the main features, supported systems, the warnings that appear because there is no signature and how to get past them (ADR-0051, ADR-0101), first steps, where the settings are, what has not been checked in the Mac trial version (ADR-0101), contributing, and the license. The README is also included in the distributions and is read where there is no network.
- **Details (upkeep)**: new features are not added to the README. They go on the website and in the release notes. The README is changed only when something listed above changes.
- **Details (headings)**: the website links to the "License" heading of the README (「ライセンス」 in Japanese), so this heading is not changed.

## ADR-0109 Restructure the public side so that the paid version can use it (v0.6.27)

**Confirmed** (the four decisions below, and releasing them in v0.6.27. Decided by the user on 2026-12-30). The "Details" are **proposed**.

- **Reason**: the paid version is a separate executable that uses the public crates (ADR-0002). As things stand, where to check for updates and the names of credentials are fixed to evoeditor, strings and themes are inside the terminal screen's crate, and the startup procedure is inside the free executable. These are fixed as an update of the free version before the paid version is started.
- **Decision (product information)**: the name, the version, where to check for updates and the public key, and the names used for the GitHub sign-in are collected in `Product`, which the executable passes. The free version's values are in bins/evoeditor and are not written in the other public crates.
- **Decision (strings and themes)**: split evo-i18n (strings) and evo-theme (themes and the color type) out of evo-tui.
- **Decision (startup procedure)**: move reading the settings, recovery, restoring the previous tabs, and opening the files in the arguments to `startup` in evo-app. The order stays as in 04 §8.2.
- **Decision (`pro.*` settings)**: put the values in `Settings` without interpreting them, so that the caller can read them. The free version does not use them.
- **Details (two crates)**: evo-theme depends on no external crates, and evo-i18n depends on Fluent. They are separate so that each can be used alone. Both depend only on evo-ui, for boundary types such as `Message`. Writing out terminal color codes and laying a style over a cell stay in evo-tui.
- **Details (every item of `Product` is required)**: when an item is added, an executable that does not give a value fails to build. This prevents it from running with the free version's value by oversight.
- **Details (`pro.*` in a folder's settings)**: not passed, so that a folder received from someone does not change how the paid version works. If a key needs it, it is decided together with how trust is handled.
- **Details (names kept the same for both)**: the folder settings `.evoeditor`, the formats of the swap and the saving marker, the names of temporary files and log files, the description of a stash, and the user name of the credential do not change. They are kept in a separate place for each product, or are better readable by both.
- **Boundary**: the boundary types do not change (the contract stays at 0.9). External dependencies do not change either.
- **Remaining limits**: the name "evoeditor" in on-screen strings and in the explanations of the settings templates is changed after the paid version's name is decided. Only a response in the form of GitHub Releases is read for updates, so this is reviewed when the way of distributing the paid version is decided. Which colors a GUI uses for color names (such as `red`), and how character widths are measured, are decided after the GUI prototype.
- Not adopted: including evo-api and the compatibility check in the same version (the shape of the entry point may change with the result of the GUI prototype, so fixing it first could mean redoing it).

## ADR-0110 Release an installed version for Windows (v0.6.28)

**Confirmed** (the "Decisions" below. Decided by the user on 2026-12-30). The "Details" were also **confirmed** by the user on the same day after checking the trial build. This replaces the part of ADR-0041 that puts the installed version on hold. Details are in 06 §6.1, §6.9 and §9.5.

- **Why**: with the zip, users have to choose where to extract it and set PATH themselves. If the zip were registered with winget as it is, an upgrade could replace the whole folder of the previous version, and the settings next to the executable could be lost (not checked on a real PC). With an installer, the settings are in a different place, so this is avoided.
- **Decision (distribution)**: an installer for Windows is added to the releases from v0.6.28. The zip continues, and its behavior does not change.
- **Decision (installing)**: installed per user, without asking for administrator rights. It registers the Start menu entry and the `evoeditor` command (PATH), and can be removed from the Windows settings. "Open with evoeditor" in the right-click menu is added only for those who choose it.
- **Decision (settings)**: kept in `%APPDATA%\evoeditor\`. They stay after upgrades and after removal. The per-PC location for swap files and so on is the same as for the zip (ADR-0038).
- **Decision (signing)**: not code-signed for now. The README and the website explain how to get past the SmartScreen warning (OQ-15).
- **Decision (winget)**: after v0.6.28 is published, the installer, not the zip, is registered with winget.
- **Detail (tool. OQ-19)**: Inno Setup 7.1.1. It needs only one script, and has per-user installs, Japanese screens and an uninstaller. Its license is permissive and allows both free and commercial use (07 §3.3). A fixed version is downloaded with a fixed SHA256, and the publisher's signature is checked too.
- **Detail (telling them apart)**: it is the installed version if `package-type` next to the executable contains `setup`. The rule in ADR-0038, "installed if there is no `evoeditor-config\`", is not used, because it would change the settings location for people who took only the executable out of the zip.
- **Detail (updates)**: `evoeditor --update` and "Check for updates" download the new installer, check its signature and hash, and run it without showing screens. Replacing only the executable would leave the version that Windows and winget remember out of step.
- **Detail (upgrading while running)**: evoeditor is not closed, because there may be unsaved documents. The running executable is renamed to `.old` and deleted at the next start (the same way as ADR-0070). The installer itself does this, so it works the same when run by hand and when upgraded by winget.
- **Detail (not asking for the location)**: there is no screen for choosing the location. The zip is there for those who want to put it anywhere they like.
- **Boundary**: the boundary types do not change (the contract stays at 0.9). The dependencies do not change either.
- **Remaining limits**: "Stop" on the update screen works only until the download ends. If it is chosen after the installer has started (a few seconds), the new version may be installed even though "Update stopped" is shown. If the installed folder is copied elsewhere and used from there, an update goes to the original place, so it is reported as a failure. The settings of the zip are not moved automatically (they can be used by copying the contents of the folder).
- Rejected: an MSI with WiX (more to write, and per-user installs take extra work). NSIS (the script for the same things gets longer). cargo-dist (it would replace the whole release procedure). MSIX (signing is mandatory). Only pointing to `winget upgrade` for updates (people who did not install with winget would be stuck). Letting the installer close evoeditor (unsaved documents could be lost).

## ADR-0111 Stop a language server that cannot start, and report why (v0.6.28)

**Confirmed** (the user asked for a remedy for the Rust language server crashing on 2026-12-30. The decisions below were confirmed on the same day together with the release of v0.6.28). Details are in 04 §11.1.

- **Why**: on a PC with rustup, a proxy executable for `rust-analyzer` is found on PATH even when the real program is missing. It ends right after starting, so until now this was counted as a crash, restarted 3 times, and reported only as "crashed too often and was stopped". The real program is installed per toolchain, so it works in some folders and not in others, and the reason is not visible.
- **Decision**: a language server that ends before initialization is done (before the answer to `initialize`) is not restarted. It is stopped, and one line chosen from its standard error, or the exit code, is reported. This is the same for every language. Restarting after a crash that follows initialization (up to 3 times within 3 minutes) does not change.
- **Decision (rustup)**: if the cause is found to be that `rust-analyzer` is not in the toolchain, the command that installs it is shown. evoeditor does not run this command itself.
- **Boundary**: `LspEvent::NotStarted` is added to the events that reach the Core.
- **Remaining limits**: a server that happens to crash during initialization is not restarted automatically either. Use `lsp.restart`.
- Alternatives not taken: asking rustup and using `rust-analyzer` from another toolchain that has it (it may not match the Rust version the folder chose). Installing the missing program automatically (this would change the user's Rust environment without asking).

## ADR-0112 Raise the Rust used for building to 1.101 (v0.6.29)

**Confirmed** (raising it to 1.101, and releasing this as v0.6.29. Decided by the user on 2026-12-31). Leaving the MSRV unchanged was **proposed**, and was revised by ADR-0113.

- **Why**: the candidate for the GUI of the paid version (OQ-05) could not be built with 1.97 and could be built with 1.101. The paid version uses the crates of the free version, so the free version moves to the same Rust first.
- **Decision**: the pinned version in `rust-toolchain.toml` goes from 1.97 to 1.101 (revises ADR-0046). Local builds, CI and the distributed files are all built with this version.
- **Proposal (MSRV)**: it stays at 1.95 (ADR-0056). So far the MSRV has been raised only when a dependency required it. None of the current dependencies requires anything newer than 1.95. `cargo check` of the whole workspace was confirmed to pass with 1.95 as well. It is raised when a feature added in 1.96 or later is used, or when a dependency requires it.
- **Fixed**: three places that split data into fixed lengths were rewritten to follow a new clippy lint (`chunks_exact_to_as_chunks`). The behavior does not change.
- **Boundary**: the boundary types do not change (the contract stays at 0.9). The dependency versions do not change either.
- Alternatives not taken: raising the MSRV to 1.101 as well (this would shut out people who build with an older Rust for no reason). Using the latest stable without pinning (CI could fail on the day a new version comes out, with no change on our side).

## ADR-0113 Update dependencies and use new features of Rust 1.101 (v0.6.30)

**Confirmed** (the scope, and raising the MSRV. Decided by the user as recommended on 2026-12-31). The details of how dependency versions are chosen are **proposed**.

- **Why**: the toolchain is pinned to 1.101 (ADR-0112), so features added in 1.96 and later can be used. The dependencies also have newer versions with bug fixes.
- **Decision (MSRV)**: raise it from 1.95 to 1.101 (revises ADR-0056 and the proposal in ADR-0112). Cargo 1.95 cannot read a `Cargo.toml` that has `trim-paths` (below). This affects only people who build from source, not people who use the distributed files.
- **Decision (dependencies)**: raise them to versions published at least 7 days ago (the procedure is in 07 §3.4). The PHP grammar for syntax highlighting goes to 0.26.
  - The YAML grammar 0.8 and zbus 6 (zbus-secret-service-keyring-store 2) have only just come out, so they are considered for a later version. signal-hook 0.4 is not used, because crossterm 0.29 uses 0.3.
- **Decision (leave no paths)**: release builds use `trim-paths = "object"`. The paths of the place where it was built (which can include a user name) no longer remain in the executable.
  - This setting does not reach the C compiler on Windows, so paths of the syntax highlighting parts (written in C) remain. When building the distributed files, `/d1trimfile` is passed to the compiler through an environment variable to remove them.
  - Both CI and the release build check that none remain (`build-paths` in xtask. 06 §7, 09 §4), and fail if any is found.
  - A Windows executable built locally still has the paths of the C parts. The flag cannot be passed automatically, because no Cargo configuration file is kept in the repository (ADR-0042).
- **Decision (child processes)**: on Windows, a child is started suspended and is resumed after it is in the job object (06 §6.3). Until now, a grandchild born before that could remain after the editor ended.
- **Decision (code style)**: use the shorter forms added to the standard library (`map_or_default`, `trim_prefix`, `strip_circumfix`, `bool::toggle`, `substr_range` and others). The behavior does not change. `assert!(matches!(…))` in tests becomes `assert_matches!`, which shows the actual value on failure.
- **Boundary**: the boundary types do not change (the contract stays at 0.9).
- Alternatives not taken: keeping the MSRV at 1.95 and raising only the dependencies (the two improvements above could not be used). Taking versions right after they are published (risk of picking up a hijacked release).

## ADR-0114 Improve speed and shared parts with the paid version in view (v0.6.31)

**Confirmed** (doing the refactoring, memory and speed, algorithms, reusability, and preparing what the GUI lacks in v0.6.31, before moving on to the paid version. Decided by the user on 2026-12-31). The "Decision" and "Detail" items below, which choose what to fix and how, are **proposed**.

- **Why**: building a trial GUI showed places that cannot be drawn with the boundary types (05) alone, and places that had to be rewritten because they existed only in the terminal screen crate. On a larger screen, looking up the text tree from the root for every grapheme also starts to matter.
- **How they were chosen**: looked at from five sides: speed, memory, reuse, ease of use from a GUI, and safety (not changing the current behavior). Only places that measurement showed to be slow, or that actually caused trouble in the trial, are fixed.
- **Decision (drawing and wrapping)**: the function that lists graphemes also passes the string of each grapheme. Drawing and wrapping do not look up the text tree again. The section between wrap markers is worked out once per section, not again for each display line.
- **Decision (key table)**: build and keep one table that looks up keys from commands. Menus, the palette and help no longer go through all key bindings once per command each time they are drawn.
- **Decision (terminal screen)**: short strings in a cell are kept inside the cell without allocating. The storage for the cells of the screen is made for each frame (reusing it increased the memory that is kept).
- **Decision (many lines and cursors)**: moving up and down and line operations go through the text only once, from front to back.
- **Decision (reading many lines in a row)**: evo-text has `Reader`, which reads from front to back. It reads the next line from the current chunk, not from the root of the tree.
- **Decision (large paste and copy)**: reduce the copies made on the way, and lower the peak memory.
- **Decision (memory of closed documents)**: after a document is closed, return free memory to the OS. This applies only when built with glibc. Measurement confirmed that in the distributed Linux version (musl) the allocator returns it by itself. Windows and macOS also leave it to their allocators.
- **Decision (shared crate)**: move the screen rules needed by both the terminal and the GUI out of evo-tui into a new crate, evo-front. Its content is in 02 §1.1.
- **Decision (boundary)**: add what the GUI lacks (05 §2.19). Change the names in decorations to a form that needs no allocation. The contract becomes 0.10 (while it is 0.x, changes that break compatibility also raise the minor number. ADR-0048).
- **Decision (character widths)**: how character widths are measured can be passed from the executable to evo-app. If it is not passed, terminal cell widths are used as before. It can be made again when the settings or the font size change (05 §2.4).
- **Decision (display language and theme)**: move the steps that decide the display language, the theme and the character widths from the settings out of bins into evo-app, so that they are the same for every frontend.
- **Detail (scrolling within a line)**: keep the rule that the frontend holds the fraction (ADR-0033). The calculation that turns fractions into a number of lines is in evo-front, and the display model tells whether it can scroll further.
- **Detail (names in decorations)**: names in `Decoration` are `Cow<'static, str>`. Fixed names are not allocated, and names of syntax colors, which are of limited kinds, are reused once made.
- **Postponed**: evo-api (the public entry point), extension points, the compatibility check, general-purpose panels and blocks between lines are made after the base of the GUI (OQ-05) is decided, because their shape depends on that base and on the first features. A cache of wrap results is not made, because the fixes above are enough to meet the targets.
- **Behavior**: the look and operation of the terminal screen do not change.
- Alternatives not taken: holding the fraction of the position in the core (the terminal does not use it, and it goes against ADR-0033). Putting the shared parts in evo-ui (processing would be mixed into a crate that holds only boundary types). Leaving the shared parts in evo-tui and using evo-tui from the GUI (terminal input and output would come with it).

## ADR-0115 Choose GPUI for the GUI of the paid version, and list the fixes left on the public side

**Confirmed** (building the GUI with GPUI. Decided by the user on 2027-01-01). Closes OQ-05. Making the first paid version "the GUI, with the same editing features as the free version", and releasing the fixes on the public side in v0.7.0 before it, are also **confirmed** (decided by the user on the same day). The content of the fixes is **proposed**.

- **Why**: in the throwaway prototype (ADR-0048), Japanese input, startup time and the speed of screen updates met the targets, and the dependencies for Windows could be used within the allow list (07 §3.1). Opening, editing, saving, searching, menus and the palette worked without changing the public side.
- **Decision (GUI)**: build it with GPUI (only the crates.io version. ADR-0007). The alternative in ADR-0010 (iced) is not tried. Only evo-gui touches GPUI, and no GPUI types are put in the public boundary (ADR-0006).
- **Remaining limits**: GPUI is before 1.0, and its API can change when its version is raised. It promises no minimum Rust version and follows the latest stable. When a newer Rust is needed, the public side is raised first (the same order as ADR-0112).

**Fixes left on the public side (v0.7.0. The content is proposed)**. The boundary of ADR-0114 has what is needed to draw the screen and for Japanese input. From reading the code again, these are still missing for assembling a GUI executable.

| # | What to fix | Code now | How to fix |
|---|---|---|---|
| 1 | The entry-point crate evo-api (ADR-0045) | Does not exist | Make a crate that only re-exports. Split it into a part for screens (`front`) and a part for assembly (`app`). The assembly part has the startup steps, the product information, how the look is decided, updates, and the implementation of `Host` |
| 2 | Notice of re-read settings | There is one hook, and re-reading the look (`App::follow_look`) uses it. The caller cannot also receive changes in `pro.*` | Pass the re-read settings together with the look |
| 3 | Right click on the text | Buttons other than the left are ignored (in the tree, a right click opens a menu) | Add a command for a context menu on the text. In the same form as the tree, it shows the items that fit the selection and the cursor. It can be used in the free version too, and opened with a key |
| 4 | Startup arguments and calls that show no screen | Reading the arguments, `--update`, the two calls from git, and the version information text are in bins/evoeditor | Move the shared parts to evo-app |
| 5 | The product name in messages (the "remaining limits" of ADR-0109) | "evoeditor" is written in them | Fill it in from the product information |
| 6 | Compatibility check | Does not exist | As in "what is checked" below |

- **Detail (what is checked)**: cargo-semver-checks does not check items re-exported from other crates (confirmed in the explanation by the tool's author, 2027-01-01). evo-api only re-exports, so targeting evo-api (ADR-0040, ADR-0045) would find nothing. Of the crates it re-exports, the ones used by frontends (evo-ui, evo-front, evo-theme, evo-i18n) are targeted. evo-app and evo-platform are watched by the nightly build that builds the paid version with the public main.
- **Detail (bins also use the entry point)**: 02 §4.1 had bins/evoeditor-pro use evo-app directly. This does not match "the paid version depends only on evo-api" in ADR-0045, so bins/evoeditor-pro also goes through evo-api.
- **Detail (when the contract becomes 1.0)**: ADR-0048 made it 1.0 after the GUI prototype. The prototype only ran on the boundary of v0.6.28, and the boundary of v0.6.31 and evo-front have not been used from a GUI yet. It becomes 1.0 after the first paid version can draw all screens. Until then it stays 0.x.
- **Left for later**: extension points, general-purpose panels and blocks between lines. They are made when the first paid-only feature is added.
- Options not chosen: also prototype iced and compare (GPUI met the targets, so it is not worth the work). Drop evo-api and use the original crates directly (the range the paid version may use would no longer be visible).
- **Addendum** (2027-01-01): How to make the six fixes is in ADR-0116. Number 3 in the table was changed to use the existing `view.actions` without adding a new command.

## ADR-0116 Make the six fixes left before the paid version (v0.7.0)

**Confirmed** (making the six fixes in the table of ADR-0115 as v0.7.0. The user decided to start on 2027-01-01). The "Decisions" and "Details" below, which choose how to fix them, are **proposed**.

- **Reason**: as in ADR-0115, some things are still missing for assembling an executable with another screen from the public crates.
- **Decision (entry-point crate)**: make evo-api (the tentative name in ADR-0045 is kept). It only re-exports and has no logic.
  - `front`: what the side that builds a screen uses. The boundary types (`ui`), the shared parts (`parts` = evo-front), themes, messages, the OS entry points (`platform`), and how character widths are measured (`layout`).
  - `app`: what assembling an executable uses. `App`, product information, settings, startup arguments, the startup procedure, how the appearance is decided, and version information.
  - The extension points, and re-exporting evo-text, evo-diff and evo-vcs for them, are added when the extension points are made ("Left for later" in ADR-0115).
- **Decision (reloading the settings)**: `App::follow_look` passes the reloaded settings together with the appearance. When only a theme was chosen (the settings are not reloaded), no settings are passed.
- **Decision (right click in the text)**: a right click shows the list of operations for that place (`view.actions`). No command is added. ADR-0115 planned a new command, but `view.actions`, which shows the same list with Shift+F10, already exists (ADR-0089). It is used so that there are not two ways in. Details are in 05 §2.21.
- **Decision (startup arguments)**: move reading the arguments, `--help`, `--version`, `--keys`, `--update` and the two calls from git into `cli` of evo-app. The executable calls `cli::launch`, and only when a screen is to be shown does it receive what to open and the locations. The text of the version information moves to `about` of evo-app. The executable passes the build information and the lines about the screen (such as the name of the terminal).
- **Decision (product name)**: fill in the name in messages, in texts such as `--help`, and in the explanations of the settings templates from the product information. The texts of the free version do not change, except that the two English texts about updating a version installed from a package no longer show the name, like the Japanese ones.
- **Decision (compatibility check)**: add a `semver` job to CI. It compares evo-ui, evo-front, evo-theme and evo-i18n with the newest release tag. Changes that break compatibility go only into a version that raises the minor number of the product (such as v0.8.0). Breaking it in a patch version makes CI fail.
- **Detail (items shown by a right click)**: editing panes do not show what cannot be used now. Before, unusable items were also shown, dimmed. Cut and copy are left out without a selection, go to definition without a name at the cursor, and formatting without a running language server. The same applies when shown with Shift+F10.
- **Detail (where the name is not filled in)**: names used as they are by both versions ("Details" of ADR-0109) do not change. The name is removed from the first lines of the files written automatically in the settings location (the trust list, recent files and so on), which now say "written by the editor". There is no point in changing them for each product.
- **Detail (character widths)**: the startup procedure (`Startup`) can also receive how character widths are measured. In v0.6.31 this was only in `AppOptions`, and could not be passed when using the startup procedure.
- **Detail (adding arguments)**: an executable removes its own arguments before passing the rest to `cli::launch`. No mechanism is provided.
- **Boundary**: the boundary types do not change (still contract 0.10). The kinds and versions of external dependencies do not change either (the use of lexopt moves from bins to evo-app).
- **Behavior**: on the terminal screen, the only changes are the right click in the text, and that unusable items disappear from the list of operations in editing panes.
- Options not chosen: add another command for the right click (there would be two ways into the same list, and two key bindings would be needed). Paste with a right click (it works differently in each terminal, and choosing an operation while seeing the selection would not be possible). Include evo-app and evo-platform in the compatibility check (the parts used for assembling an executable still change shape. They are watched by the nightly build of the other version).

## ADR-0117 Group the menus into submenus, and add what the boundary lacks for window frontends (v0.7.1)

**Confirmed** (how the menus are grouped, and that the terminal screen uses the same grouping. Decided by the user on 2027-01-02). The "details" below are **proposed**.

- **Reason**: as features were added, one heading of the menu came to have up to 59 items. It does not fit the height of a terminal, and the wanted item is hard to find in a window too. Since the core holds the contents of the headings, every screen has the same problem. At the same time, what was found missing in the boundary when making a screen that is not a terminal is added (the frontend's own commands cannot be added to the menu, the place pressed inside a field cannot be passed, and so on).
- **Decision (menus)**: group similar operations into submenus. There are still eight headings with the same initials. One list has at most 15 items, and a test checks this. No item that exists now is removed. The order is in 05 §7.1.1.
- **Decision (moved items)**: going to definitions and references, diagnostics, and back and forward move from "View" and "Edit" to "Search", whose heading becomes "Search and Go". Comparing moves from "View" to "File".
- **Decision (names)**: inside menus and the list of operations, words that the heading already says, such as "Git: " and "File Tree: ", are left out. The names in the command palette and the key list do not change.
- **Decision (list of operations)**: the list shown by a right click (Shift+F10) on a row of the tree or in the text also keeps the often used items at the top and groups the rest into submenus. When narrowing by typing, the items in submenus are listed too.
- **Decision (keys)**: → or Enter opens a submenu, and ← or Esc goes back to the parent. ←→ on an item without a submenu moves to the next heading, as before. F10, Alt, pressing outside, and Esc in the parent close the whole menu.

| Heading | Items before | Items after | Submenus |
|---|---|---|---|
| File | 27 | 15 | Compare, encoding and line endings, reload and editing, settings, trust and sign-in |
| Edit | 44 | 14 | Selection and cursors, lines, convert characters, code, macro |
| Search and Go | 13 | 14 | Project search results, definitions and references, diagnostics |
| View | 59 | 12 | Folding, table, diff, characters, tabs, splits and panes |
| Tree | 36 | 13 | Move and copy, marks, inspect and open outside, root folder, view options |
| Run | 8 | 8 | None |
| Git | 16 | 12 | Branches, stash |
| Help | 4 | 4 | None |

- **Details (boundary)**: the boundary contract becomes 0.11. What is added is in 05 §2.22. Adding fields to types breaks compatibility.
- **The version number is v0.7.1** (**confirmed**; the user decided on 2027-01-02). By the rule of ADR-0116 this change raises the minor number, but this version alone is an exception. Only the paid edition uses the boundary, and it pins the public version by tag, so nothing breaks. The `semver` job of CI fails until this version is tagged. The rule and the check do not change.
- **Details (commands of the frontend)**: whoever makes the screen can register operations that it runs itself (such as the character size). Given a name, default keys and a place in the menu, they are listed in the menu, the palette and the key list, and their keys can be changed in `keymap.toml`. When one is chosen, its ID is returned as an effect, and the frontend runs it.
- **Details (pressing inside a field)**: in input fields and the palette's field, the place pressed, dragging, and two and three clicks are accepted. The terminal screen does not use this.
- **Details (replacing only the current match)**: in the replace fields, Enter finds the next match in the upper field and replaces in the lower field. So that a button can replace, the command `search.replace_one` replaces whichever field is active. It has no key.
- **Behavior**: on the terminal screen, only the grouping of the menus and the list of operations changes, and Ctrl+F and Ctrl+H switch between find and replace inside the find field too. Settings, other keys and file formats do not change.
- Rejected alternatives: adding headings and keeping one level (the row of headings would not fit an 80-column terminal). Taking less used items out of the menu and leaving them only in the palette (fewer places can be reached with the keyboard alone). Keeping the current form only in the terminal (there would be two orders, which would drift apart).

## ADR-0118 Add a way to change settings one at a time (v0.7.2)

**Confirmed** (that settings can be changed from a screen. Decided by the user on 2027-01-02). The "details" below and the version number are **proposed**.

- **Reason**: a frontend that is not a terminal should be able to list the settings and change them one by one. The names, types, ranges and allowed places of the keys exist only in the table of evo-app (ADR-0072). If the frontend had its own table, the two would drift apart each time a key is added. The rule of keeping comments when rewriting (ADR-0089) should also be kept in one place.
- **Decision (list)**: return a list of the settings. Each item has the key, the form of value it accepts (true or false, a choice, a number and its range, a size, text, a list of text), the default value, the value in the user settings, whether it is written there, the value of the open folder's settings when that one wins, and when it takes effect (at once, from the next document opened, from the next start). Names and descriptions are not included. Each frontend has its own, to suit how it lays them out.
- **Decision (rewriting one item)**: extend the rewriting done when a color scheme is chosen (ADR-0089) to every item. Only that item of the user's `config.toml` is rewritten, and it is applied at once. It can also be removed to go back to the default. The rules are in 06 §6.5.1.
- **Details (how it is written)**: the place of the value is found by reading the TOML. Values written as `display.theme = "light"` or `display = { theme = "light" }`, which were refused until now, can be rewritten too. No dependency is added.
- **Details (when it is refused)**: if the settings file is written incorrectly, is open in a tab with unsaved changes, or has no place the item can go, the file is left untouched and the reason is returned.
- **Details (`pro.*`)**: `pro.*` is still not interpreted (06 §6.4), so it is written without checking the value, and the list passes its contents as they are.
- **Details (previewing a color scheme)**: while a color scheme is being picked from a list, it can be shown without changing the settings (the same way as the box in 05 §5.6).
- **Details (boundary)**: `App::settings_state`, `App::change_setting` and `App::preview_theme`. The types are used from `front::settings` of evo-api. This only adds; the boundary contract (0.11) and the existing types do not change.
- **Behavior**: the terminal screen of the free version does not change.
- Options not taken: using toml_edit (one more dependency; to replace one value, knowing its place is enough). Letting Core hold the display model of a settings screen (the terminal screen does not use it, so the free version would carry a large part for nothing).

## Open questions

| Number | Subject | Related documents |
|---|---|---|
| ~~OQ-01~~ | TUI parts → confirmed in ADR-0019 | 02 |
| ~~OQ-02~~ | Scope of v0.1 → confirmed in ADR-0020 | 01 |
| ~~OQ-03~~ | Speed targets → confirmed in ADR-0026 (2026-12-17, confirmed without changing values after measurement) | 01 |
| ~~OQ-04~~ | Line-breaking rules for wrapping → confirmed in ADR-0052 (push out only, no hanging, can be turned off in settings) | 01 |
| ~~OQ-05~~ | Check GPUI's stability, Windows IME and accessibility in a prototype → GPUI chosen in ADR-0115 | 02, 08 |
| ~~OQ-06~~ | Copyright holder notation → confirmed in ADR-0021 | — |
| ~~OQ-07~~ | In which version to support macOS → confirmed in ADR-0101 (trial version for Apple silicon in v0.6.20) | 01 |
| ~~OQ-08~~ | Undo history → confirmed in ADR-0023 (linear in v0.1) | 04 |
| ~~OQ-09~~ | Swap format → confirmed in ADR-0027 (whole text) | 04 |
| ~~OQ-10~~ | Default line break for new files → confirmed in ADR-0022 (CRLF) | 04 |
| ~~OQ-11~~ | Editing while loading large files → confirmed in ADR-0051 (v0.1 stays read-only; decided again from v0.2 based on user feedback) | 04 |
| ~~OQ-12~~ | How LayoutQuery is passed → confirmed in ADR-0028 (argument) | 05 |
| ~~OQ-13~~ | Theme format → confirmed in ADR-0054 (TOML, name hierarchy, `inherits`) | 05 |
| ~~OQ-14~~ | Windows 10 → confirmed in ADR-0024 (best effort) | 06 |
| ~~OQ-15~~ | Code signing → confirmed in ADR-0051 (v0.1 is not signed). The installed version is not signed either (ADR-0110) | 06 |
| ~~OQ-16~~ | Legacy console → confirmed in ADR-0025 (not supported) | 06 |
| ~~OQ-17~~ | Vulnerability reporting channel → confirmed in ADR-0051 (GitHub private vulnerability reporting) | 07 |
| ~~OQ-18~~ | rustls root certificates → decided in ADR-0071 to use the OS certificate store (rustls-platform-verifier) | 02, 07 |
| ~~OQ-19~~ | Tool for building the installer (ADR-0038) → Inno Setup (ADR-0110) | 06 |
| ~~OQ-20~~ | Settings locations and portable handling on Linux and macOS (ADR-0038. Linux confirmed in ADR-0054: XDG by default, portable if `evoeditor-config/` is next to it. macOS confirmed in ADR-0101: same as Linux) | 01, 06 |
| ~~OQ-21~~ | How to split AI integration and external operation features between the free and paid editions → confirmed in ADR-0102 (all in the paid edition only) | 01, 02 |
