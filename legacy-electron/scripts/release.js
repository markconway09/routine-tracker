// Builds a new version of Daily Streaks and publishes it to dist/ so the installed app offers the update.
//   node scripts/release.js "what changed"      (Build Installer.bat runs this)
// Steps: bump patch version -> build installer -> write dist/latest.json -> delete older installers.
const { execSync } = require('child_process');
const fs = require('fs'), path = require('path');

const root = path.join(__dirname, '..');
const pkgPath = path.join(root, 'package.json');
const dist = path.join(root, 'dist');
const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
const oldVersion = pkg.version;
const notes = process.argv.slice(2).join(' ').trim();

const v = oldVersion.split('.').map(Number); v[2] = (v[2] || 0) + 1;
pkg.version = v.join('.');
fs.writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + '\n');
// Tells the installed app where to look for updates.
fs.writeFileSync(path.join(root, 'update-config.json'), JSON.stringify({ updateDir: dist }, null, 2) + '\n');

try {
  console.log(`\nBuilding Daily Streaks v${pkg.version} (was v${oldVersion})...\n`);
  execSync('node scripts/make-icon.js', { cwd: root, stdio: 'inherit' });
  execSync('npx electron-builder --win nsis', { cwd: root, stdio: 'inherit' });
} catch (e) {
  pkg.version = oldVersion; // don't skip a version number on a failed build
  fs.writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + '\n');
  console.error('\nBuild failed - version left at', oldVersion);
  process.exit(1);
}

const file = `Daily Streaks Setup ${pkg.version}.exe`;
if (!fs.existsSync(path.join(dist, file))) { console.error('Installer not found:', file); process.exit(1); }
for (const f of fs.readdirSync(dist)) {
  if (/^Daily Streaks Setup .+\.exe(\.blockmap)?$/.test(f) && !f.startsWith(file)) fs.rmSync(path.join(dist, f));
}
// Written last: the running app watches for this file.
fs.writeFileSync(path.join(dist, 'latest.json'),
  JSON.stringify({ version: pkg.version, file, notes, date: new Date().toISOString() }, null, 2) + '\n');
console.log(`\nPublished v${pkg.version}. The installed app will offer the update within a few seconds.`);
