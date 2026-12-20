# AERO

AERO is a Windows desktop AI assistant: onboarding, a dashboard, a floating
`Ctrl + Space` launcher with voice or text input, and a desktop agent that can
actually operate your PC (open apps, folders, files and URLs, type, press keys,
click controls, scroll, and use Windows UI Automation with optional vision).

AERO runs entirely on your computer. You bring your own AI provider key or sign
in with an existing Claude or ChatGPT subscription.

## Features

- **Onboarding** — welcome, provider setup, permissions (including microphone),
  guided Groq voice-key setup, and a summary before launching.
- **Floating launcher** — global `Ctrl + Space`, voice input via your own Groq
  Whisper key (or Windows speech as fallback), and text commands.
- **Desktop agent** — multi-step tasks with batched tool calls, Windows UI
  Automation, foreground window tracking, real action verification, and a
  repeat-action guard. A ghost cursor, thought bubble, and monitor-edge glow
  show what AERO is doing.
- **Providers** — OpenAI, Google Gemini, Anthropic, OpenRouter, NVIDIA NIM,
  Ollama (local), and custom OpenAI-compatible endpoints, with dynamic model
  lists and connection tests.
- **Subscriptions** — use a Claude Pro/Max subscription or a ChatGPT
  (Codex) subscription instead of a pay-as-you-go API key.
- **Local history** — tasks and settings live in local SQLite; API keys are
  stored in Windows Credential Manager. Subscription tokens are stored in your
  private app-data folder (`%APPDATA%\com.aero.desktop\subscriptions.json`).

## Requirements (Windows)

- Windows 10/11 (x64)
- [Node.js](https://nodejs.org/) 20 or newer
- [Rust](https://rustup.rs/) with the MSVC toolchain (`rustup default stable-msvc`)
- Visual Studio Build Tools with the "Desktop development with C++" workload
- Microsoft Edge WebView2 (included with Windows 11 and modern Windows 10)

## Development

```powershell
npm install
npm run dev          # Vite dev server on http://127.0.0.1:1420
```

In a second terminal:

```powershell
npm run tauri dev    # builds and launches the debug desktop app
```

Or run the already-built debug executable while Vite is running:

```powershell
.\src-tauri\target\debug\aero.exe
```

Debug builds load the UI from Vite (`http://127.0.0.1:1420`), so the dev server
must be running or the window shows a connection error.

## Tests and checks

```powershell
npm run build                      # TypeScript check + production frontend build
npm test                           # frontend unit tests (Vitest)
cd src-tauri
cargo test                         # Rust backend tests
```

## Release build

```powershell
npm run build
npm run tauri build
```

The NSIS installer is written to
`src-tauri\target\release\bundle\nsis\`. No API keys are compiled into the app:
every user enters their own provider and Groq voice keys, or signs in with their
own subscription.

## Voice input

Voice commands use Groq Whisper (`whisper-large-v3-turbo`) when you save a Groq
API key during onboarding or in **Settings → Voice Input**. The onboarding screen
includes a shortcut to `https://console.groq.com/keys` and step-by-step guidance
for creating a key. Without a key, AERO falls back to Windows speech recognition
(turn on **Online speech recognition** in Windows Settings → Privacy & security → Speech).

## Project layout

- `src/` — React + TypeScript UI (onboarding, launcher, dashboard, desktop overlay)
- `src-tauri/src/` — Rust backend: Tauri commands, SQLite, providers, desktop
  automation, screen observation, voice input, subscription OAuth, overlay
- `src-tauri/tauri.conf.json` — Tauri app configuration
- `context.md` — local handoff notes (ignored by git; not part of the project)

## Privacy and security

- API keys are stored in Windows Credential Manager, never in the renderer or SQLite.
- Subscription sign-in uses each provider's official OAuth PKCE flow in your
  browser; tokens stay in your private `%APPDATA%` folder and refresh automatically.
- Task prompts, screenshots and screen observations are sent only to the AI
  provider you select.
- Nothing is sent to AERO's authors; there is no telemetry server.

## License

MIT. See [LICENSE](LICENSE). Desktop-automation ideas were informed by
[Opensky](https://github.com/saadkamal/opensky); see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
