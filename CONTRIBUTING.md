# Contributing to AERO

Thanks for wanting to help. AERO is a Windows desktop AI assistant built with
Tauri 2, Rust, React and TypeScript. Bug reports, fixes, docs improvements and
small focused features are all welcome.

## Before you start

- Search [existing issues](https://github.com/binqasimajwa-ship-it/aero/issues)
  before opening a new one.
- For anything larger than a small fix, open an issue first so we can agree on
  the approach before you spend time coding.
- Never include API keys, tokens, personal file paths or screenshots with
  private information in issues, commits or pull requests.

## Development setup (Windows)

Requirements: Windows 10/11, Node.js 20+, Rust (MSVC toolchain), Visual Studio
Build Tools with "Desktop development with C++", and WebView2.

```powershell
npm install
npm run dev          # terminal 1: Vite dev server on http://127.0.0.1:1420
npm run tauri dev    # terminal 2: build and launch the desktop app
```

## Checks before opening a pull request

```powershell
npm run build        # TypeScript check + production frontend build
npm test             # frontend unit tests
cd src-tauri
cargo test           # Rust backend tests (one manual desktop test is ignored)
```

All four should pass on Windows before you submit a PR. If you add behaviour,
add or update tests for it. Keep changes focused: one fix or feature per pull
request is easiest to review.

## Pull requests

- Describe what changed and why, and link the issue it fixes (`Fixes #123`).
- Include a short note on how you tested it on Windows.
- Keep the existing architecture: Tauri commands and events in `src-tauri/src`,
  the renderer bridge in `src/lib/bridge.ts`, no stubs or TODOs in the product.
- Do not commit secrets, `target/`, `node_modules/`, `dist/`, `context.md`,
  logs or the Stitch design export folders (they are ignored by `.gitignore`).
- By contributing you agree that your contributions are licensed under the
  project's [MIT License](LICENSE).

## Good first contributions

- Improve error messages when a provider or model rejects a request.
- Add tests around provider request formats and screen geometry helpers.
- Improve docs and screenshots in the README.
- Fix accessibility or keyboard navigation issues in the dashboard.

## Code of conduct

Be kind and constructive. Harassment or personal attacks will not be tolerated.
