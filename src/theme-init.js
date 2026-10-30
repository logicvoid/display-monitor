// Runs before first paint (CSP forbids inline scripts) so the saved theme never flashes.
try {
  var saved = localStorage.getItem("rc-theme");
  if (saved === "light" || saved === "dark") {
    document.documentElement.setAttribute("data-theme", saved);
  }
} catch (e) {
  /* storage unavailable: fall back to the system theme */
}
