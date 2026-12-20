# Contributing

English | [日本語](CONTRIBUTING.ja.md)

Thank you for your interest in evoeditor. Bug reports, suggestions and pull requests are welcome.

## Before you start

- The specifications and design records are in [docs/](docs/en/README.md) (English translation; the Japanese originals in [docs/](docs/README.md) take precedence). This project decides the specification first and writes code after. If you want behavior that differs from the specification, please open an issue to discuss it first.
- Do not report vulnerabilities in issues. Use the method in [SECURITY.md](SECURITY.md).
- Issues and pull requests may be written in English or Japanese.

## Pull requests

- Create a `feat/…` or `fix/…` branch from `main` and send a pull request.
- Make sure `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- When fixing a bug, first add a test that reproduces it.
- Write commit subjects in the form `feat: …`, `fix: …` or `docs: …`, describing what you did.
- If you change a document under `docs/`, update its English translation under `docs/en/` in the same pull request (ADR-0073). If you cannot write one of the languages, say so in the pull request and we will fill it in.

## License and DCO

- Contributions are provided under MIT OR Apache-2.0, the same as this project.
- Add a `Signed-off-by:` line to every commit to show that you agree to the [Developer Certificate of Origin](https://developercertificate.org/) (`git commit -s`). There is no CLA.
- Do not copy code under GPL, LGPL, AGPL or similar licenses. When adding a dependency, use only permissively licensed ones (the allow list in docs/07-licensing.md).

## AI assistance

Code written with AI assistance is accepted. However, the contributor must understand and verify its content and take responsibility under the DCO. Add a line such as `Assisted-by: <tool name>` to commits made with AI assistance.
