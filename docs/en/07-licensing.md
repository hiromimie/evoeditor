# 07. Licenses, dependencies, names and AI-generated code

[English](07-licensing.md) | [日本語](../07-licensing.md)

> This is an English translation of the Japanese document [../07-licensing.md](../07-licensing.md). If the two differ, the Japanese version is correct (ADR-0073).

The public side is MIT OR Apache-2.0 (ADR-0003), the paid version has its own EULA, and dependencies are limited to permissive licenses (ADR-0007). This document sets out the concrete rules and checks for keeping to that. It is not legal advice; it will be reviewed once by a professional before sales begin (ADR-0015).

Status legend: **Confirmed** / **Proposed** / **Not started**.

## 1. License of the project itself

| Item | Content | Status |
|---|---|---|
| Public side | MIT OR Apache-2.0. LICENSE-MIT and LICENSE-APACHE are placed at the repository root (ADR-0003, ADR-0021) | Confirmed |
| Copyright notice | `Copyright (c) 2026 hiromimie` (ADR-0021) | Confirmed |
| Crate metadata | Each crate's `Cargo.toml` has `license = "MIT OR Apache-2.0"` (set once for the workspace) | Proposed |
| SPDX headers in source files | Not added (the files at the repository root and `Cargo.toml` are enough) | Proposed |
| NOTICE file | Not provided. It is optional under Apache-2.0, and providing one obliges redistributors to keep it | Proposed |
| Paid version | Its own EULA. The public side's LICENSE-MIT and LICENSE-APACHE and the list of third-party licenses are included in the distribution and on the About screen | Confirmed |

## 2. Contributions

| Item | Content | Status |
|---|---|---|
| How they are accepted | Only on the public side. DCO (`Signed-off-by:`) is required; no CLA is used (ADR-0004) | Confirmed |
| License of contributions | inbound = outbound. Contributions are considered provided under MIT OR Apache-2.0 | Confirmed |
| Paid version | Does not accept contributions | Confirmed |
| Start of acceptance | After the repository is made public and CONTRIBUTING.md is in place | Proposed |
| CI | Add a DCO check when we start accepting contributions | Proposed |

## 3. Licenses of dependencies

### 3.1 Allow list

What goes into `[licenses] allow` of cargo-deny. An expression joined with `OR` passes if any one of them is in the allow list.

| License | Public side | Paid version | Notes |
|---|---|---|---|
| MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception | Allowed | Allowed | |
| BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD | Allowed | Allowed | |
| Unicode-3.0, Unicode-DFS-2016 | Allowed | Allowed | Unicode data |
| BSL-1.0 | Allowed | Allowed | Boost Software License (not the Business Source License). Used by xxhash-rust (§3.4). Must be added to `allow` in `deny.toml` (ADR-0046) |
| CC0-1.0 | Allowed | Allowed | notify and others |
| OFL-1.1 | Not allowed | Allowed | Only for fonts bundled with the paid version |
| MPL-2.0, CDLA-Permissive-2.0, and so on | Approved individually | Approved individually | When approved, add to `exceptions` with the crate name, and record the reason in 03 |
| GPL, LGPL, AGPL (all versions) | Not allowed | Not allowed | |
| Non-OSS (use restrictions, Business Source License, and so on) | Not allowed | Not allowed | |

### 3.2 Checks

| Check | Public side | Paid version | Status |
|---|---|---|---|
| cargo-deny (licenses, bans, sources, advisories) | Every CI run (09 §4) | Every CI run (09 §4) | Proposed |
| No git dependencies | `unknown-git = "deny"` | Only the public hiromimie/evoeditor is allowed | Proposed |
| License boundary check | — | cargo-deny misses crates with `publish = false`, so count the licenses of all dependencies with `cargo metadata` and fail if any is outside the allow list | Proposed |
| Where GPUI comes from | — | Only the crates.io version is allowed. git dependencies fail CI (ADR-0007) | Confirmed |
| List of third-party licenses | Generate THIRD-PARTY-NOTICES with cargo-about and include it in the distribution | The same, plus bundled material such as fonts | Proposed |

- Exceptions to advisories are written in `deny.toml` with the reason, only for those whose fixed version cannot be used yet. They are removed once it can. There are no exceptions now. The exception for RUSTSEC-2026-0724 (zbus) added in v0.6.23 (ADR-0105) was removed because a fixed version is available in the zbus 5 series (5.19.2) (2026-12-30).

### 3.3 Inventory of bundled material

Bundled material other than crates, such as tree-sitter grammars, highlight queries, themes and fonts, is recorded one item at a time in an inventory (`assets/NOTICES.toml`): source URL, version, license, and whether attribution is required. CI detects "bundling a file not in the inventory" and "a license outside the allow list".

| Bundled material | Rule |
|---|---|
| tree-sitter grammars | Check the license of each one (most are MIT). Limit the languages bundled (ADR-0018) |
| Highlight queries | Under a license in the allow list, or written by us. MPL-2.0 is approved individually. GPL is forbidden (ADR-0007) |
| Fonts | Paid version only. Under OFL-1.1 (Noto Sans JP and the like) |
| Installer parts (v0.6.28, ADR-0110) | The setup and uninstaller parts of Inno Setup 7.1.1 are in the distributed installer. Inno Setup License (permissive. Commercial use is allowed, on condition that the copyright notice and URLs are not removed. Checked in license.txt on 2026-12-30). The notice that is already in the installer's "About" is kept. They are not in the executable itself |

- The authors of Inno Setup ask for-profit users with more than 5,000 US dollars of revenue a year to buy a commercial license (it is not required; donations count as revenue. Checked on the order page on 2026-12-30). The free version is not expected to fall under this now. It is checked again if Inno Setup is used for the installer of the paid version.

### 3.4 Dependencies of v0.1

**Confirmed** (ADR-0046). Checked on crates.io on 2026-12-15. The versions are for what goes into the v0.1 product and for test crates (02 §6 has the list by area). Benchmark and fuzz crates and CI tools (divan, cargo-fuzz, libfuzzer-sys, cargo-deny, cargo-about, cargo-semver-checks) follow 09 §7 and 02 §6. A license with `OR` passes if any one of them is in the allow list (§3.1).

| Use | Crate | Version | License |
|---|---|---|---|
| Rope | ropey | 1.6.1 | MIT |
| Encodings | encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| Encoding detection | chardetng | 1.0.0 | Apache-2.0 OR MIT |
| Terminal | crossterm | 0.29.0 | MIT |
| Win32 API | windows-sys | 0.101.0 | MIT OR Apache-2.0 |
| Arguments | lexopt | 0.3.2 | MIT |
| Settings | toml | 1.2.3 | MIT OR Apache-2.0 |
| Settings (keeping comments during migration) | toml_edit | 0.25.22 | MIT OR Apache-2.0 |
| Settings types | serde | 1.0.230 | MIT OR Apache-2.0 |
| Character boundaries | unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 |
| Character width | unicode-width | 0.2.3 | MIT OR Apache-2.0 |
| Search | regex | 1.13.2 | MIT OR Apache-2.0 |
| Search (on the rope) | regex-cursor | 0.1.5 | MIT OR Apache-2.0 |
| Localization | fluent-bundle | 0.16.0 | Apache-2.0 OR MIT |
| Language tags | unic-langid | 0.9.6 | Apache-2.0 OR MIT |
| OS language | sys-locale | 0.3.2 | Apache-2.0 OR MIT |
| Hashing | xxhash-rust | 0.8.21 | BSL-1.0 |
| diff | imara-diff | 0.2.0 | Apache-2.0 |
| File watching (v0.2. Only inside evo-platform) | notify | 9.0.1 | CC0-1.0. On macOS, the `macos_fsevent` feature is used, which pulls in objc2-core-services (Zlib OR Apache-2.0 OR MIT). Its dependency inotify is ISC, walkdir is Unlicense/MIT. v0.2 used 8.2.2 because the MSRV was 1.88; v0.3 raised the MSRV to 1.91 and moved to 9.0 (ADR-0054). Pulls in windows-sys 0.61 separately (cargo-deny only warns) |
| Logging | log | 0.4.35 | MIT OR Apache-2.0 |
| Parsing (v0.3. Only inside evo-syntax) | tree-sitter | 0.27.3 | MIT. Rust 1.90 or later (checked on crates.io on 2026-12-18) |
| Grammars (v0.3) | tree-sitter-rust 0.24.2, -c 0.24.2, -cpp 0.23.4, -c-sharp 0.25.0, -python 0.25.0, -javascript 0.25.0, -typescript 0.23.2, -json 0.24.8, -toml-ng 0.7.0, -yaml 0.7.2, -md 0.5.4, -html 0.23.2, -css 0.25.0, -xml 0.7.0, -bash 0.25.1, -powershell 0.26.6 | As listed | All MIT (checked on crates.io on 2026-12-18). The highlighting rules (highlights.scm) included in the crates are used as they are, so they appear in the cargo-about list under the crate's license. No files were copied from outside the crates, so nothing needs to be added to the inventory (§3.3) |
| Grammars (v0.6.13, ADR-0093) | tree-sitter-go 0.25.0, -java 0.23.5, -php 0.26.0 | As listed | All MIT (checked on crates.io on 2026-12-23). The highlighting rules are handled as above |
| Parsing helper (v0.3. Only inside evo-syntax) | streaming-iterator | 0.1.9 | MIT OR Apache-2.0. Used to iterate over tree-sitter query results |
| Lexer for simple highlighting (v0.4.2. Only inside evo-syntax) | logos | 0.16.2 | MIT OR Apache-2.0. Rust 1.80 or later. Generates lexer code with a macro (at build time only, it uses regex-syntax, regex-automata, syn and others, all MIT OR Apache-2.0; aho-corasick and memchr are Unlicense OR MIT). Checked on crates.io on 2026-12-18 (ADR-0058) |
| Clipboard (v0.3, Linux. Only inside evo-platform) | arboard | 3.7.0 | MIT OR Apache-2.0. The image feature is turned off and Wayland's data-control is enabled. X11 and Wayland communication uses pure-Rust dependencies (x11rb, wayland-client), so a static musl build needs no C libraries |
| Signals (v0.3, non-Windows. Only inside evo-platform) | signal-hook | 0.3.18 | MIT OR Apache-2.0. The same version crossterm uses |
| OS calls (v0.3, non-Windows. Only inside evo-platform) | libc | 0.2.192 | MIT OR Apache-2.0. Used for `statfs`. The same version crossterm and signal-hook use |
| .gitignore matching and file listing (v0.4. Only inside evo-workspace) | ignore | 0.4.35 | Unlicense OR MIT. glob filtering is also done with ignore's overrides (its dependency globset has the same license) |
| Recycle bin (v0.4, Linux. Only inside evo-platform) | trash | 5.4.2 | MIT. Only the FreeDesktop method is used (`default-features = false`, `features = ["freedesktop"]`). On Windows, windows-sys's `SHFileOperationW` is called directly (06 §6.7). On macOS (v0.6.20), the `NSFileManager` method is used |
| Git (v0.4. Only inside evo-vcs) | gix | 0.91.0 | MIT OR Apache-2.0. Rust 1.95 or later. Only the `sha1`, `status` and `index` features (no networking or external process features; does not pull in curl or OpenSSL). Checked on crates.io on 2026-12-18 |
| Timestamps for local history (v0.4.8. Only inside evo-app) | jiff | 1.1.1 | Unlicense OR MIT. The same version gix (gix-date) uses, so no new crate is added. Used to show history version times in the PC's time zone (ADR-0065) |
| Git (v0.4. Only inside evo-vcs) | gix-fs | 1.0.0 | MIT OR Apache-2.0. Used only for the permission type (`SharedPermissions`) when writing the index. The same version gix uses |
| Clipboard (v0.6.20, macOS. Only inside evo-platform) | arboard | 3.7.0 | Same as Linux. On macOS it pulls in objc2, objc2-app-kit and objc2-foundation (MIT, or Zlib OR Apache-2.0 OR MIT) |
| Keychain (v0.6.20, macOS. Only inside evo-platform) | security-framework | 3.7.0 | MIT OR Apache-2.0. The same version that rustls-platform-verifier uses |
| Unifying how names are written (v0.6.20, macOS. evo-core and evo-vcs) | unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0. Its dependency tinyvec is Zlib OR Apache-2.0 OR MIT |
| Waiting for terminal input (macOS since v0.6.20, Linux since v0.6.23. From crossterm) | filedescriptor | 0.8.3 | MIT. Used by `use-dev-tty` of crossterm (06 §9.2, §9.3) |
| Tests (development) | insta | 1.49.0 | Apache-2.0 |
| Tests (development) | proptest | 1.12.0 | MIT OR Apache-2.0 |
| Tests (development) | vt100 | 0.18.1 | MIT (checked on crates.io on 2026-12-16. ADR-0050) |

Dependencies added and removed in v0.5 (**Confirmed**. ADR-0068 to ADR-0071. Versions are checked on crates.io at implementation time and written in this table):

| Use | Crate | License | Notes |
|---|---|---|---|
| HTTP (only inside evo-platform) | ureq 3.6.0 | MIT OR Apache-2.0 | Features `rustls-no-provider`, `platform-verifier`, `win-system-proxy` (winreg, MIT). The webpki-roots feature is not used. JSON is read with serde_json, so `json` is not used |
| TLS cryptography (only inside evo-platform) | rustls 0.23 with `ring` | Apache-2.0 OR ISC OR MIT; ring is Apache-2.0 AND ISC | aws-lc-rs needs a C build, so it is not used |
| Root certificates (only inside evo-platform) | rustls-platform-verifier (through ureq) | MIT OR Apache-2.0 | The OS certificate store (OQ-18). webpki-root-certs (CDLA), which is pulled in only for wasm, is not used, so `[graph] targets` in `deny.toml` is narrowed to the OSes we ship |
| Credentials (only inside evo-platform) | On Linux, keyring-core 1.1.0 and zbus-secret-service-keyring-store 1.0.1 (`rt-async-io-crypto-rust`) | MIT OR Apache-2.0 | Talks to the Linux Secret Service without C libraries. The Windows Credential Manager is called directly through windows-sys (to avoid two versions of windows-sys) |
| LSP types (only inside evo-lsp) | lsp-types | MIT | |
| JSON (evo-lsp, evo-app, evo-vcs) | serde_json 1.0.157 | MIT OR Apache-2.0 | |
| Update verification (only inside evo-app) | sha2 0.11.3, minisign-verify 0.3.2 | MIT OR Apache-2.0, MIT | |
| Update extraction (only inside evo-app) | zip 9.10.1 (`deflate-flate2` only), flate2 1.1.11, tar 0.4.47 (no default features) | MIT, MIT OR Apache-2.0, MIT OR Apache-2.0 | Only extraction is used. zip and tar are included on both OSes (so tests can create both) |
| Tests (development, evo-app) | minisign 0.11.0 | MIT | Signs fake releases. Not included in the product |
| Removed | gix, gix-fs | — | Git now uses the PC's git (ADR-0069) |

- Add BSL-1.0 (xxhash-rust) to the allow list in `deny.toml`. Without it, cargo-deny fails.
- Rust is pinned to 1.101 with `rust-toolchain.toml` (from v0.6.29. ADR-0112. 1.97 before that). The MSRV is 1.91 or later (from v0.3; tree-sitter 0.27 needs 1.90 and notify 9 needs 1.91. ADR-0054. 1.88 up to v0.2). From v0.4, 1.95 or later (gix 0.91 needs 1.95. ADR-0056). From v0.6.30, 1.101 or later (newer features of the standard library and Cargo are used. ADR-0113).
- Versions were pinned in `Cargo.lock` at M0, and cargo-deny and cargo-about are run on every update.
- When raising dependencies, choose only versions published at least 7 days ago (ADR-0113). This lowers the risk of picking up a hijacked release. Run `cargo update` with Cargo's `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE="7 days"`. Fixes for vulnerabilities do not wait 7 days. With this setting, a version already in use that is less than 7 days old can go back to an older one, so check the diff of `Cargo.lock` after the update and restore anything that went down with `cargo update --precise`.

## 4. Code from other projects

- Code under a license in the allow list (§3.1) may be reused. Write the source and the fact that it was changed at the top of the copied file, and list it in THIRD-PARTY-NOTICES.
- Do not copy GPL, LGPL or AGPL code. Avoid transcribing it or rewriting it word for word too.
- Code from the old repository may be ported, because the author is the same (ADR-0001).
- The names and treatment of individual projects are not written in the repository.

## 5. Name and logo (TRADEMARKS.md)

We do not apply for a trademark; we only publish usage rules (ADR-0008). Before making the repository public, place TRADEMARKS.md with the following content.

1. The names "evoeditor", "evoeditor-pro" and "evoeditor pro", and the logo, are not licensed for use by the code licenses (MIT, Apache-2.0). The permitted uses are as follows.
2. When redistributing an unmodified evoeditor, you may use the name as is.
3. When distributing a modified version or a fork, use a different name. Descriptions that indicate the origin, such as "based on evoeditor", are welcome.
4. "evoeditor pro" and "evoeditor-pro" are used only by the author.

The icon of the executable (`bins/evoeditor/evoeditor.ico`) and the icon in the README (`.github/icon.svg`) also count as this logo (ADR-0107, ADR-0108).

Since there is no registered trademark, these rules work mainly as a request. If it becomes necessary, we will consider applying.

## 6. AI-generated code

Sets out how ADR-0015 is applied.

| Item | Rule | Status |
|---|---|---|
| Checking the terms | For the plan of each AI tool used, check that the rights to the output belong to the user and that commercial use is allowed, and save the terms as of that time. Check again if the plan or the terms change | Confirmed |
| Recording in commits | Contributors add a line such as `Assisted-by:` to commits made with AI assistance (ADR-0015). The author's commits keep the lines that AI tools add (`Co-Authored-By:` and so on) without deleting them | Contributors: Confirmed, author: Proposed |
| Recording human involvement | Keep records of specifications, design, reviews and fixes (docs/ and PRs in this repository) | Confirmed |
| Mixing in other people's code | Do not paste GPL code into prompts to AI. Before releasing the paid version, run a similar-code check (ScanCode or similar) | Confirmed |
| Contributors | CONTRIBUTING.md says "You may use AI assistance, but the contributor must understand and verify the content and take responsibility under the DCO" | Confirmed |
| Protecting the paid version | Do not rely on copyright; protect it by keeping the source private, the EULA and license keys | Confirmed |

## 7. Checks before making the repository public

The details of "before making it public" in ADR-0017. All were checked on 2026-12-17, and the repository was made public together with the release of v0.1.0.

- [x] Scan the full history with gitleaks or similar for secrets (tokens, keys) (2026-12-17, gitleaks 8.30.1 over the full history and the working folder. Nothing found)
- [x] The author names and email addresses in the history are only ones that may be made public (published as they are. ADR-0051)
- [x] LICENSE-MIT, LICENSE-APACHE, README, CONTRIBUTING.md, TRADEMARKS.md and SECURITY.md are in place
- [x] cargo-deny and generation of THIRD-PARTY-NOTICES pass in CI
- [x] docs/ contains no paid-version details that are not to be published (implementation, prices, sales procedures). The list of paid features and the boundaries and extension points may be written

## 8. Open questions

| Number | Subject |
|---|---|
| ~~OQ-17~~ | Vulnerability reporting channel → confirmed in ADR-0051 (GitHub private vulnerability reporting) |
| ~~OQ-18~~ | Root certificates for rustls → decided in ADR-0071: the OS certificate store (rustls-platform-verifier) (webpki-roots is not included) |
