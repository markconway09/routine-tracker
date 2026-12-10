// Builds a new version of Daily Streaks and publishes it to dist/ so the installed app offers the update.
//   node scripts/release.js "what changed"      (Build Installer.bat runs this)
// Steps: bump patch version -> tauri build (NSIS installer) -> copy to dist/ -> write dist/latest.json -> delete older installers.
const { execSync } = require('child_process');
const fs = require('fs'), path = require('path');

const root = path.join(__dirname, '..');
const confPath = path.join(root, 'src-tauri', 'tauri.conf.json');
const pkgPath = path.join(root, 'package.json');
const dist = path.join(root, 'dist');
const conf = JSON.parse(fs.readFileSync(confPath, 'utf8'));
const oldVersion = conf.version;
const notes = process.argv.slice(2).join(' ').trim();
function setVersion(v) {
  conf.version = v;
  fs.writeFileSync(confPath, JSON.stringify(conf, null, 2) + '\n');
  const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
  pkg.version = v;
  fs.writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + '\n');
}

const v = oldVersion.split('.').map(Number); v[2] = (v[2] || 0) + 1;
const version = v.join('.');
setVersion(version);
fs.mkdirSync(dist, { recursive: true });
// Tells the installed app where to look for updates (compiled into the exe).
fs.writeFileSync(path.join(root, 'src-tauri', 'update-config.json'), JSON.stringify({ updateDir: dist }, null, 2) + '\n');

try {
  console.log(`\nBuilding Daily Streaks v${version} (was v${oldVersion})...\n`);
  execSync('npx tauri build', { cwd: root, stdio: 'inherit' });
} catch (e) {
  setVersion(oldVersion); // don't skip a version number on a failed build
  console.error('\nBuild failed - version left at', oldVersion);
  process.exit(1);
}

const nsisDir = path.join(root, 'src-tauri', 'target', 'release', 'bundle', 'nsis');
const file = fs.readdirSync(nsisDir).find(f => f.endsWith('-setup.exe') && f.includes(`_${version}_`));
if (!file) { console.error('Installer not found in', nsisDir); process.exit(1); }
fs.copyFileSync(path.join(nsisDir, file), path.join(dist, file));
for (const f of fs.readdirSync(dist)) {
  if (f.endsWith('-setup.exe') && f !== file) fs.rmSync(path.join(dist, f));
}
// Written last: the running app polls this file.
fs.writeFileSync(path.join(dist, 'latest.json'),
  JSON.stringify({ version, file, notes, date: new Date().toISOString() }, null, 2) + '\n');
console.log(`\nPublished v${version} -> dist/${file}. The installed app will offer the update within ~15 seconds.`);
