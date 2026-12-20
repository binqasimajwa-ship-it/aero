![AERO — your Windows desktop, actually operated by AI](docs/social-preview.png)

# AERO

**AERO is an open-source desktop AI agent for Windows that actually uses your computer** — it opens apps, clicks real controls through Windows UI Automation, types, browses the web and finishes multi-step tasks from one sentence or a spoken command.

[![CI](https://github.com/binqasimajwa-ship-it/aero/actions/workflows/ci.yml/badge.svg)](https://github.com/binqasimajwa-ship-it/aero/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-006194.svg)](LICENSE)
![Platform: Windows](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-007BB9.svg)

## See AERO work

![AERO opening Chrome with the requested profile and searching YouTube](docs/demo.gif)

<sub>AERO opening Chrome with the requested profile and searching YouTube for "Skydive Alternative". The click-through cursor, bubble and monitor glow overlay is hidden from Windows screen recordings by design; the compact launcher shows live progress.</sub>

## The problem AERO solves

Most AI assistants can only tell you *how* to do something on your PC. AERO does it:

| You say | Chat assistant | AERO |
|---|---|---|
| "Open Chrome, pick my Muhammad profile and search YouTube for lofi hip hop" | Explains the steps | Opens Chrome, selects the profile, searches YouTube and shows the results |
| "Check my OpenRouter dashboard and tell me what I spent since yesterday" | Asks you to paste the page | Reads the window that is already open, scrolls and answers |
| "Open Notepad and type a short note" | Gives you text to copy | Opens Notepad and types it |

AERO works on the real Windows desktop with mouse, keyboard, app launching and Windows UI Automation, with a screenshot sent to vision-capable models when available. Every step is verified: AERO checks whether the screen, window title or controls actually changed and refuses to loop on a click that does nothing.

While a task runs you can see what it is doing: a ghost cursor glides to each action, a small bubble shows the model's own sentence, and a soft glowing border traces your monitor edges like a system-level activity indicator. It never takes focus or blocks your clicks.

## Try it in 60 seconds

1. Download the latest installer from [**Releases**](https://github.com/binqasimajwa-ship-it/aero/releases/latest) (`AERO_2.5.0_x64-setup.exe`).
2. Install and open AERO. Finish the four onboarding screens: choose your AI provider, enable the permissions, optionally enter your own Groq voice key, then **Launch AERO**.
3. Press `Ctrl + Space` anywhere in Windows to open the floating launcher.
4. Type or say a task and press Enter:

```text
Open File Explorer
Open Notepad and type hello from AERO
Open Chrome, select the Muhammad profile, and search YouTube for lofi hip hop
Summarize my Downloads folder
```

AERO needs its own AI provider key or a signed-in Claude/ChatGPT subscription. Voice input is optional and uses your own Groq API key (or Windows speech without one).

### Try AERO with no API key (local demo provider)

Want to see the desktop automation without connecting an AI provider? Start the included scripted demo provider:

```powershell
node examples/mock-provider.mjs
```

In AERO open **AI Providers → Custom**, set **Base URL** to `http://127.0.0.1:8099/v1`, enter any API key such as `demo-key`, choose a model, click **Test Connection**, then **Save & use provider**. Ask AERO: `open notepad and type hello from AERO`.

The demo provider is a tiny local stub with scripted Notepad replies for testing the UI and automation loop. It is not a real AI model.

## Build from source

**Requirements (Windows 10/11):** [Node.js](https://nodejs.org/) 20+, [Rust](https://rustup.rs/) with the MSVC toolchain, Visual Studio Build Tools with "Desktop development with C++", and Microsoft Edge WebView2.

```powershell
npm install
npm run dev          # terminal 1: Vite dev server on http://127.0.0.1:1420
npm run tauri dev    # terminal 2: build and launch the desktop app
```

Checks and release build:

```powershell
npm run build        # TypeScript check + frontend production build
npm test             # frontend unit tests (Vitest)
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build  # NSIS installer in src-tauri/target/release/bundle/nsis/
```

## Features

- **Real desktop control** — opens apps, folders, files and URLs; clicks coordinates or named UI Automation controls; types text with real keystrokes; presses shortcuts; scrolls; lists folders; waits.
- **Multi-step agent loop** — batches up to 8 actions per model reply, tracks the window AERO opened (never mistakes your other Chrome window for its own), inspects the foreground window's UI Automation controls and visible text, and verifies every action's effect.
- **Already-open awareness** — if you say a page or app is already open, AERO uses that window instead of opening another.
- **Visual presence overlay** — ghost cursor, thought bubble with the model's own sentence, and a square glowing frame on every monitor edge; click-through, never steals focus, hidden from AERO's own screenshots.
- **Speed tuned** — pooled HTTP connections, parallel screenshot and UI Automation capture, adaptive change detection instead of fixed sleeps, text-only turns skipping screenshot encoding, and system-prompt caching.
- **Floating voice/text launcher** — global `Ctrl + Space`, compact docked state while a task runs, Stop button to cancel.
- **Dashboard** — recent activity, task history with full results, provider management, settings, keyboard shortcuts.
- **Local first** — tasks, settings and provider configs in local SQLite; API keys in Windows Credential Manager; no telemetry.

## AI providers and subscriptions

| Provider | Auth | Notes |
|---|---|---|
| OpenAI | API key or ChatGPT (Codex) subscription | Dynamic model list, vision |
| Anthropic | API key or Claude Pro/Max subscription | OAuth sign-in like Claude Code |
| Google Gemini | API key | Dynamic model list; real-time voice models are hidden from text tasks |
| OpenRouter | API key | Dynamic live catalogue |
| NVIDIA NIM | API key + Base URL | OpenAI-compatible |
| Ollama | Local, no key | OpenAI-compatible, text-only |
| Custom | API key + Base URL | Azure OpenAI, vLLM, LiteLLM or any OpenAI-compatible endpoint |

Subscription sign-in opens the provider's official OAuth page in your browser and stores tokens in your private app-data folder. Each user signs in to their own account; no credentials ship with the app.

## Voice input

Voice commands use Groq Whisper (`whisper-large-v3-turbo`) when you save your own Groq API key. The onboarding screen includes a **Create a Groq API key** button that opens `https://console.groq.com/keys` plus step-by-step guidance; the same panel is in **Settings → Voice Input**. Without a Groq key, AERO falls back to Windows speech recognition (enable **Online speech recognition** in Windows Settings → Privacy & security → Speech).

## Privacy and security

- API keys are stored in Windows Credential Manager, never in SQLite or the renderer.
- No API keys are built into AERO; every user supplies their own provider and voice keys.
- Subscription tokens live in `%APPDATA%\com.aero.desktop\subscriptions.json` and refresh automatically.
- Prompts, screenshots and screen observations go only to the AI provider you choose. There is no AERO server or analytics.

## Project layout

- `src/` — React + TypeScript UI: onboarding, launcher, dashboard, desktop overlay (`src/overlay/`).
- `src-tauri/src/` — Rust backend: Tauri commands (`lib.rs`), SQLite (`db.rs`), providers and request formats (`providers.rs`), desktop actions (`desktop.rs`), screen and UI Automation observation (`screen.rs`), agent loop (`tasks.rs`), OAuth subscriptions (`subscriptions.rs`), voice (`voice.rs`), overlay (`overlay.rs`).
- `examples/mock-provider.mjs` — local no-key demo provider.
- `docs/social-preview.png` — repository social preview image.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks and guidelines. Good first contributions include better provider error messages, extra tests and accessibility fixes.

## License and credits

MIT — see [LICENSE](LICENSE). Desktop-automation ideas were informed by [Opensky](https://github.com/saadkamal/opensky); see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
