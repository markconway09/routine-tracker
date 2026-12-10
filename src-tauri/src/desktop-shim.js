// Injected by Rust before index.html runs (initialization script). Recreates the Electron preload's
// window.desktop API on top of Tauri's invoke(), so index.html works unchanged.
(() => {
  if (window.desktop || window.top !== window) return;
  const invoke = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
  const listeners = [];
  // Rust pushes update status with webview.eval("window.__dsUpdate({...})").
  Object.defineProperty(window, '__dsUpdate', {
    value: s => listeners.forEach(cb => { try { cb(s); } catch (e) { console.error(e); } }),
  });
  window.desktop = Object.freeze({
    notify: (title, body, tag) => {
      invoke('notify', { title: String(title ?? ''), body: String(body ?? ''), tag: tag == null ? null : String(tag) })
        .catch(e => console.warn('notify failed', e));
    },
    getAutoStart: () => invoke('autostart_get'),
    setAutoStart: on => invoke('autostart_set', { on: !!on }),
    updateStatus: () => invoke('update_status_cmd'),
    checkUpdates: () => invoke('update_check'),
    installUpdate: () => invoke('update_install'),
    searchFoods: q => invoke('search_foods', { q: String(q ?? '') }),
    onUpdate: cb => { if (typeof cb === 'function') listeners.push(cb); },
  });

  // External links (YouTube exercise guides) open in the default browser, like Electron's
  // setWindowOpenHandler + shell.openExternal.
  const external = u => { try { const x = new URL(u, location.href); return /^https?:$/.test(x.protocol) && x.origin !== location.origin ? x.href : null; } catch { return null; } };
  document.addEventListener('click', e => {
    const a = e.target && e.target.closest && e.target.closest('a[href]');
    const url = a && external(a.getAttribute('href'));
    if (url) { e.preventDefault(); invoke('open_external', { url }).catch(() => {}); }
  }, true);
  const open = window.open;
  window.open = (u, ...rest) => {
    const url = u && external(String(u));
    if (url) { invoke('open_external', { url }).catch(() => {}); return null; }
    return open.call(window, u, ...rest);
  };
})();
