// Injected into every YouTube tab (main frame), after `window.__yt = {settings}`.
// Forwards the tab shortcuts, reports in-page navigations (YouTube is a single-page app),
// and applies the default theater mode, volume and quality to every new video.
(() => {
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
  const cfg = () => window.__yt || {};

  addEventListener(
    "keydown",
    (e) => {
      if (!e.ctrlKey || e.altKey) return;
      const k = e.key.toLowerCase();
      let key = null;
      if (k === "t") key = e.shiftKey ? "reopen" : "new";
      else if (k === "w") key = "close";
      else if (e.key === "Tab") key = e.shiftKey ? "prev" : "next";
      else if (e.key >= "1" && e.key <= "9") key = "tab" + e.key;
      if (!key) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      send({ key });
    },
    true,
  );

  // YouTube reads its theater-mode cookie when the page loads.
  document.cookie = `wide=${cfg().theater ? 1 : 0}; domain=.youtube.com; path=/; max-age=31536000`;

  // YouTube quality ids, best first. The setting is the best quality wanted; if a video does
  // not offer it, the best one below it is used.
  const ORDER = ["highres", "hd2880", "hd2160", "hd1440", "hd1080", "hd720", "large", "medium", "small", "tiny"];
  const pickQuality = (available, wanted) => {
    const levels = available.filter((l) => ORDER.includes(l)).sort((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b));
    return levels.find((l) => ORDER.indexOf(l) >= ORDER.indexOf(wanted)) || levels[levels.length - 1];
  };

  // A page created on a video (a restored tab, one opened in the background) waits for play;
  // videos chosen inside the tab afterwards start as usual.
  let holdId = cfg().paused && location.pathname === "/watch" ? new URLSearchParams(location.search).get("v") : null;
  const hold = (p, id) => {
    if (id !== holdId) return;
    holdId = null;
    p.pauseVideo();
    // YouTube may still start it once its own autoplay kicks in; a press on play after this counts.
    let left = 8;
    const again = setInterval(() => {
      if (p.getPlayerState?.() === 1) p.pauseVideo();
      if (--left <= 0) clearInterval(again);
    }, 250);
    const stop = () => clearInterval(again);
    addEventListener("pointerdown", stop, { once: true, capture: true });
    addEventListener("keydown", stop, { once: true, capture: true });
  };

  // Returns true once the player was ready and the defaults are applied.
  const applyDefaults = (id) => {
    const p = document.getElementById("movie_player");
    if (!p || typeof p.getAvailableQualityLevels !== "function") return false;
    const levels = p.getAvailableQualityLevels();
    if (!levels || !levels.length) return false;
    const c = cfg();
    let q = "auto";
    if (c.quality && c.quality !== "auto") {
      q = pickQuality(levels, c.quality);
      if (q) p.setPlaybackQualityRange(q, q);
    }
    if (c.set_volume && typeof c.volume === "number") {
      p.setVolume(c.volume);
      if (c.volume > 0 && p.isMuted()) p.unMute();
    }
    hold(p, id);
    send({ applied: { wanted: c.quality, picked: q, levels, volume: p.getVolume() } });
    return true;
  };

  let applied = null;
  let timer = 0;
  const onPage = () => {
    send({ nav: location.href });
    const id = location.pathname === "/watch" ? new URLSearchParams(location.search).get("v") : null;
    if (!id || id === applied) return;
    // The player needs a moment after navigation before it lists the qualities.
    clearInterval(timer);
    let tries = 0;
    timer = setInterval(() => {
      if (applyDefaults(id) || ++tries > 60) {
        clearInterval(timer);
        applied = id;
      }
    }, 250);
  };
  addEventListener("yt-navigate-finish", onPage);
  addEventListener("popstate", () => send({ nav: location.href }));
})();
