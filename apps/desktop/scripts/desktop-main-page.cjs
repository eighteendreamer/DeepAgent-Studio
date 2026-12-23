// Auxiliary WebView2 pages may be enumerated before the workbench on startup.
function desktopMainPage(browser) {
  return browser.contexts().flatMap(context => context.pages()).find(page =>
    /^(?:https?:\/\/(?:tauri\.localhost|(?:localhost|127\.0\.0\.1):1420)|tauri:\/\/localhost)\/(?:index\.html)?(?:#.*)?$/.test(page.url()),
  );
}

module.exports = { desktopMainPage };
