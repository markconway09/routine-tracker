// Desktop shell: keeps Daily Streaks running in the tray so reminders fire in the background.
const { app, BrowserWindow, Tray, Menu, Notification, ipcMain, nativeImage, shell } = require('electron');
const path = require('path');
const fs = require('fs');
const { spawn } = require('child_process');

const APP_ID = 'com.dailystreaks.app';
app.setAppUserModelId(APP_ID);

// Only one copy: launching again just shows the running one.
if (!app.requestSingleInstanceLock()) { app.quit(); return; }

const ICON = path.join(__dirname, 'build', 'icon.png');
const startHidden = process.argv.includes('--hidden');
const prefsFile = () => path.join(app.getPath('userData'), 'desktop.json');
const readPrefs = () => { try { return JSON.parse(fs.readFileSync(prefsFile(), 'utf8')); } catch { return {}; } };
const writePrefs = p => { try { fs.writeFileSync(prefsFile(), JSON.stringify(p)); } catch {} };

let win = null, tray = null, quitting = false;
const live = new Set(); // keep notifications referenced so their click handlers survive GC

function showWindow() {
  if (!win) return;
  if (win.isMinimized()) win.restore();
  win.show();
  win.focus();
}

const LOGIN_ARGS = ['--hidden'];
const getAutoStart = () => app.getLoginItemSettings({ args: LOGIN_ARGS }).openAtLogin;
function setAutoStart(on) {
  if (!app.isPackaged) return getAutoStart(); // don't register the dev electron.exe at login
  app.setLoginItemSettings({ openAtLogin: !!on, args: LOGIN_ARGS });
  const prefs = readPrefs(); prefs.autoStart = !!on; writePrefs(prefs);
  buildTrayMenu();
  return getAutoStart();
}

function createWindow() {
  win = new BrowserWindow({
    width: 540, height: 900, minWidth: 380, minHeight: 560,
    show: false, title: 'Daily Streaks', icon: ICON, autoHideMenuBar: true, backgroundColor: '#0f1219',
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, backgroundThrottling: false },
  });
  win.setMenuBarVisibility(false);
  win.loadFile('index.html');
  win.once('ready-to-show', () => { if (!startHidden) win.show(); });
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  win.webContents.on('will-navigate', (e, url) => {
    if (!url.startsWith('file:')) { e.preventDefault(); if (/^https?:/i.test(url)) shell.openExternal(url); }
  });
  // Closing hides to the tray; Quit from the tray menu really exits.
  win.on('close', e => {
    if (quitting) return;
    e.preventDefault();
    win.hide();
    const prefs = readPrefs();
    if (!prefs.trayTipShown) {
      prefs.trayTipShown = true; writePrefs(prefs);
      notify({ title: 'Daily Streaks is still running', body: 'It stays in the tray so your reminders keep working. Right-click the tray icon to quit.' });
    }
  });
}

/* ---------- updater ----------
   Build Installer.bat drops "Daily Streaks Setup x.y.z.exe" + latest.json into the update folder
   (the project's dist folder, baked in at build time via update-config.json; override with
   "updateDir" in %APPDATA%\Daily Streaks\desktop.json). We watch that folder and offer the update. */
function updateDir() {
  const p = readPrefs();
  if (p.updateDir) return p.updateDir;
  try { return JSON.parse(fs.readFileSync(path.join(__dirname, 'update-config.json'), 'utf8')).updateDir; } catch { return null; }
}
const isNewer = (a, b) => {
  const x = String(a).split('.').map(Number), y = String(b).split('.').map(Number);
  for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0);
  return false;
};
let pending = null, announced = null;
const updateStatus = () => ({
  current: app.getVersion(), available: pending ? pending.version : null,
  notes: pending ? pending.notes : '', source: updateDir(), canInstall: app.isPackaged,
});
function checkForUpdates() {
  const dir = updateDir();
  let info = null;
  if (dir) { try { info = JSON.parse(fs.readFileSync(path.join(dir, 'latest.json'), 'utf8')); } catch {} }
  const file = info && info.file ? path.join(dir, path.basename(info.file)) : null;
  pending = info && isNewer(info.version, app.getVersion()) && fs.existsSync(file)
    ? { version: info.version, file, notes: info.notes || '' } : null;
  if (pending && app.isPackaged && announced !== pending.version) {
    announced = pending.version;
    notify({ title: `⬆️ Daily Streaks v${pending.version} is ready`, body: (pending.notes ? pending.notes + ' — ' : '') + 'Click Update in the app or the tray menu.' });
  }
  if (win && !win.isDestroyed()) win.webContents.send('update', updateStatus());
  buildTrayMenu();
  return updateStatus();
}
function installUpdate() {
  if (!pending || !app.isPackaged) return false;
  // Silent NSIS install; --force-run reopens the app once it's done. Data in %APPDATA% is kept.
  spawn(pending.file, ['/S', '--force-run'], { detached: true, stdio: 'ignore' }).unref();
  quitting = true;
  setTimeout(() => app.quit(), 300);
  return true;
}
function watchUpdates() {
  setTimeout(checkForUpdates, 5000);
  setInterval(checkForUpdates, 60 * 60 * 1000);
  const dir = updateDir();
  if (!dir) return;
  let t = null;
  try {
    fs.watch(dir, (_ev, name) => {
      if (name && name !== 'latest.json') return;
      clearTimeout(t); t = setTimeout(checkForUpdates, 3000); // let the build finish writing
    });
  } catch {} // folder missing — the hourly check still runs
}

function buildTrayMenu() {
  if (!tray) return;
  tray.setContextMenu(Menu.buildFromTemplate([
    { label: 'Open Daily Streaks', click: showWindow },
    { type: 'separator' },
    pending && app.isPackaged
      ? { label: `⬆️ Update to v${pending.version}`, click: installUpdate }
      : { label: `Check for updates (v${app.getVersion()})`, click: () => {
          const s = checkForUpdates();
          if (!s.available) notify({ title: 'Daily Streaks is up to date', body: `You're on v${s.current}.` });
        } },
    { label: 'Start with Windows', type: 'checkbox', checked: getAutoStart(), enabled: app.isPackaged, click: i => setAutoStart(i.checked) },
    { type: 'separator' },
    { label: 'Quit', click: () => { quitting = true; app.quit(); } },
  ]));
}

function createTray() {
  const img = nativeImage.createFromPath(ICON).resize({ width: 16, height: 16, quality: 'best' });
  tray = new Tray(img);
  tray.setToolTip('Daily Streaks');
  tray.on('click', showWindow);
  buildTrayMenu();
}

function notify({ title, body, tag }) {
  if (!Notification.isSupported()) return;
  const n = new Notification({ title: String(title || ''), body: String(body || ''), icon: ICON });
  live.add(n);
  n.on('click', () => { showWindow(); live.delete(n); });
  n.on('close', () => live.delete(n));
  n.show();
  setTimeout(() => live.delete(n), 10 * 60 * 1000);
}

ipcMain.on('notify', (_e, msg) => notify(msg || {}));

// Online food search runs here, not in the page: Open Food Facts blocks requests that identify as
// Electron (503), and asks apps to send their own User-Agent. Tries the fast search API, then the classic one.
async function searchFoods(q) {
  const ua = { 'User-Agent': `DailyStreaks/${app.getVersion()} (personal food tracker; Windows)` };
  const get = async (url) => {
    const r = await fetch(url, { headers: ua, signal: AbortSignal.timeout(15000) });
    if (!r.ok) throw new Error('HTTP ' + r.status);
    return r.json();
  };
  const norm = p => ({ product_name: p.product_name, brands: Array.isArray(p.brands) ? p.brands.join(',') : p.brands, nutriments: p.nutriments });
  try {
    const d = await get(`https://search.openfoodfacts.org/search?q=${encodeURIComponent(q)}&page_size=24&fields=product_name,brands,nutriments`);
    if (d.hits && d.hits.length) return d.hits.map(norm);
  } catch {}
  const d = await get(`https://world.openfoodfacts.org/cgi/search.pl?search_terms=${encodeURIComponent(q)}&search_simple=1&action=process&json=1&page_size=24&fields=product_name,brands,nutriments`);
  return (d.products || []).map(norm);
}
ipcMain.handle('food:search', (_e, q) => searchFoods(String(q || '').slice(0, 100)));
ipcMain.handle('update:status', () => updateStatus());
ipcMain.handle('update:check', () => checkForUpdates());
ipcMain.handle('update:install', () => installUpdate());
ipcMain.handle('autostart:get', () => ({ on: getAutoStart(), available: app.isPackaged }));
ipcMain.handle('autostart:set', (_e, on) => ({ on: setAutoStart(on), available: app.isPackaged }));

app.on('second-instance', showWindow);
app.on('before-quit', () => { quitting = true; });
app.on('window-all-closed', e => e.preventDefault()); // stay alive in the tray

app.whenReady().then(() => {
  // Start with Windows is on by default (toggle in tray menu or Settings). Re-applying it on every
  // launch keeps the startup entry pointing at this copy of the exe.
  if (app.isPackaged) setAutoStart(readPrefs().autoStart !== false);
  createWindow();
  createTray();
  watchUpdates();
});
