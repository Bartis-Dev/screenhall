// Injected into the main frame of every service except YouTube, which has its tab shortcuts there:
// Ctrl+digit switches the service. F11 is handled in main.rs.
addEventListener(
  "keydown",
  (e) => {
    if (!e.ctrlKey || e.altKey || e.shiftKey || !/^[1-9]$/.test(e.key)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    window.ipc.postMessage(JSON.stringify({ key: e.key }));
  },
  true,
);
