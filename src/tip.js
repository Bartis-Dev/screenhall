// Tooltips for elements with data-tip, in the look of the app instead of the system's. They show
// after a short hover or on keyboard focus and stay inside the page, which for the small windows
// is the whole window. A page may show some of them elsewhere: its tipOutside(el) then returns true,
// and is called with null to hide them. tipInside() takes such a tooltip back into the page.
(() => {
  let tip = null, on = null, timer = 0;
  function show(el) {
    on = el;
    if (!window.tipOutside?.(el)) inside(el);
  }
  function inside(el) {
    tip ??= document.body.appendChild(Object.assign(document.createElement("div"), { id: "tip", role: "tooltip" }));
    tip.textContent = el.dataset.tip;
    const r = el.getBoundingClientRect(), t = tip.getBoundingClientRect();
    const x = Math.max(4, Math.min(r.left + r.width / 2 - t.width / 2, innerWidth - t.width - 4));
    let y = r.bottom + 6;
    if (y + t.height > innerHeight - 4) y = r.top - t.height - 6;
    tip.style.left = x + "px";
    tip.style.top = Math.max(4, y) + "px";
    tip.classList.add("show");
  }
  window.tipInside = () => { if (on) inside(on); };
  function hide() {
    clearTimeout(timer);
    if (on) window.tipOutside?.(null);
    on = null;
    tip?.classList.remove("show");
  }
  document.addEventListener("pointerover", (e) => {
    const el = e.target.closest?.("[data-tip]");
    if (el === on) return;
    hide();
    if (el?.dataset.tip) timer = setTimeout(() => show(el), 450);
  });
  document.addEventListener("pointerdown", hide, true);
  document.addEventListener("focusin", (e) => {
    const el = e.target.closest?.("[data-tip]");
    hide();
    if (el?.dataset.tip && el.matches(":focus-visible")) show(el);
  });
  document.addEventListener("focusout", hide);
  document.addEventListener("pointerleave", hide);
  addEventListener("blur", hide);
})();
