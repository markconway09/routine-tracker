const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('desktop', {
  notify: (title, body, tag) => ipcRenderer.send('notify', { title, body, tag }),
  getAutoStart: () => ipcRenderer.invoke('autostart:get'),
  setAutoStart: on => ipcRenderer.invoke('autostart:set', on),
  updateStatus: () => ipcRenderer.invoke('update:status'),
  checkUpdates: () => ipcRenderer.invoke('update:check'),
  installUpdate: () => ipcRenderer.invoke('update:install'),
  searchFoods: q => ipcRenderer.invoke('food:search', q),
  onUpdate: cb => ipcRenderer.on('update', (_e, s) => cb(s)),
});
