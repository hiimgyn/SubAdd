// Backend bridge: Tauri globals when running in the app, the in-browser mock otherwise.
const T = window.__TAURI__;

const tauri = T && {
  invoke: (cmd, args) => T.core.invoke(cmd, args),
  listen: (name, cb) => T.event.listen(name, e => cb(e.payload)),
  onDragDrop: cb => T.webview.getCurrentWebview().onDragDropEvent(e => cb(e.payload)),
  win: T.window.getCurrentWindow(),
};

export const isMock = !T;
export const { invoke, listen, onDragDrop, win } = tauri || (await import('./mock.js'));
