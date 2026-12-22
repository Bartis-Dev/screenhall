// The tooltip of a YouTube tab, drawn in the page next to the tab list: the list is a WebView of its
// own and cannot draw past its edge. Called with { text, y, dpr, right }, or with null to hide it.
// y: the tab's centre in the list, dpr: the list's devicePixelRatio, right: the list is at the right.
(tip) => {
  const ID = "screenhall-tip";
  document.getElementById(ID)?.remove();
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
    "overflow-wrap": "anywhere", "pointer-events": "none",
  };
  for (const [name, value] of Object.entries(style)) host.style.setProperty(name, value, "important");
  host.textContent = tip.text;
  document.documentElement.append(host);
  const height = host.getBoundingClientRect().height;
  const top = Math.max(4, Math.min(tip.y * k - height / 2, innerHeight - height - 4));
  host.style.setProperty("top", top / k + "px", "important");
}
