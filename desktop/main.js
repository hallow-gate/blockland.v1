// Blockland desktop shell. Everything heavy (rendering, physics prediction, audio, UI) runs here in the app;
// the authoritative game simulation runs on the Rust server the game connects to over WebSocket.
//
// Pinned to Electron 26 (Chromium 116): the last release that still runs on macOS 10.13 High Sierra
// (MacBook 2011) and it carries its own modern browser engine, so the game does not depend on the old system WebKit.
const { app, BrowserWindow, Menu, shell } = require('electron');
const path = require('path');

// Optional server override:  Blockland --ws=wss://my-server.example.com     or env BLOCKLAND_WS
const arg = process.argv.find(a => a.startsWith('--ws='));
const WS = (arg && arg.slice(5)) || process.env.BLOCKLAND_WS || '';

// Old GPUs (Intel HD 3000 / Radeon HD 6xxx in 2011 MacBooks) are on Chromium's GPU blocklist, which would
// silently drop the game to software rendering. WebGL itself works on them, so let it through.
app.commandLine.appendSwitch('ignore-gpu-blocklist');
app.commandLine.appendSwitch('enable-webgl');
app.commandLine.appendSwitch('disable-renderer-backgrounding');
if (process.platform === 'darwin') app.commandLine.appendSwitch('disable-features', 'Metal');   // GL backend is the safe path on pre-2012 Macs

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) app.quit();

let win;
function createWindow() {
  win = new BrowserWindow({
    width: 1280, height: 720, minWidth: 640, minHeight: 400, backgroundColor: '#000000', title: 'Blockland', show: false,
    autoHideMenuBar: true, fullscreenable: true,
    webPreferences: { contextIsolation: true, nodeIntegration: false, sandbox: true, backgroundThrottling: false, spellcheck: false },
  });
  win.once('ready-to-show', () => win.show());
  const page = path.join(__dirname, 'web', 'index.html');
  win.loadFile(page, WS ? { query: { ws: WS } } : undefined);
  // links to other sites open in the normal browser; the game pages (index <-> rift-arena) stay in the app
  win.webContents.setWindowOpenHandler(({ url }) => { if (/^https?:/.test(url)) shell.openExternal(url); return { action: 'deny' }; });
  win.webContents.on('will-navigate', (e, url) => { if (/^https?:/.test(url)) { e.preventDefault(); shell.openExternal(url); } });
  win.on('closed', () => { win = null; });
}

function buildMenu() {
  const isMac = process.platform === 'darwin';
  const tpl = [
    ...(isMac ? [{ role: 'appMenu' }] : []),
    { label: 'Game', submenu: [
      { label: 'Toggle Full Screen', accelerator: isMac ? 'Ctrl+Cmd+F' : 'F11', click: () => win && win.setFullScreen(!win.isFullScreen()) },
      { label: 'Back to Menu', accelerator: 'CmdOrCtrl+M', click: () => win && win.loadFile(path.join(__dirname, 'web', 'index.html'), WS ? { query: { ws: WS } } : undefined) },
      { label: 'Reload', accelerator: 'CmdOrCtrl+R', click: () => win && win.reload() },
      { type: 'separator' }, isMac ? { role: 'close' } : { role: 'quit' } ] },
  ];
  Menu.setApplicationMenu(Menu.buildFromTemplate(tpl));
}

app.on('second-instance', () => { if (win) { if (win.isMinimized()) win.restore(); win.focus(); } });
app.whenReady().then(() => {
  buildMenu(); createWindow();
  win.webContents.on('before-input-event', (e, input) => { if (input.type === 'keyDown' && input.key === 'F11') { win.setFullScreen(!win.isFullScreen()); e.preventDefault(); } });
  app.on('activate', () => { if (BrowserWindow.getAllWindows().length === 0) createWindow(); });
});
app.on('window-all-closed', () => { app.quit(); });
