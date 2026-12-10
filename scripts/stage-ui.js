// Copies the web UI (index.html, exercise-guides.js, assets/) into .ui-build/, which Tauri embeds in the exe.
// Run automatically by `tauri build` / `tauri dev` (beforeBuildCommand). Edit the files at the project root, not here.
const fs = require('fs'), path = require('path');
const root = path.join(__dirname, '..');
const out = path.join(root, '.ui-build');
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out);
for (const f of ['index.html', 'exercise-guides.js', 'assets']) {
  fs.cpSync(path.join(root, f), path.join(out, f), { recursive: true });
}
console.log('UI staged in .ui-build/');
