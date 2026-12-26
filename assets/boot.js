// Autosave is always on. Intercept Save before either editor or the browser handles it.
window.addEventListener(
  "keydown",
  (event) => {
    if (
      (event.metaKey || event.ctrlKey) &&
      !event.shiftKey &&
      !event.altKey &&
      event.key.toLowerCase() === "s"
    ) {
      event.preventDefault();
      event.stopPropagation();
    }
  },
  { capture: true },
);

window.EXCALIDRAW_ASSET_PATH = new URL("./", location.href).href;
try {
  const [widgets, { default: init }] = await Promise.all([import("./widgets.js"), import("./web.js")]);
  window.CodrWidgets = widgets;
  await init({ module_or_path: "./web_bg.wasm" });
} catch (error) {
  document.getElementById("main").textContent =
    "Could not load Codr. Check the packaged assets and reload.";
  console.error(error);
}
