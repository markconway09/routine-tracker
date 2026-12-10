// Desktop shell for Daily Streaks (Tauri 2 port of the Electron main.js): keeps the app running in
// the tray so reminders fire in the background, shows native notifications, starts with Windows,
// searches Open Food Facts and installs updates dropped into a local folder.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::DownloadEvent,
    window::Color,
    AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_opener::OpenerExt;

const SHIM: &str = include_str!("desktop-shim.js");
// Written by scripts/release.js: where to look for dist/latest.json + the installer.
const UPDATE_CONFIG: &str = include_str!("../update-config.json");
const ICON_PNG: &[u8] = include_bytes!("../../build/icon.png");
// "Packaged" = release build (Electron's app.isPackaged). Dev builds don't register autostart or self-update.
const PACKAGED: bool = !cfg!(debug_assertions);

struct Pending {
    version: String,
    file: PathBuf,
    notes: String,
}

struct TrayItems {
    update: MenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Option<Pending>>,
    announced: Mutex<Option<String>>,
    tray: Mutex<Option<TrayItems>>,
    quitting: AtomicBool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateStatus {
    current: String,
    available: Option<String>,
    notes: String,
    source: Option<String>,
    can_install: bool,
}

#[derive(Serialize)]
struct AutoStart {
    on: bool,
    available: bool,
}

/* ---------- prefs (%APPDATA%\com.dailystreaks.tauri\desktop.json) ---------- */
fn prefs_file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("desktop.json"))
}
fn read_prefs(app: &AppHandle) -> Value {
    prefs_file(app)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}
fn write_pref(app: &AppHandle, key: &str, val: Value) {
    let mut p = read_prefs(app);
    p[key] = val;
    if let Some(f) = prefs_file(app) {
        if let Some(dir) = f.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(f, p.to_string());
    }
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn quit(app: &AppHandle) {
    app.state::<Shared>().quitting.store(true, Ordering::SeqCst);
    app.exit(0);
}

/* ---------- notifications ---------- */
// Toasts from an unpackaged Win32 app need a registered AppUserModelID. Registering it under
// HKCU\Software\Classes\AppUserModelId works without a Start-menu shortcut (dev builds too) and
// gives the toast our name + icon.
#[cfg(windows)]
fn register_aumid(app: &AppHandle) {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let id = &app.config().identifier;
    let icon = app
        .path()
        .app_local_data_dir()
        .ok()
        .map(|d| d.join("notify-icon.png"));
    if let Some(icon) = &icon {
        let _ = fs::create_dir_all(icon.parent().unwrap());
        let _ = fs::write(icon, ICON_PNG);
    }
    if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!("Software\\Classes\\AppUserModelId\\{id}"))
    {
        let _ = key.set_value("DisplayName", &"Daily Streaks");
        if let Some(icon) = icon {
            let _ = key.set_value("IconUri", &icon.to_string_lossy().to_string());
        }
    }
}

fn notify_native(app: &AppHandle, title: &str, body: &str) {
    #[cfg(windows)]
    {
        use tauri_winrt_notification::Toast;
        let aumid = app.config().identifier.clone();
        let (title, body, handle) = (title.to_string(), body.to_string(), app.clone());
        // WinRT calls are blocking COM calls: keep them off the UI thread.
        std::thread::spawn(move || {
            let h = handle.clone();
            let res = Toast::new(&aumid)
                .title(&title)
                .text1(&body)
                .on_activated(move |_action| {
                    let h2 = h.clone();
                    let _ = h.run_on_main_thread(move || show_window(&h2));
                    Ok(())
                })
                .show();
            if let Err(e) = res {
                eprintln!("notification failed: {e:?}");
            }
        });
    }
}

#[tauri::command]
fn notify(app: AppHandle, title: String, body: String, tag: Option<String>) {
    let _ = tag; // Electron ignored it too (the page de-duplicates by id itself)
    notify_native(&app, &title, &body);
}

/* ---------- start with Windows ---------- */
fn get_autostart(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}
fn set_autostart(app: &AppHandle, on: bool) -> bool {
    if PACKAGED {
        let al = app.autolaunch();
        let _ = if on { al.enable() } else { al.disable() };
        write_pref(app, "autoStart", json!(on));
    }
    refresh_tray(app);
    get_autostart(app)
}
#[tauri::command]
fn autostart_get(app: AppHandle) -> AutoStart {
    AutoStart { on: get_autostart(&app), available: PACKAGED }
}
#[tauri::command]
fn autostart_set(app: AppHandle, on: bool) -> AutoStart {
    AutoStart { on: set_autostart(&app, on), available: PACKAGED }
}

/* ---------- updater ----------
   scripts/release.js drops "Daily Streaks Tauri_x.y.z_x64-setup.exe" + latest.json into the update
   folder (this project's dist, baked in at build time via update-config.json; override with
   "updateDir" in desktop.json). We poll that folder and offer the update. */
fn update_dir(app: &AppHandle) -> Option<String> {
    if let Some(d) = read_prefs(app)["updateDir"].as_str() {
        return Some(d.to_string());
    }
    serde_json::from_str::<Value>(UPDATE_CONFIG)
        .ok()?
        .get("updateDir")?
        .as_str()
        .map(String::from)
}
fn is_newer(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u64> { s.split('.').map(|x| x.trim().parse().unwrap_or(0)).collect() };
    let (x, y) = (p(a), p(b));
    for i in 0..3 {
        let (xi, yi) = (*x.get(i).unwrap_or(&0), *y.get(i).unwrap_or(&0));
        if xi != yi {
            return xi > yi;
        }
    }
    false
}
fn current_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}
fn update_status(app: &AppHandle) -> UpdateStatus {
    let p = app.state::<Shared>();
    let pending = p.pending.lock().unwrap();
    UpdateStatus {
        current: current_version(app),
        available: pending.as_ref().map(|x| x.version.clone()),
        notes: pending.as_ref().map(|x| x.notes.clone()).unwrap_or_default(),
        source: update_dir(app),
        can_install: PACKAGED,
    }
}
fn check_for_updates(app: &AppHandle) -> UpdateStatus {
    let current = current_version(app);
    let found = update_dir(app).and_then(|dir| {
        let txt = fs::read_to_string(Path::new(&dir).join("latest.json")).ok()?;
        let info: Value = serde_json::from_str(txt.trim_start_matches('\u{feff}')).ok()?;
        let version = info["version"].as_str()?.to_string();
        let name = Path::new(info["file"].as_str()?).file_name()?.to_owned();
        let file = Path::new(&dir).join(name);
        (is_newer(&version, &current) && file.exists()).then(|| Pending {
            version,
            file,
            notes: info["notes"].as_str().unwrap_or("").to_string(),
        })
    });
    let announce = {
        let state = app.state::<Shared>();
        let mut announced = state.announced.lock().unwrap();
        let v = found.as_ref().map(|p| (p.version.clone(), p.notes.clone()));
        *state.pending.lock().unwrap() = found;
        match v {
            Some((ver, notes)) if PACKAGED && announced.as_deref() != Some(ver.as_str()) => {
                *announced = Some(ver.clone());
                Some((ver, notes))
            }
            _ => None,
        }
    };
    if let Some((ver, notes)) = announce {
        let pre = if notes.is_empty() { String::new() } else { format!("{notes} — ") };
        notify_native(
            app,
            &format!("⬆️ Routine Tracker v{ver} is ready"),
            &format!("{pre}Click Update in the app or the tray menu."),
        );
    }
    let status = update_status(app);
    if let (Some(w), Ok(js)) = (app.get_webview_window("main"), serde_json::to_string(&status)) {
        let _ = w.eval(&format!("window.__dsUpdate&&window.__dsUpdate({js})"));
    }
    refresh_tray(app);
    status
}
fn install_update(app: &AppHandle) -> bool {
    if !PACKAGED {
        return false;
    }
    let file = match app.state::<Shared>().pending.lock().unwrap().as_ref() {
        Some(p) => p.file.clone(),
        None => return false,
    };
    // Tauri's NSIS installer: /S = silent, /R = relaunch the app when done. Data in WebView2's
    // profile (%LOCALAPPDATA%\com.dailystreaks.tauri) is kept.
    if std::process::Command::new(&file).args(["/S", "/R"]).spawn().is_err() {
        return false;
    }
    let h = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        quit(&h);
    });
    true
}
fn watch_updates(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        let stamp = |a: &AppHandle| -> Option<SystemTime> {
            fs::metadata(Path::new(&update_dir(a)?).join("latest.json")).ok()?.modified().ok()
        };
        let mut last_stamp = stamp(&app);
        let mut last_full = Instant::now();
        check_for_updates(&app);
        loop {
            // A cheap mtime poll instead of a file watcher; latest.json is written last by release.js.
            std::thread::sleep(Duration::from_secs(15));
            let s = stamp(&app);
            if s != last_stamp || last_full.elapsed() > Duration::from_secs(3600) {
                last_stamp = s;
                last_full = Instant::now();
                check_for_updates(&app);
            }
        }
    });
}
#[tauri::command]
fn update_status_cmd(app: AppHandle) -> UpdateStatus {
    update_status(&app)
}
#[tauri::command]
async fn update_check(app: AppHandle) -> UpdateStatus {
    check_for_updates(&app)
}
#[tauri::command]
fn update_install(app: AppHandle) -> bool {
    install_update(&app)
}

/* ---------- tray ---------- */
fn update_label(app: &AppHandle) -> String {
    match app.state::<Shared>().pending.lock().unwrap().as_ref() {
        Some(p) if PACKAGED => format!("⬆️ Update to v{}", p.version),
        _ => format!("Check for updates (v{})", current_version(app)),
    }
}
fn refresh_tray(app: &AppHandle) {
    let label = update_label(app);
    let on = get_autostart(app);
    if let Some(t) = app.state::<Shared>().tray.lock().unwrap().as_ref() {
        let _ = t.update.set_text(label);
        let _ = t.autostart.set_checked(on);
    }
}
fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Routine Tracker", true, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", update_label(app), true, None::<&str>)?;
    let autostart =
        CheckMenuItem::with_id(app, "autostart", "Start with Windows", PACKAGED, get_autostart(app), None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &update,
            &autostart,
            &PredefinedMenuItem::separator(app)?,
            &quit_item,
        ],
    )?;
    *app.state::<Shared>().tray.lock().unwrap() = Some(TrayItems { update, autostart });

    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("bundle icon"))
        .tooltip("Routine Tracker")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => show_window(app),
            "update" => {
                let has = app.state::<Shared>().pending.lock().unwrap().is_some();
                if has && PACKAGED {
                    install_update(app);
                } else {
                    let h = app.clone();
                    std::thread::spawn(move || {
                        let s = check_for_updates(&h);
                        if s.available.is_none() {
                            notify_native(&h, "Routine Tracker is up to date", &format!("You're on v{}.", s.current));
                        }
                    });
                }
            }
            "autostart" => {
                // The checkbox already toggled itself; apply its new state.
                let want = !get_autostart(app);
                set_autostart(app, want);
            }
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/* ---------- food search ----------
   Runs here, not in the page: Open Food Facts asks apps to send their own User-Agent (and CORS).
   Tries the fast search API, then the classic one. */
#[tauri::command]
async fn search_foods(app: AppHandle, q: String) -> Result<Vec<Value>, String> {
    let q: String = q.trim().chars().take(100).collect();
    let client = reqwest::Client::builder()
        .user_agent(format!("DailyStreaks/{} (personal food tracker; Windows)", current_version(&app)))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let norm = |p: &Value| {
        let brands = match &p["brands"] {
            Value::Array(a) => Value::String(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(",")),
            v => v.clone(),
        };
        json!({ "product_name": p["product_name"], "brands": brands, "nutriments": p["nutriments"] })
    };
    let get = |url: &'static str, params: Vec<(&'static str, String)>| {
        let req = client.get(url).query(&params);
        async move {
            let r = req.send().await.map_err(|e| e.to_string())?;
            if !r.status().is_success() {
                return Err(format!("HTTP {}", r.status().as_u16()));
            }
            r.json::<Value>().await.map_err(|e| e.to_string())
        }
    };
    let fields = "product_name,brands,nutriments".to_string();
    if let Ok(d) = get(
        "https://search.openfoodfacts.org/search",
        vec![("q", q.clone()), ("page_size", "24".into()), ("fields", fields.clone())],
    )
    .await
    {
        if let Some(hits) = d["hits"].as_array().filter(|h| !h.is_empty()) {
            return Ok(hits.iter().map(norm).collect());
        }
    }
    let d = get(
        "https://world.openfoodfacts.org/cgi/search.pl",
        vec![
            ("search_terms", q),
            ("search_simple", "1".into()),
            ("action", "process".into()),
            ("json", "1".into()),
            ("page_size", "24".into()),
            ("fields", fields),
        ],
    )
    .await?;
    Ok(d["products"].as_array().map(|a| a.iter().map(norm).collect()).unwrap_or_default())
}

#[tauri::command]
fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("only http(s) links".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

fn is_app_url(u: &tauri::Url) -> bool {
    // blob: = Settings → Export backup (an <a download> of a Blob)
    matches!(u.scheme(), "tauri" | "data" | "about" | "blob")
        || u.host_str() == Some("tauri.localhost")
        || (cfg!(debug_assertions) && u.host_str() == Some("localhost"))
}

// "name.json" -> "name (2).json" if it already exists, like a browser does.
fn unique_path(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or(name).to_string_lossy();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..1000)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|c| !c.exists())
        .unwrap_or(first)
}

fn create_window(app: &AppHandle, start_hidden: bool) -> tauri::Result<()> {
    // Keep timers (reminder setInterval) running at full speed while hidden in the tray — the
    // equivalent of Electron's backgroundThrottling:false. The first flag is wry's default, which
    // setting additional args would otherwise drop.
    let mut args = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
         --disable-background-timer-throttling --disable-renderer-backgrounding \
         --disable-backgrounding-occluded-windows",
    );
    if cfg!(debug_assertions) {
        if let Ok(port) = std::env::var("DS_DEBUG_PORT") {
            args.push_str(&format!(" --remote-debugging-port={port}"));
        }
    }
    let nav = app.clone();
    let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Routine Tracker")
        .inner_size(540.0, 900.0)
        .min_inner_size(380.0, 560.0)
        .background_color(Color(0x0f, 0x12, 0x19, 0xff))
        .visible(false)
        .additional_browser_args(&args)
        .initialization_script(SHIM)
        // Settings → Export backup: save straight to Downloads (WebView2 shows no download UI here).
        .on_download(|webview, ev| {
            match ev {
                DownloadEvent::Requested { destination, .. } => {
                    let name = destination
                        .file_name()
                        .map(|n| n.to_owned())
                        .unwrap_or_else(|| "daily-streaks-download".into());
                    if let Ok(dir) = webview.app_handle().path().download_dir() {
                        *destination = unique_path(&dir, &name);
                    }
                }
                DownloadEvent::Finished { path, success, .. } => {
                    let app = webview.app_handle();
                    match (success, path) {
                        (true, Some(p)) => notify_native(app, "💾 Backup saved", &p.to_string_lossy()),
                        (true, None) => notify_native(app, "💾 Backup saved", "In your Downloads folder."),
                        _ => notify_native(app, "⚠️ Export failed", "The backup file couldn't be saved."),
                    }
                }
                _ => {}
            }
            true
        })
        .on_navigation(move |url| {
            if is_app_url(url) {
                return true;
            }
            if matches!(url.scheme(), "http" | "https") {
                let _ = nav.opener().open_url(url.as_str(), None::<&str>);
            }
            false
        })
        .build()?;
    if !start_hidden {
        win.show()?;
        win.set_focus()?;
    }
    Ok(())
}

fn main() {
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    tauri::Builder::default()
        // Must be first: a second launch just shows the running copy.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_opener::init())
        .manage(Shared::default())
        .invoke_handler(tauri::generate_handler![
            notify,
            autostart_get,
            autostart_set,
            update_status_cmd,
            update_check,
            update_install,
            search_foods,
            open_external
        ])
        .setup(move |app| {
            let h = app.handle().clone();
            #[cfg(windows)]
            register_aumid(&h);
            // Start with Windows is on by default. Re-applying it on every launch keeps the startup
            // entry pointing at this copy of the exe.
            if PACKAGED {
                let on = read_prefs(&h)["autoStart"].as_bool() != Some(false);
                set_autostart(&h, on);
            }
            create_window(&h, start_hidden)?;
            create_tray(&h)?;
            watch_updates(h);
            Ok(())
        })
        .on_window_event(|window, ev| {
            // Closing hides to the tray; Quit from the tray menu really exits.
            if let WindowEvent::CloseRequested { api, .. } = ev {
                let app = window.app_handle();
                if app.state::<Shared>().quitting.load(Ordering::SeqCst) {
                    return;
                }
                api.prevent_close();
                let _ = window.hide();
                if read_prefs(app)["trayTipShown"].as_bool() != Some(true) {
                    write_pref(app, "trayTipShown", json!(true));
                    notify_native(
                        app,
                        "Routine Tracker is still running",
                        "It stays in the tray so your reminders keep working. Right-click the tray icon to quit.",
                    );
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Daily Streaks");
}
