const { contextBridge } = require('electron');

const prefix = '--grimoria-runtime=';
const metadata = process.argv.find((argument) => argument.startsWith(prefix));
if (metadata) contextBridge.exposeInMainWorld('studioProbeRuntime', JSON.parse(metadata.slice(prefix.length)));
