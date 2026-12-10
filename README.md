# Daily Streaks

A health app: workout routines, diet/calorie tracking with a weight graph, and activity rings.
Each workout day it suggests a few focus combinations (e.g. Upper body, Legs + core, Full body) ranked by what
you've already trained that week; pick one to get a routine for it, and switch focus later if you change your mind. A single-page web app (`index.html`, `exercise-guides.js`, `assets/`) in a
**Tauri 2** (Rust) desktop shell. Before v1.0.7 it was an Electron app; those files are in `legacy-electron/`.

## Making changes

* **UI**: edit `index.html` / `exercise-guides.js` / `assets/` at the project root as before.
  `scripts/stage-ui.js` copies them into `.ui-build/` (which gets embedded in the exe) on every build.
  Don't edit `.ui-build/`.
* **Desktop shell** (tray, notifications, autostart, food search, updater): `src-tauri/src/main.rs`.
  `src-tauri/src/desktop-shim.js` provides `window.desktop` for the page (same API the Electron preload had).
* **Release**: double-click **Build Installer.bat** (or `npm run dist -- "what changed"`). It bumps the
  version in `src-tauri/tauri.conf.json` + `package.json`, builds, and puts
  `dist/Daily Streaks_<ver>_x64-setup.exe` + `dist/latest.json` in `dist/`. The installed app checks that
  folder every 15 s, shows a notification and offers *Update* (silent install, relaunches itself).
  First build after a clean checkout takes ~5 min (Rust); later ones are faster.
* **Dev run**: `npm start` (`tauri dev`). Or `cargo build` in `src-tauri/` and run
  `target/debug/daily-streaks.exe` with `DS_DEBUG_PORT=9222` to get the WebView2 DevTools protocol on that port.

Needs Node, Rust (rustup, stable MSVC) and the Visual Studio C++ build tools.

## Where things live (installed app)

| What | Where |
|---|---|
| App | `%LOCALAPPDATA%\Daily Streaks\Daily Streaks.exe` (per-user NSIS install) |
| Your data (localStorage) | `%LOCALAPPDATA%\com.dailystreaks.desktop\EBWebView\` |
| Shell prefs (autostart, tray tip, optional `updateDir` override) | `%APPDATA%\com.dailystreaks.desktop\desktop.json` |
| Start with Windows | `HKCU\...\CurrentVersion\Run` → `"Daily Streaks" --hidden` (on by default, tray menu / Settings toggle) |
| Backups | Settings → 💾 Data → Export backup → your Downloads folder (a notification shows the path) |

## Moving data from the old Electron app

Electron kept its data in `%APPDATA%\Daily Streaks\` (Chromium storage); WebView2 can't read it. Export a
backup in the old app (Settings → Export backup), then in the new app use **Import backup**. On a fresh
install it's right on the first setup screen ("💾 Have a backup?"). Uninstalling Electron leaves its
`%APPDATA%\Daily Streaks\` folder in place, so if you forget to export, reinstall
`legacy-electron/dist/Daily Streaks Setup 1.0.6.exe` and export then.

Uninstall the Electron app *before* installing the Tauri one: both create a "Daily Streaks" Start-menu /
desktop shortcut, and uninstalling Electron afterwards would delete the new app's shortcuts.

## Electron vs Tauri (measured 2026-11-09)

| | Electron 1.0.6 | Tauri |
|---|---|---|
| Installer | 121 MB | 7.1 MB |
| Installed | 363 MB | 9.6 MB |
| Idle RAM in tray | 211 MB private | 193 MB private |

RAM is close because most of it goes to the page renderer, and WebView2 is Chromium too.
