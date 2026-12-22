// Injected into the main frame of every service before the page's own scripts. Reports what the
// page plays, takes commands from the small windows, and can show the video alone (picture in
// picture: the app moves the whole WebView into a small window).
(() => {
  const cfg = /*CFG*/ null; // { id, name, kind }
  const send = (m) => { try { window.ipc.postMessage(JSON.stringify(m)); } catch { /* not ready */ } };
  const attachShadow = Element.prototype.attachShadow;

  // ---- players ----------------------------------------------------------------------------

  const known = new WeakSet();
  let players = []; // what has played, newest last
  let cur = null;
  const handlers = {}; // the page's media key handlers

  const playing = (el) => !!el && !el.paused && !el.ended;

  // A film or song, not a trailer or a preview on a browse page.
  const real = (el) => {
    const path = location.pathname;
    switch (cfg.kind) {
      case "music": return true;
      case "watch": return /^\/(watch|live)\b/.test(path);
      case "live": return path.length > 1;
      case "clips": return !el.muted && el.volume > 0;
      default: return el.duration > 240 || /\/(watch|play|player)\//.test(path);
    }
  };

  const usable = (el) => el instanceof HTMLVideoElement && el.isConnected && el.videoWidth > 0;

  const pick = () => {
    const best = players.findLast((el) => playing(el) && real(el));
    if (best) cur = best;
    // Spotify's player is never part of the page, so "not connected" alone says nothing.
    else if (!cur || (cur instanceof HTMLVideoElement && cfg.kind !== "music" && !cur.isConnected)) cur = players.at(-1) || null;
    return cur;
  };

  function watch(el) {
    if (known.has(el)) return;
    known.add(el);
    el.addEventListener("playing", () => {
      players = players.filter((p) => p !== el && (p.isConnected || playing(p) || p === cur)).concat(el).slice(-8);
    });
    for (const type of ["play", "playing", "pause", "ended", "emptied", "durationchange", "volumechange", "resize"]) {
      el.addEventListener(type, report);
    }
    el.addEventListener("timeupdate", () => { if (performance.now() - reported > 900) report(); });
  }

  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    watch(this);
    return play.apply(this, arguments);
  };
  // Players started by the autoplay attribute. Media events do not bubble, but they can be captured.
  const capture = (root) => root.addEventListener("play", (e) => { if (e.target instanceof HTMLMediaElement) { watch(e.target); report(); } }, true);
  capture(document);
  Element.prototype.attachShadow = function () {
    const root = attachShadow.apply(this, arguments);
    capture(root);
    return root;
  };
  if (window.MediaSession) {
    const set = MediaSession.prototype.setActionHandler;
    MediaSession.prototype.setActionHandler = function (action, handler) {
      handlers[action] = handler;
      return set.apply(this, arguments);
    };
  }

  // ---- reports ----------------------------------------------------------------------------

  const spotifyBar = () => cfg.id === "spotify" && document.querySelector('[data-testid="playback-progressbar"] input[type="range"]');

  // Spotify's own like button in its player bar: "add-button" with aria-checked (the queue button
  // shares the test id but has no aria-checked). Found from the progress bar upwards, never inside
  // the page's main area, whose track lists have like buttons of their own.
  function spotifyLike() {
    for (let el = spotifyBar(); el && !el.querySelector("main"); el = el.parentElement) {
      const button = el.querySelector('[data-testid="add-button"][aria-checked]');
      if (button) return button;
    }
    return null;
  }

  // Spotify Connect: the music can come from another device, a phone for example. Then the player in
  // this page is silent, sends no events and keeps the old song, and only Spotify's own player bar
  // tells what plays. Its buttons also reach that device.
  const silent = () => cfg.id === "spotify" && !playing(cur);
  const inBar = (selector) => document.querySelector('[data-testid="now-playing-bar"]')?.querySelector(selector);
  const barButton = (name) => (silent() ? inBar(`[data-testid="control-button-${name}"]:not(:disabled)`) : null);
  const press = (name) => {
    const button = barButton(name);
    if (!button) return false;
    button.click();
    setTimeout(report, 400);
    return true;
  };

  // Its button shows two bars while something plays, else one triangle. The label is translated.
  const elsewhere = () => (barButton("playpause")?.querySelector("svg path")?.getAttribute("d")?.match(/m/gi) || []).length > 1;

  function barSong() {
    const text = (selector) => inBar(selector)?.textContent.trim();
    const title = silent() && text('[data-testid="context-item-link"], [data-testid="context-item-info-title"]');
    if (!title) return null;
    const src = inBar('[data-testid="cover-art-image"]')?.src || "";
    return {
      title,
      artist: text('[data-testid="now-playing-widget-v2-byline"], [data-testid="context-item-info-subtitles"]') || "",
      art: src.startsWith("https://") ? src.replace("ab67616d00004851", "ab67616d00001e02") : "", // 300 instead of 64 pixels
    };
  }

  // The bar is only observed while the page's own player is silent; it changes once a second at most.
  let observed = null;
  let due = 0;
  const observer = new MutationObserver(() => { due ||= setTimeout(() => { due = 0; report(); }, 150); });
  function observe() {
    const bar = silent() ? document.querySelector('[data-testid="now-playing-bar"]') : null;
    if (bar === observed) return;
    observer.disconnect();
    observed = bar;
    if (bar) observer.observe(bar, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["d", "src", "value", "max", "disabled", "aria-checked"] });
  }

  // Position and length in seconds. Live streams have no length (Twitch: 2^30).
  function times(el) {
    let d = silent() && spotifyBar() ? 0 : el.duration;
    if (!(d > 0 && d < 1e8)) d = 0;
    const bar = spotifyBar();
    if (bar && Number(bar.max) > 0) {
      if (!d) d = Number(bar.max) / 1000;
      return { t: (Number(bar.value) / Number(bar.max)) * d, d };
    }
    return { t: d ? el.currentTime : 0, d };
  }

  function cover(list) {
    const area = (a) => parseInt(a.sizes, 10) || 0;
    const src = [...(list || [])].sort((a, b) => area(b) - area(a))[0]?.src || "";
    return src.startsWith("https://") ? src : "";
  }

  let reported = 0;
  let last = "";
  function report() {
    const el = pick();
    if (!el) return;
    reported = performance.now();
    observe();
    const md = navigator.mediaSession?.metadata;
    const song = barSong() || { title: md?.title || document.title, artist: md?.artist || "", art: cover(md?.artwork) };
    const { t, d } = times(el);
    const media = {
      playing: playing(el),
      elsewhere: elsewhere(),
      real: real(el),
      video: usable(el),
      ...song,
      t, d,
      aspect: usable(el) ? el.videoWidth / el.videoHeight : 0,
      prev: !!handlers.previoustrack || !!barButton("skip-back"),
      next: !!handlers.nexttrack || !!barButton("skip-forward"),
      seek: d > 0 && (!!handlers.seekto || !!spotifyBar() || cfg.id !== "netflix"),
      liked: spotifyLike() ? spotifyLike().getAttribute("aria-checked") === "true" : null,
    };
    const json = JSON.stringify(media);
    if (json !== last) send({ media });
    last = json;
    pip?.update(media.playing);
  }
  // A new page: what the previous one reported is gone.
  send({ media: {} });

  // ---- commands ---------------------------------------------------------------------------

  function setPlaying(on) {
    const el = cur;
    if (!el) return;
    const action = on ? "play" : "pause";
    const direct = () => { if (playing(el) !== on) on ? play.call(el).catch(() => {}) : el.pause(); };
    if (!handlers[action]) return direct();
    handlers[action]({ action });
    setTimeout(direct, 400); // in case the page's handler did nothing
  }

  function seek(s) {
    const bar = spotifyBar();
    if (handlers.seekto) handlers.seekto({ action: "seekto", seekTime: s });
    else if (bar) {
      const { d } = times(cur);
      // React only notices a value that was set past its own property.
      bar.step = "1";
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(bar, Math.round((s / d) * Number(bar.max)));
      for (const type of ["input", "change"]) bar.dispatchEvent(new Event(type, { bubbles: true }));
    } else if (cur && cfg.id !== "netflix") cur.currentTime = s; // Netflix stops with an error
    setTimeout(report, 200);
  }

  const commands = {
    toggle: () => press("playpause") || setPlaying(!playing(cur)),
    pause: () => setPlaying(false),
    prev: () => press("skip-back") || handlers.previoustrack?.({ action: "previoustrack" }),
    next: () => press("skip-forward") || handlers.nexttrack?.({ action: "nexttrack" }),
    seek,
    // Only adds: on a liked song Spotify's button opens a menu, which nobody would see here.
    like: () => {
      const button = spotifyLike();
      if (button?.getAttribute("aria-checked") === "false") button.click();
      setTimeout(report, 400);
    },
    pip: (on) => (on ? enter() : leave()),
  };
  window.__screenhall = (name, value) => commands[name]?.(value);

  // ---- picture in picture -----------------------------------------------------------------

  // The video and the controls go into the browser's top layer as popovers. There they cover the
  // page no matter how the player nests, clips or transforms its video, and playback goes on.
  let pip = null;
  let sheet = null;
  const CSS = `
    [data-screenhall-pip][data-screenhall-pip][data-screenhall-pip], [data-screenhall-controls][data-screenhall-controls] {
      display: block !important; position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important;
      max-width: none !important; max-height: none !important; min-width: 0 !important; min-height: 0 !important;
      margin: 0 !important; padding: 0 !important; border: 0 !important; border-radius: 0 !important; transform: none !important;
      translate: none !important; scale: none !important; filter: none !important; transition: none !important;
      opacity: 1 !important; visibility: visible !important; clip-path: none !important;
      object-fit: contain !important; object-position: center !important; background: #000 !important; overflow: hidden !important;
    }
    [data-screenhall-controls][data-screenhall-controls] { background: transparent !important; pointer-events: auto !important; }
    [data-screenhall-pip]::backdrop { background: #000 !important; }
    html:has(> [data-screenhall-controls]) { overflow: hidden !important; scrollbar-gutter: auto !important; }
    html:has(> [data-screenhall-controls]) body { overflow: hidden !important; }`;

  function enter() {
    if (pip) return;
    if (!sheet) {
      sheet = new CSSStyleSheet();
      sheet.replaceSync(CSS);
    }
    pip = controls();
    adopt(document);
    document.documentElement.append(pip.host);
    pip.update(playing(cur));
    const start = () => { if (pip) { pip.timer = setInterval(fit, 500); fit(); } };
    if (document.fullscreenElement) document.exitFullscreen().then(start, start);
    else start();
  }

  function adopt(root) {
    if (!root.adoptedStyleSheets.includes(sheet)) root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
  }

  // Runs again and again: players swap their video element, for the next episode for example.
  function fit() {
    try { place(); } catch { /* the page is between two states; the next round tries again */ }
  }

  function place() {
    if (!pip) return;
    const el = pick();
    if (pip.el && pip.el !== el) release(pip.el);
    pip.el = usable(el) ? el : null;
    if (!pip.host.isConnected) document.documentElement.append(pip.host);
    if (!pip.el) {
      if (++pip.misses > 16) send({ pip: "close" }); // nothing to show for 8 s
      return;
    }
    pip.misses = 0;
    adopt(el.getRootNode());
    el.setAttribute("data-screenhall-pip", "");
    if (el.popover !== "manual") el.popover = "manual";
    const open = el.matches(":popover-open");
    if (!open) el.showPopover();
    if (!open || !pip.host.matches(":popover-open")) {
      if (pip.host.matches(":popover-open")) pip.host.hidePopover();
      pip.host.showPopover(); // above the video
    }
  }

  function release(el) {
    el.popover = null;
    el.removeAttribute("popover");
    el.removeAttribute("data-screenhall-pip");
  }

  function leave() {
    if (!pip) return;
    clearInterval(pip.timer);
    if (pip.el) release(pip.el);
    pip.host.remove();
    pip = null;
  }

  const ICONS = {
    play: "M8 5.5v13l11-6.5z",
    pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
    open: "M4 5h16v14H4zM6 7v10h12V7zM8 9h6v5H8z",
    sound: "M4 9.5v5h3.5L12 19V5L7.5 9.5zM15 8.5a4.5 4.5 0 0 1 0 7M17.5 5.5a9 9 0 0 1 0 13",
    close: "M6 6l12 12M18 6L6 18",
  };

  // Built without innerHTML: some services forbid it (Trusted Types).
  function controls() {
    const host = document.createElement("div");
    host.setAttribute("data-screenhall-controls", "");
    host.popover = "manual";
    const root = attachShadow.call(host, { mode: "closed" });
    const css = new CSSStyleSheet();
    css.replaceSync(`
      :host { cursor: default; user-select: none; }
      .all { position: absolute; inset: 0; opacity: 0; transition: opacity .16s; background: linear-gradient(rgba(0,0,0,.55), rgba(0,0,0,.2) 40%, rgba(0,0,0,.35)); }
      .all.on, .all:focus-within { opacity: 1; }
      .top { position: absolute; top: 8px; left: 8px; right: 8px; display: flex; gap: 6px; }
      .top span { flex: 1; }
      button { width: 32px; height: 32px; padding: 0; border: 0; border-radius: 50%; display: grid; place-items: center; color: #f4f4f5; background: rgba(24,24,27,.7); cursor: pointer; transition: background .12s; }
      button:hover { background: rgba(63,63,70,.95); }
      button:active { background: rgba(82,82,91,.95); }
      button:focus-visible { outline: 2px solid #f4f4f5; outline-offset: 2px; }
      svg { width: 18px; height: 18px; fill: currentColor; fill-rule: evenodd; }
      svg.line { fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
      .play { position: absolute; left: 50%; top: 50%; width: 56px; height: 56px; margin: -28px; }
      .play svg { width: 28px; height: 28px; }
      .grip { position: absolute; right: 0; bottom: 0; width: 24px; height: 24px; cursor: nwse-resize; }
      .grip::after { content: ""; position: absolute; right: 6px; bottom: 6px; width: 8px; height: 8px; border: solid rgba(255,255,255,.7); border-width: 0 2px 2px 0; }
      @media (prefers-reduced-motion: reduce) { .all, button { transition: none; } }`);
    root.adoptedStyleSheets = [css];

    const svg = (name) => {
      const ns = "http://www.w3.org/2000/svg";
      const s = document.createElementNS(ns, "svg");
      s.setAttribute("viewBox", "0 0 24 24");
      if (name === "close" || name === "sound") s.setAttribute("class", "line");
      const p = document.createElementNS(ns, "path");
      p.setAttribute("d", ICONS[name]);
      s.append(p);
      return s;
    };
    const button = (icon, label, onclick) => {
      const b = document.createElement("button");
      b.title = label;
      b.setAttribute("aria-label", label);
      b.append(svg(icon));
      b.onclick = onclick;
      return b;
    };
    const div = (cls, ...children) => {
      const d = document.createElement("div");
      d.className = cls;
      d.append(...children);
      return d;
    };
    const tell = (what) => () => send({ pip: what });
    const toggle = button("play", "Play", () => commands.toggle());
    toggle.className = "play";
    const grip = div("grip");
    const all = div("all",
      div("top", button("open", `Back to ${cfg.name}`, tell("open")), document.createElement("span"), button("sound", "Sound only", tell("sound")), button("close", "Close and pause", tell("close"))),
      toggle, grip);
    root.append(all);

    let idle = 0;
    let down = null;
    const show = () => {
      all.classList.add("on");
      clearTimeout(idle);
      idle = setTimeout(() => all.classList.remove("on"), 2500);
    };
    all.onpointermove = (e) => {
      show();
      if (!(e.buttons & 1)) down = null;
      if (down && Math.hypot(e.clientX - down.x, e.clientY - down.y) > 4) {
        down = null;
        send({ pip: "drag" }); // Windows moves the window from here on
      }
    };
    all.onpointerleave = () => { clearTimeout(idle); all.classList.remove("on"); };
    all.onpointerdown = (e) => {
      if (e.button !== 0 || e.target.closest("button")) return;
      if (e.target === grip) send({ pip: "resize" });
      else down = { x: e.clientX, y: e.clientY };
    };
    all.ondblclick = (e) => { if (!e.target.closest("button")) send({ pip: "open" }); };
    // The page must not take these for clicks on its player.
    for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "click", "dblclick", "contextmenu", "wheel", "keydown", "keyup"]) {
      host.addEventListener(type, (e) => e.stopPropagation());
    }

    let state = null;
    const update = (on) => {
      if (on === state) return;
      state = on;
      const label = on ? "Pause" : "Play";
      toggle.title = label;
      toggle.setAttribute("aria-label", label);
      toggle.replaceChildren(svg(on ? "pause" : "play"));
    };
    return { host, update, el: null, misses: 0, timer: 0 };
  }
})();
