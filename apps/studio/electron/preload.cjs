const { contextBridge, ipcRenderer } = require('electron');

async function call(channel, ...args) {
  const result = await ipcRenderer.invoke(channel, ...args);
  if (!result.ok) throw new Error(result.error);
  return result.value;
}

contextBridge.exposeInMainWorld('grimoriaStudio', {
  info: () => call('studio:info'),
  connect: address => call('studio:connect', address),
  cancel: () => call('studio:cancel'),
  onEdit(callback) {
    ipcRenderer.on('studio:edit', (_event, server) => callback(server));
  },
});
