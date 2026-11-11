// Animations at rest: nothing animates while the window is hidden (minimized,
// in the tray, behind another virtual desktop). See "Animations at rest" in
// styles.css for the rest of the rule.

let installed = false;

/** Pauses every CSS animation while the page is hidden. Safe to call twice. */
export function pauseAnimationsWhenHidden() {
  if (installed) return;
  installed = true;
  const sync = () => document.documentElement.classList.toggle("window-hidden", document.hidden);
  document.addEventListener("visibilitychange", sync);
  sync();
}
