// The tooltip of the YouTube tab list, drawn in the page next to the tab list: the list is a WebView of its
// own and cannot draw past its edge. Called with { text, y, dpr, right, close }, or with null to hide
// it, or with false when the mouse left the list.
// y: the tab's centre in the list, dpr: the list's devicePixelRatio, right: the list is at the right,
// close: with a button that closes the tab, for the collapsed list. Such a tooltip stays while the
// mouse is on it or heads for it, as in yt_bar.html.
(tip) => {
  const ID = "screenhall-tip";
  const old = document.getElementById(ID);
  if (tip === false && old?.leave) return old.leave();
  old?.remove();
  if (!tip) return;
  const host = document.createElement("div");
  host.id = ID;
  host.setAttribute("aria-hidden", "true"); // the tab itself has the name
  // The page's zoom must change neither the size nor the place.
  const k = tip.dpr / devicePixelRatio;
  // Same look as #tip in theme.css. Set as properties, which no style of the page can override.
  const style = {
    all: "initial", position: "fixed", "z-index": "2147483647", zoom: k, "box-sizing": "border-box",
    [tip.right ? "right" : "left"]: "8px", top: "0", width: "max-content", "max-width": `min(300px, ${innerWidth / k - 16}px)`,
    padding: "7px 11px", "border-radius": "6px", background: "#27272a", color: "#f4f4f5",
    "box-shadow": "0 0 0 1px rgba(255, 255, 255, 0.16), 0 6px 18px rgba(0, 0, 0, 0.45)",
    font: '12px/1.4 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
    "overflow-wrap": "anywhere", "white-space": "pre-line", "pointer-events": "none",
  };
  for (const [name, value] of Object.entries(style)) host.style.setProperty(name, value, "important");
  host.textContent = tip.text;
  if (tip.close) closable();
  document.documentElement.append(host);
  const height = host.getBoundingClientRect().height;
  const top = Math.max(4, Math.min(tip.y * k - height / 2, innerHeight - height - 4));
  host.style.setProperty("top", top / k + "px", "important");

  function closable() {
    const set = (el, style) => { for (const [name, value] of Object.entries(style)) el.style.setProperty(name, value, "important"); };
    // from: where the mouse last was on the tooltip or headed for it. Judged once it left the list.
    let timer = 0, over = false, left = false, from = null;
    const wait = () => { clearTimeout(timer); timer = setTimeout(() => host.remove(), 100); };
    host.leave = () => { left = true; if (!over) wait(); };
    host.onpointerenter = () => { over = left = true; clearTimeout(timer); };
    host.onpointerleave = () => { over = false; wait(); };
    // Within the triangle from the last place to the tooltip's near edge.
    const heads = (p) => {
      const r = host.getBoundingClientRect(), edge = tip.right ? r.right : r.left;
      const part = (p.x - from.x) / (edge - from.x), slack = 6 * k;
      return part > 0 && (tip.right ? from.x > edge : from.x < edge)
        && p.y >= from.y + (r.top - slack - from.y) * part && p.y <= from.y + (r.bottom + slack - from.y) * part;
    };
    addEventListener("pointermove", function move(e) {
      if (!host.isConnected) return removeEventListener("pointermove", move, true);
      if (!left) return;
      const p = { x: e.clientX, y: e.clientY };
      if (over || !from) { from = p; return; }
      if (Math.hypot(p.x - from.x, p.y - from.y) < 3 * k) return; // too short to tell; the timer runs
      if (!heads(p)) return host.remove();
      from = p;
      wait();
    }, true);
    // The page below must not notice the mouse, nor take the click for one of its own.
    for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "auxclick", "dblclick", "contextmenu"])
      host.addEventListener(type, (e) => { e.preventDefault(); e.stopPropagation(); });
    set(host, { display: "flex", "align-items": "center", gap: "8px", padding: "4px 4px 4px 11px", "pointer-events": "auto", cursor: "default", "user-select": "none" });

    // Built by hand: YouTube's trusted types forbid innerHTML.
    const button = document.createElement("div");
    set(button, {
      all: "initial", flex: "none", display: "flex", "align-items": "center", "justify-content": "center",
      width: "28px", height: "28px", "border-radius": "6px", color: "#f4f4f5", cursor: "pointer",
    });
    const NS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(NS, "svg"), path = document.createElementNS(NS, "path");
    svg.setAttribute("viewBox", "0 0 24 24");
    path.setAttribute("d", "M6 6l12 12M18 6L6 18");
    set(svg, { width: "14px", height: "14px", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round" });
    svg.append(path);
    button.append(svg);
    button.onpointerenter = () => set(button, { background: "rgba(255, 255, 255, .16)" });
    button.onpointerleave = () => set(button, { background: "transparent" });
    button.onclick = () => {
      host.remove();
      window.ipc.postMessage(JSON.stringify({ key: "tip-close" }));
    };
    host.append(button);
  }
}
