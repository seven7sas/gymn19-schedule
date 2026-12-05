// Расписание 19 — загрузчик Scriptable
const CORE_URL = "https://raw.githubusercontent.com/seven7sas/gymn19-schedule/master/ios/gymn19-core.js";
const UPDATE_INTERVAL_MS = 12 * 60 * 60 * 1000;

const fm = FileManager.local();
const corePath = fm.joinPath(fm.cacheDirectory(), "gymn19_core.js");
const hasCache = fm.fileExists(corePath);
const lastMod = hasCache ? fm.modificationDate(corePath) : null;
const isStale = !lastMod || (Date.now() - lastMod.getTime() >= UPDATE_INTERVAL_MS);

let code = hasCache ? fm.readString(corePath) : null;

if (!hasCache || isStale || !config.runsInWidget) {
  try {
    const req = new Request(`${CORE_URL}?t=${Date.now()}`);
    req.timeoutInterval = 5;
    const fresh = await req.loadString();
    if (req.response && req.response.statusCode === 200 && fresh.includes("GYMN19_CORE")) {
      fm.writeString(corePath, fresh);
      code = fresh;
    }
  } catch (e) {}
}

if (!code) {
  const w = new ListWidget();
  w.setPadding(14, 14, 14, 14);
  const title = w.addText("Расписание 19");
  title.font = Font.boldSystemFont(15);
  w.addSpacer(4);
  const err = w.addText("Нет подключения к интернету для первой загрузки.");
  err.font = Font.systemFont(12);
  err.textOpacity = 0.7;
  if (config.runsInWidget) {
    Script.setWidget(w);
  } else {
    await w.presentMedium();
  }
  Script.complete();
} else {
  const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
  await new AsyncFunction(code)();
}
