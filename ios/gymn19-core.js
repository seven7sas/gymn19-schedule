// GYMN19_CORE
const SCRIPT_VERSION = "1.0.7";
const CORE_RAW_URL = "https://raw.githubusercontent.com/seven7sas/gymn19-schedule/master/ios/gymn19-core.js";
// ================= БАЗОВЫЕ КОНСТАНТЫ =================
const API_BASE = "https://gymn19-schedule-parser.gymn19.workers.dev";
const DEFAULT_CONFIG = {
  className: "9а",           // Основной класс (виджет может переопределить через Parameter)
  notifyClassName: "",       // Пусто = как основной класс; иначе отслеживает замены указанного класса
  theme: "system",           // "system" | "light" | "dark"
  accent: "mono",            // "mono"
  autoNextDay: true,         // Переключать виджет на следующий учебный день после уроков
  notifications: true,       // Пуш при новой замене, отмене или коротком дне
  showEndTimeInWidget: true, // В виджете показывать "08:00–08:45" вместо "08:00"
  notifyDaysAhead: 3,
  clientId: "",
  lastPingDate: ""
};

const REFRESH_MINUTES = 10;
const REQUEST_TIMEOUT = 10;
const DAYS_RU = ["Воскресенье", "Понедельник", "Вторник", "Среда", "Четверг", "Пятница", "Суббота"];
const DAYS_SHORT = ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
const MONTHS_SHORT = ["янв.", "фев.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сен.", "окт.", "ноя.", "дек."];

// ================= ПАЛИТРЫ =================

const PALETTES = {
  mono: {
    name: "Графит",
    swatch: "#3F3F46",
    light: {
      bg: "#F4F4F5", card: "#FFFFFF", pill: "#E4E4E7", text: "#18181B", muted: "#71717A",
      activeBg: "#27272A", activeFg: "#FFFFFF", subBg: "#FEE2E2", subFg: "#B91C1C", cancelled: "#A1A1AA"
    },
    dark: {
      bg: "#111113", card: "#1D1D20", pill: "#2C2C31", text: "#F4F4F5", muted: "#A1A1AA",
      activeBg: "#E4E4E7", activeFg: "#18181B", subBg: "#3A1F21", subFg: "#F87171", cancelled: "#71717A"
    }
  }
};

function resolveColor(lightHex, darkHex, themeMode) {
  if (themeMode === "light") return new Color(lightHex);
  if (themeMode === "dark") return new Color(darkHex);
  return Color.dynamic(new Color(lightHex), new Color(darkHex));
}

function getWidgetTheme(cfg) {
  const pal = PALETTES[cfg.accent] || PALETTES.mono;
  const mode = cfg.theme || "system";
  const keys = ["bg", "card", "pill", "text", "muted", "activeBg", "activeFg", "subBg", "subFg", "cancelled"];
  const out = {};
  for (const k of keys) out[k] = resolveColor(pal.light[k], pal.dark[k], mode);
  return out;
}

// ================= КОНФИГ И КЭШ =================

function getConfigPath() {
  const fm = FileManager.local();
  return fm.joinPath(fm.documentsDirectory(), "gymn19_config.json");
}

function resolveNotifyClass(cfg, fallbackClass) {
  const explicit = String((cfg && cfg.notifyClassName) || "").trim();
  return explicit || String(fallbackClass || (cfg && cfg.className) || DEFAULT_CONFIG.className).trim();
}

function generateUuidV4() {
  if (typeof UUID !== "undefined" && typeof UUID.string === "function") {
    return String(UUID.string()).toLowerCase();
  }
  return "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, c => {
    const r = Math.floor(Math.random() * 16);
    const v = c === "x" ? r : (r & 0x3) | 0x8;
    return v.toString(16);
  });
}

function isValidUuidV4(val) {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(String(val || "").trim());
}

function loadConfig() {
  const saved = readJson(getConfigPath());
  const merged = { ...DEFAULT_CONFIG, ...(saved && typeof saved === "object" ? saved : {}) };
  if (!PALETTES[merged.accent]) merged.accent = DEFAULT_CONFIG.accent;
  if (!["system", "light", "dark"].includes(merged.theme)) merged.theme = DEFAULT_CONFIG.theme;
  if (!String(merged.className || "").trim()) merged.className = DEFAULT_CONFIG.className;
  merged.notifyClassName = String(merged.notifyClassName || "").trim();
  merged.lastPingDate = String(merged.lastPingDate || "").trim();
  if (!isValidUuidV4(merged.clientId)) {
    merged.clientId = generateUuidV4();
    writeJson(getConfigPath(), merged);
  } else {
    merged.clientId = String(merged.clientId).trim().toLowerCase();
  }
  return merged;
}

function notifSnapPath(clsName) {
  const fm = FileManager.local();
  return fm.joinPath(fm.documentsDirectory(), `gymn19_notif_${safeKey(clsName)}.json`);
}

function resetNotifSnapshot(clsName) {
  try {
    const fm = FileManager.local();
    const docPath = notifSnapPath(clsName);
    if (fm.fileExists(docPath)) fm.remove(docPath);
    const legacyPath = cachePath(`notif_${safeKey(clsName)}`);
    if (fm.fileExists(legacyPath)) fm.remove(legacyPath);
  } catch (e) {}
}

function saveConfig(nextCfg) {
  const prev = loadConfig();
  const clean = {
    ...DEFAULT_CONFIG,
    ...nextCfg,
    className: String(nextCfg.className || DEFAULT_CONFIG.className).trim(),
    notifyClassName: String(nextCfg.notifyClassName || "").trim(),
    clientId: isValidUuidV4(nextCfg.clientId) ? String(nextCfg.clientId).trim().toLowerCase() : prev.clientId,
    lastPingDate: String(nextCfg.lastPingDate || prev.lastPingDate || "").trim()
  };

  const prevNotify = resolveNotifyClass(prev, prev.className).toLowerCase();
  const nextNotify = resolveNotifyClass(clean, clean.className).toLowerCase();
  if (prevNotify !== nextNotify) {
    resetNotifSnapshot(nextNotify);
  }

  writeJson(getConfigPath(), clean);
  return clean;
}

function safeKey(value) {
  return encodeURIComponent(String(value || "").toLowerCase().trim()).replace(/%/g, "_");
}

function cachePath(name) {
  const fm = FileManager.local();
  return fm.joinPath(fm.cacheDirectory(), `gymn19_${name}.json`);
}

function readJson(path) {
  try {
    const fm = FileManager.local();
    return fm.fileExists(path) ? JSON.parse(fm.readString(path)) : null;
  } catch (e) {
    return null;
  }
}

function writeJson(path, data) {
  try {
    FileManager.local().writeString(path, JSON.stringify(data));
  } catch (e) {}
}

function clearScheduleCache() {
  try {
    const fm = FileManager.local();
    const dir = fm.cacheDirectory();
    const files = fm.listContents(dir);
    for (const name of files) {
      if (name.startsWith("gymn19_day_") && name.endsWith(".json")) {
        fm.remove(fm.joinPath(dir, name));
      }
    }
  } catch (e) {}
}

// ================= ДАТА И ВРЕМЯ (UTC+3) =================

function mskDateFromMs(ms) {
  const d = new Date(ms + 3 * 3600 * 1000);
  const y = d.getUTCFullYear();
  const m = d.getUTCMonth() + 1;
  const day = d.getUTCDate();
  const dow = d.getUTCDay();
  const hh = d.getUTCHours();
  const mm = d.getUTCMinutes();
  return {
    dow,
    mins: hh * 60 + mm,
    clock: `${String(hh).padStart(2, "0")}:${String(mm).padStart(2, "0")}`,
    iso: `${y}-${String(m).padStart(2, "0")}-${String(day).padStart(2, "0")}`,
    dayName: DAYS_RU[dow],
    dayShort: DAYS_SHORT[dow],
    shortDate: `${day} ${MONTHS_SHORT[m - 1]}`
  };
}

function toMins(hhmm) {
  const parts = String(hhmm || "").split(":").map(Number);
  return parts.length === 2 && !Number.isNaN(parts[0]) && !Number.isNaN(parts[1])
    ? parts[0] * 60 + parts[1]
    : 0;
}

function parseTimeRange(timeStr) {
  const parts = String(timeStr || "").split(/\s*[–—-]\s*/);
  const start = parts[0] || "";
  const end = parts[1] || "";
  return {
    text: start && end ? `${start}–${end}` : String(timeStr || ""),
    start,
    startMins: toMins(start),
    endMins: toMins(end)
  };
}

// ================= API =================

function normalizeResponse(raw, fallbackClass, dateInfo) {
  const lessons = (Array.isArray(raw.lessons) ? raw.lessons : []).map(l => {
    const time = parseTimeRange(l.time);
    return {
      num: Number(l.num ?? l.number ?? 0),
      time: time.text,
      start: time.start,
      startMins: time.startMins,
      endMins: time.endMins,
      subject: String(l.subject || "").trim(),
      oldSubject: String(l.oldSubject || l.originalSubject || "").trim(),
      room: String(l.room || "").trim(),
      replaced: Boolean(l.replaced),
      cancelled: Boolean(l.cancelled),
      note: l.note ? String(l.note).trim() : "",
      teacher: l.teacher ? String(l.teacher).trim() : "",
      groups: Array.isArray(l.groups) ? l.groups.map(g => ({
        subject: String(g.subject || "").trim(),
        teacher: String(g.teacher || "").trim(),
        room: String(g.room || "").trim(),
        replaced: Boolean(g.replaced),
        cancelled: Boolean(g.cancelled),
        status: g.status ? String(g.status).trim() : ""
      })) : []
    };
  });

  const isShortDay = lessons.some(
    l => l.startMins > 0 && l.endMins > l.startMins && (l.endMins - l.startMins) <= 35
  );

  return {
    className: String(raw.className || fallbackClass).trim(),
    date: raw.date || dateInfo.iso,
    dayName: raw.dayName || dateInfo.dayName,
    releaseReason: raw.releaseReason ? String(raw.releaseReason).trim() : "",
    isShortDay,
    lessons,
    savedAt: raw.savedAt || Date.now()
  };
}

async function fetchDaySchedule(targetClass, dateInfo) {
  const file = cachePath(`day_${safeKey(targetClass)}_${dateInfo.iso}`);
  const url = `${API_BASE}/api/schedule?class=${encodeURIComponent(targetClass)}&date=${encodeURIComponent(dateInfo.iso)}`;

  try {
    const req = new Request(url);
    req.timeoutInterval = REQUEST_TIMEOUT;
    const raw = await req.loadJSON();
    const status = req.response ? req.response.statusCode : 200;

    if (status >= 400 || (raw && raw.error)) {
      return { error: (raw && raw.error) || `Ошибка сервера (${status})` };
    }

    const data = normalizeResponse({ ...raw, savedAt: Date.now() }, targetClass, dateInfo);
    writeJson(file, data);
    return { data, offline: false };
  } catch (e) {
    const cached = readJson(file);
    if (cached) {
      return { data: normalizeResponse(cached, targetClass, dateInfo), offline: true };
    }
    return { error: "Нет связи с сервером расписания" };
  }
}

// ================= ВЫБОР ЦЕЛЕВОГО ДНЯ =================

async function resolveTargetDay(targetClass, autoNextDay) {
  const nowMs = Date.now();
  const today = mskDateFromMs(nowMs);
  const todayRes = await fetchDaySchedule(targetClass, today);

  if (todayRes.error || !autoNextDay) {
    return { dateInfo: today, offset: 0, nowMins: today.mins, result: todayRes };
  }

  const active = todayRes.data.lessons.filter(l => !l.cancelled);
  const lastEnd = active.length ? active[active.length - 1].endMins : 0;
  const shouldSwitch =
    today.dow === 0 ||
    (lastEnd > 0 && today.mins >= lastEnd) ||
    (!active.length && today.mins >= 16 * 60);

  if (!shouldSwitch) {
    return { dateInfo: today, offset: 0, nowMins: today.mins, result: todayRes };
  }

  for (let d = 1; d <= 7; d++) {
    const nextDate = mskDateFromMs(nowMs + d * 86400 * 1000);
    if (nextDate.dow === 0) continue;
    const nextRes = await fetchDaySchedule(targetClass, nextDate);
    if (!nextRes.error) {
      return { dateInfo: nextDate, offset: d, nowMins: today.mins, result: nextRes };
    }
    break;
  }

  return { dateInfo: today, offset: 0, nowMins: today.mins, result: todayRes };
}

// ================= УВЕДОМЛЕНИЯ О ЗАМЕНАХ =================

function formatNotificationLine(l, dayTag, oldSubject) {
  const slot = `${dayTag}, ${l.num} ур.`;

  if (l.cancelled) {
    const subj = oldSubject || l.subject;
    const extra = l.note ? ` — ${l.note}` : "";
    return `ОТМЕНА ${subj} (${slot})${extra}`;
  }

  const roomPart = l.room ? ` (${l.room})` : "";
  const sameSubject = oldSubject && oldSubject.toLowerCase() === l.subject.toLowerCase();

  if (oldSubject && !sameSubject) {
    const notePart = l.note ? ` · ${l.note}` : "";
    return `заместо ${oldSubject} будет ${l.subject}${roomPart} (${slot})${notePart}`;
  }

  const details = [l.room, l.note].filter(Boolean).join(" · ");
  return `ЗАМЕНА ${l.subject}${details ? ` (${details})` : ""} (${slot})`;
}

async function checkAndNotifyChanges(notifyClass, cfg, prefetchedMap) {
  if (!cfg.notifications) return;

  const snapFile = notifSnapPath(notifyClass);
  const prevSnap = readJson(snapFile) || readJson(cachePath(`notif_${safeKey(notifyClass)}`));
  const nowMs = Date.now();
  const todayMsk = mskDateFromMs(nowMs);
  const inQuietHours = todayMsk.mins < (7 * 60) || todayMsk.mins > (22 * 60 + 30);

  // Outside 07:00..22:30 MSK: defer notifications for initialized classes without overwriting snapFile
  if (prevSnap && inQuietHours) return;

  const dates = [];
  if (todayMsk.dow === 0) {
    dates.push(mskDateFromMs(nowMs + 86400 * 1000));
  } else if (todayMsk.dow === 6) {
    dates.push(todayMsk);
    dates.push(mskDateFromMs(nowMs + 2 * 86400 * 1000));
  } else {
    dates.push(todayMsk);
    dates.push(mskDateFromMs(nowMs + 86400 * 1000));
  }

  const results = await Promise.all(
    dates.map(info => (prefetchedMap && prefetchedMap[info.iso]) || fetchDaySchedule(notifyClass, info))
  );

  const nextSnap = {};
  const changes = [];
  let classTitle = notifyClass.toUpperCase();

  for (let i = 0; i < dates.length; i++) {
    const info = dates[i];
    const res = results[i];
    if (!res || res.error || res.offline) continue;

    const data = res.data;
    classTitle = data.className.toUpperCase();
    const prevDay = prevSnap && prevSnap[info.iso] ? prevSnap[info.iso] : null;
    const dayTag = `${info.dayShort}, ${info.shortDate}`;
    const subMap = {};
    const baseMap = {};

    for (const l of data.lessons) {
      const numKey = String(l.num);
      const prevBase = prevDay && prevDay.base ? prevDay.base[numKey] : "";
      const baseSubject = l.oldSubject || prevBase || (!l.replaced && !l.cancelled ? l.subject : "");
      if (baseSubject) baseMap[numKey] = baseSubject;

      if (!l.replaced && !l.cancelled) continue;

      const fp = [l.subject, l.room, l.note, l.cancelled ? "1" : "0"].join("|");
      subMap[numKey] = fp;

      if (prevSnap) {
        const prevFp = prevDay && prevDay.subs ? prevDay.subs[numKey] : null;
        if (prevFp !== fp) {
          changes.push(formatNotificationLine(l, dayTag, baseSubject));
        }
      }
    }

    if (prevSnap && data.releaseReason && (!prevDay || prevDay.releaseReason !== data.releaseReason)) {
      changes.push(`ОТМЕНА ЗАНЯТИЙ (${dayTag}): ${data.releaseReason}`);
    }

    if (prevSnap && data.isShortDay && (!prevDay || !prevDay.isShortDay)) {
      changes.push(`КОРОТКИЙ ДЕНЬ (${dayTag}): уроки по 30 минут`);
    }

    nextSnap[info.iso] = {
      releaseReason: data.releaseReason,
      isShortDay: data.isShortDay,
      subs: subMap,
      base: baseMap
    };
  }

  if (!Object.keys(nextSnap).length) return;

  const latestOnDisk = readJson(snapFile);
  const prevMeta = (latestOnDisk && latestOnDisk._meta) || (prevSnap && prevSnap._meta) || {};
  const changesSig = changes.join("\n");

  if (!prevSnap) {
    nextSnap._meta = prevMeta;
    writeJson(snapFile, nextSnap);
    if (!config.runsInWidget && !inQuietHours) {
      try {
        const welcome = new Notification();
        welcome.identifier = `gymn19_welcome_${safeKey(notifyClass)}`;
        welcome.title = `ИЗМЕНЕНИЯ РАСПИСАНИЯ · ${classTitle}`;
        welcome.body = `Уведомления для ${classTitle} включены. При новой замене или отмене придёт пуш.`;
        welcome.sound = "default";
        await welcome.schedule();
      } catch (e) {}
    }
    return;
  }

  const alreadyNotifiedSame =
    changes.length > 0 &&
    prevMeta.lastNotifiedSig === changesSig &&
    (Date.now() - Number(prevMeta.lastNotifiedAt || 0)) < 10 * 60 * 1000;

  nextSnap._meta = changes.length && !alreadyNotifiedSame
    ? { lastNotifiedSig: changesSig, lastNotifiedAt: Date.now() }
    : prevMeta;
  writeJson(snapFile, nextSnap);

  if (!changes.length || alreadyNotifiedSame) return;

  try {
    const n = new Notification();
    n.identifier = `gymn19_change_${safeKey(notifyClass)}`;
    n.title = changes.length === 1
      ? `ИЗМЕНЕНИЯ РАСПИСАНИЯ · ${classTitle}`
      : `ИЗМЕНЕНИЯ РАСПИСАНИЯ (${changes.length}) · ${classTitle}`;
    n.body = changes.length === 1 ? changes[0] : changes.map(c => `• ${c}`).join("\n");
    n.sound = "default";
    await n.schedule();
  } catch (e) {}
}

// ================= ВИДЖЕТ =================

function buildErrorWidget(message, theme) {
  const w = new ListWidget();
  w.backgroundColor = theme.bg;
  w.setPadding(14, 14, 14, 14);
  const t = w.addText("Расписание 19");
  t.font = Font.boldSystemFont(14);
  t.textColor = theme.text;
  w.addSpacer(6);
  const s = w.addText(message);
  s.font = Font.systemFont(12);
  s.textColor = theme.subFg;
  w.url = URLScheme.forRunningScript();
  w.refreshAfterDate = new Date(Date.now() + REFRESH_MINUTES * 60 * 1000);
  return w;
}

function buildWidget(target, cfg) {
  const theme = getWidgetTheme(cfg);
  const { dateInfo, offset, nowMins, result } = target;
  if (result.error) return buildErrorWidget(result.error, theme);

  const { data, offline } = result;
  const family = config.widgetFamily || "large";
  const isSmall = family === "small";
  const isMedium = family === "medium";
  const isLarge = !isSmall && !isMedium;

  const w = new ListWidget();
  w.backgroundColor = theme.bg;
  w.url = URLScheme.forRunningScript();
  w.refreshAfterDate = new Date(Date.now() + REFRESH_MINUTES * 60 * 1000);
  w.setPadding(isSmall ? 10 : 12, isSmall ? 10 : 14, isSmall ? 8 : 10, isSmall ? 10 : 14);

  const header = w.addStack();
  header.layoutHorizontally();
  header.centerAlignContent();

  const classBadge = header.addStack();
  classBadge.backgroundColor = theme.activeBg;
  classBadge.cornerRadius = 7;
  classBadge.setPadding(2, 7, 2, 7);
  const clsTxt = classBadge.addText(data.className.toUpperCase());
  clsTxt.font = Font.boldSystemFont(isSmall ? 11 : 12);
  clsTxt.textColor = theme.activeFg;

  header.addSpacer(7);

  const titleTxt = header.addText(`${dateInfo.dayShort}, ${dateInfo.shortDate}`);
  titleTxt.font = Font.semiboldSystemFont(isSmall ? 11.5 : 13);
  titleTxt.textColor = theme.text;
  titleTxt.lineLimit = 1;

  header.addSpacer();

  if (!isSmall) {
    const tags = [];
    if (offset === 1) tags.push("Завтра");
    else if (offset > 1) tags.push(`+${offset}д`);
    if (data.isShortDay) tags.push("Короткий");
    if (offline) tags.push("Кэш");

    if (tags.length) {
      const tagPill = header.addStack();
      tagPill.backgroundColor = theme.pill;
      tagPill.cornerRadius = 6;
      tagPill.setPadding(2, 6, 2, 6);
      const tagTxt = tagPill.addText(tags.join(" · "));
      tagTxt.font = Font.mediumSystemFont(10);
      tagTxt.textColor = data.isShortDay ? theme.subFg : theme.muted;
    }
  }

  w.addSpacer(7);

  if (data.releaseReason) {
    const banner = w.addStack();
    banner.backgroundColor = theme.subBg;
    banner.cornerRadius = 8;
    banner.setPadding(5, 8, 5, 8);
    const bTxt = banner.addText(data.releaseReason);
    bTxt.font = Font.mediumSystemFont(isSmall ? 10 : 11);
    bTxt.textColor = theme.subFg;
    bTxt.lineLimit = 2;
    w.addSpacer(6);
  }

  if (!data.lessons.length) {
    w.addSpacer();
    const empty = w.addText("Уроков нет");
    empty.font = Font.semiboldSystemFont(13);
    empty.textColor = theme.muted;
    empty.centerAlignText();
    w.addSpacer();
    return w;
  }

  let currentIdx = -1;
  let nextIdx = -1;
  if (offset === 0) {
    currentIdx = data.lessons.findIndex(
      l => !l.cancelled && l.startMins > 0 && nowMins >= l.startMins && nowMins < l.endMins
    );
    if (currentIdx < 0) {
      nextIdx = data.lessons.findIndex(l => !l.cancelled && l.startMins > nowMins);
    }
  }

  const maxRows = isSmall ? 4 : (isMedium ? 4 : 8);
  let startIdx = 0;
  if (data.lessons.length > maxRows && offset === 0) {
    const focus = currentIdx >= 0 ? currentIdx : nextIdx;
    if (focus > 0) startIdx = Math.min(focus, data.lessons.length - maxRows);
  }
  const visible = data.lessons.slice(startIdx, startIdx + maxRows);
  const hiddenAfter = data.lessons.length - (startIdx + visible.length);

  const compact = isLarge && visible.length >= 7;
  const subjSize = isSmall ? 11 : (isMedium ? 12 : (compact ? 12 : 13));
  const subSize = isSmall ? 9.5 : 10;
  const padY = isSmall ? 4 : (compact ? 4 : 6);
  const gap = isSmall ? 4 : (compact ? 4 : 5);

  for (let i = 0; i < visible.length; i++) {
    const l = visible[i];
    const origIdx = startIdx + i;
    const isNow = offset === 0 && origIdx === currentIdx;
    const isNext = offset === 0 && origIdx === nextIdx;
    const isPast = offset === 0 && !l.cancelled && l.endMins > 0 && nowMins >= l.endMins;

    const row = w.addStack();
    row.layoutHorizontally();
    row.centerAlignContent();
    row.cornerRadius = 10;
    row.setPadding(padY, isSmall ? 6 : 8, padY, isSmall ? 6 : 8);
    row.backgroundColor = isNow ? theme.activeBg : (l.replaced || l.cancelled ? theme.subBg : theme.card);

    if (!isSmall) {
      const numBox = row.addStack();
      numBox.size = new Size(22, 22);
      numBox.cornerRadius = 7;
      numBox.centerAlignContent();
      numBox.backgroundColor = isNow ? theme.activeFg : theme.pill;
      const numTxt = numBox.addText(String(l.num));
      numTxt.font = Font.boldSystemFont(11);
      numTxt.textColor = isNow ? theme.bg : (l.replaced || l.cancelled ? theme.subFg : theme.text);
      row.addSpacer(8);
    }

    const col = row.addStack();
    col.layoutVertically();

    const title = l.cancelled ? `✕ ${l.subject}` : (l.subject || "—");
    const sTxt = col.addText(title);
    sTxt.font = Font.semiboldSystemFont(subjSize);
    sTxt.textColor = l.cancelled
      ? theme.cancelled
      : (isNow ? theme.activeFg : (isPast ? theme.muted : theme.text));
    sTxt.lineLimit = 1;
    sTxt.minimumScaleFactor = 0.8;

    const subParts = [];
    if (l.time) subParts.push(isSmall || !cfg.showEndTimeInWidget ? l.start : l.time);
    if (l.cancelled) subParts.push("Отмена");
    if (isLarge && l.note) subParts.push(l.note);
    else if (isNow && l.endMins > nowMins) subParts.push(`ещё ${l.endMins - nowMins} мин`);
    else if (isNext && l.startMins > nowMins) subParts.push(`через ${l.startMins - nowMins} мин`);

    if (subParts.length) {
      const mTxt = col.addText(subParts.join(" · "));
      mTxt.font = Font.regularSystemFont(subSize);
      mTxt.textColor = (l.replaced || l.cancelled) ? theme.subFg : theme.muted;
      mTxt.lineLimit = 1;
      mTxt.minimumScaleFactor = 0.8;
    }

    row.addSpacer();

    if (!isSmall && l.room && !l.cancelled) {
      row.addSpacer(6);
      const roomPill = row.addStack();
      roomPill.backgroundColor = theme.pill;
      roomPill.cornerRadius = 8;
      roomPill.setPadding(3, 7, 3, 7);
      const rTxt = roomPill.addText(l.room);
      rTxt.font = Font.semiboldSystemFont(11);
      rTxt.textColor = l.replaced ? theme.subFg : theme.text;
      rTxt.lineLimit = 1;
      rTxt.minimumScaleFactor = 0.75;
    }

    if (i < visible.length - 1) w.addSpacer(gap);
  }

  w.addSpacer();

  if (!isSmall) {
    const footer = w.addStack();
    footer.layoutHorizontally();
    const saved = mskDateFromMs(data.savedAt);
    const fTxt = footer.addText(`Обновлено: ${saved.clock}`);
    fTxt.font = Font.regularSystemFont(9.5);
    fTxt.textColor = theme.muted;
    footer.addSpacer();
    if (hiddenAfter > 0) {
      const moreTxt = footer.addText(`+ ещё ${hiddenAfter}`);
      moreTxt.font = Font.mediumSystemFont(9.5);
      moreTxt.textColor = theme.muted;
    }
  }

  return w;
}

// ================= ПОЛНОЭКРАННОЕ МИНИ-ПРИЛОЖЕНИЕ (WEBVIEW) =================

async function showAppUI(targetClass, cfg, initialTarget) {
  const nowMs = Date.now();
  const today = mskDateFromMs(nowMs);
  const mondayShift = today.dow === 0 ? 1 : -(today.dow - 1);

  const weekDates = Array.from({ length: 6 }, (_, i) =>
    mskDateFromMs(nowMs + (mondayShift + i) * 86400 * 1000)
  );
  const weekResults = await Promise.all(
    weekDates.map(d =>
      d.iso === initialTarget.dateInfo.iso
        ? Promise.resolve(initialTarget.result)
        : fetchDaySchedule(targetClass, d)
    )
  );

  let activeDayIdx = weekDates.findIndex(d => d.iso === initialTarget.dateInfo.iso);
  if (activeDayIdx < 0) activeDayIdx = 0;

  const initialState = {
    apiBase: API_BASE,
    config: { ...cfg, className: targetClass },
    palettes: PALETTES,
    todayIso: today.iso,
    activeDayIdx,
    weekDates,
    weekResults
  };

  const safeJson = JSON.stringify(initialState).replace(/</g, "\\u003c");

  const html = `<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">
<style>
  :root {
    --bg: #F6F3F3; --card: #FFFFFF; --pill: #EEE8E8; --text: #1C1919; --muted: #736868;
    --active-bg: #EBD9D9; --active-fg: #8C3B3E; --sub-bg: #FDECEC; --sub-fg: #B3261E;
    --cancelled: #9E9393;
  }
  * { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
  html, body {
    margin: 0; padding: 0; background: var(--bg); color: var(--text);
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif;
    min-height: 100vh;
  }
  body {
    padding: calc(env(safe-area-inset-top) + 10px) 16px calc(86px + env(safe-area-inset-bottom));
  }
  button, input { font-family: inherit; }
  .hidden { display: none !important; }

  .nav-header {
    min-height: 46px; padding: 0 56px;
    display: flex; flex-direction: column; align-items: center; justify-content: center;
    text-align: center; margin-bottom: 12px;
  }
  .title { font-size: 18px; font-weight: 700; letter-spacing: -0.25px; line-height: 1.2; white-space: nowrap; }
  .subtitle { font-size: 11.5px; color: var(--muted); margin-top: 2px; white-space: nowrap; }

  .action-bar { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 12px; }
  .class-btn {
    border: 0; background: var(--active-bg); color: var(--active-fg);
    font-weight: 700; font-size: 13.5px; padding: 8px 13px; border-radius: 12px;
    display: inline-flex; align-items: center; gap: 5px; cursor: pointer;
  }
  .refresh-btn {
    border: 0; background: var(--card); color: var(--text);
    font-weight: 600; font-size: 13px; padding: 8px 13px; border-radius: 12px;
    display: inline-flex; align-items: center; gap: 6px; cursor: pointer;
  }
  .spin-ico { display: inline-block; font-size: 14px; line-height: 1; }
  .refresh-btn.spinning .spin-ico { animation: rot 0.7s linear infinite; }
  @keyframes rot { from { transform: rotate(0deg); } to { transform: rotate(360deg); } }

  .live-bar {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    background: var(--active-bg); color: var(--active-fg);
    padding: 10px 13px; border-radius: 14px; margin-bottom: 12px;
    font-size: 13px; font-weight: 600;
  }
  .live-bar small { font-weight: 500; opacity: 0.85; white-space: nowrap; }

  .seg { display: grid; gap: 4px; background: var(--card); padding: 4px; border-radius: 14px; margin-bottom: 14px; }
  .seg-6 { grid-template-columns: repeat(6, 1fr); }
  .seg-2 { grid-template-columns: repeat(2, 1fr); }
  .seg-3 { grid-template-columns: repeat(3, 1fr); }
  .seg-8 { grid-template-columns: repeat(8, 1fr); }
  .seg-btn {
    border: 0; background: transparent; color: var(--muted);
    font-size: 13px; font-weight: 600; padding: 9px 2px; border-radius: 10px;
    cursor: pointer; transition: background 0.15s, color 0.15s;
  }
  .seg-btn.active { background: var(--active-bg); color: var(--active-fg); }
  .dot { margin-right: 2px; }

  .date-row {
    display: flex; align-items: center; justify-content: space-between;
    font-size: 13.5px; font-weight: 600; color: var(--muted); margin-bottom: 10px;
  }
  .short-pill { background: var(--sub-bg); color: var(--sub-fg); font-size: 11px; font-weight: 600; padding: 3px 8px; border-radius: 7px; }
  .banner { background: var(--sub-bg); color: var(--sub-fg); padding: 10px 12px; border-radius: 12px; font-size: 13px; font-weight: 600; margin-bottom: 10px; }
  .list { display: flex; flex-direction: column; gap: 9px; }
  .card { display: flex; flex-direction: column; gap: 8px; background: var(--card); padding: 12px 14px; border-radius: 16px; }
  .card-top { display: flex; align-items: center; gap: 12px; width: 100%; }
  .card.now { background: var(--active-bg); }
  .card.sub { background: var(--sub-bg); }
  .num {
    width: 34px; height: 34px; border-radius: 10px; flex-shrink: 0;
    background: var(--pill); color: var(--text);
    display: flex; align-items: center; justify-content: center;
    font-weight: 700; font-size: 14px; font-variant-numeric: tabular-nums;
  }
  .card.now .num { background: var(--active-fg); color: var(--bg); }
  .card.sub .num { color: var(--sub-fg); }
  .info { flex: 1; min-width: 0; }
  .subj { font-size: 15px; font-weight: 600; line-height: 1.25; }
  .card.now .subj { color: var(--active-fg); }
  .card.cancelled .subj { text-decoration: line-through; color: var(--cancelled); }
  .teacher-line { font-size: 12.5px; color: var(--muted); margin-top: 2px; }
  .time { font-size: 12.5px; color: var(--muted); margin-top: 2px; font-variant-numeric: tabular-nums; }
  .note { font-size: 12px; color: var(--sub-fg); margin-top: 4px; font-weight: 500; }
  .room-pill {
    background: var(--pill); color: var(--text); font-size: 12.5px; font-weight: 600;
    padding: 6px 10px; border-radius: 10px; max-width: 126px; text-align: center; line-height: 1.2; flex-shrink: 0;
  }
  .card.sub .room-pill { color: var(--sub-fg); }
  .cancel-pill { background: var(--sub-bg); color: var(--sub-fg); border: 1px solid var(--sub-fg); }
  .groups { display: flex; flex-direction: column; gap: 5px; width: 100%; }
  .grp-row {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    background: var(--bg); padding: 7px 10px; border-radius: 10px;
  }
  .card.now .grp-row, .card.sub .grp-row { background: rgba(128, 128, 128, 0.12); }
  .grp-info { flex: 1; min-width: 0; }
  .grp-primary { font-size: 13px; font-weight: 600; line-height: 1.25; }
  .grp-secondary { font-size: 12px; color: var(--muted); margin-top: 1px; }
  .grp-row.cancelled .grp-primary, .grp-row.cancelled .grp-secondary { text-decoration: line-through; color: var(--cancelled); }
  .grp-status { font-size: 11.5px; color: var(--sub-fg); font-weight: 600; margin-top: 2px; }
  .grp-room {
    background: var(--pill); color: var(--text); font-size: 12px; font-weight: 600;
    padding: 4px 9px; border-radius: 8px; max-width: 118px; text-align: center; line-height: 1.2; flex-shrink: 0;
  }
  .grp-room.replaced { color: var(--sub-fg); }
  .empty { text-align: center; padding: 28px 12px; color: var(--muted); font-size: 14px; }
  .empty.error { color: var(--sub-fg); }

  .search {
    width: 100%; border: 0; outline: none; background: var(--card); color: var(--text);
    padding: 11px 14px; border-radius: 13px; font-size: 15px; margin-bottom: 12px;
  }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; }
  .chip {
    border: 0; background: var(--card); color: var(--text);
    padding: 8px 12px; border-radius: 11px; font-size: 13.5px; font-weight: 600; cursor: pointer;
  }
  .chip.alt { background: var(--bg); }
  .chip.active { background: var(--active-bg); color: var(--active-fg); }
  .teacher-item {
    width: 100%; text-align: left; border: 0; background: var(--card); color: var(--text);
    padding: 12px 14px; border-radius: 13px; font-size: 14.5px; font-weight: 500;
    cursor: pointer; display: flex; align-items: center; justify-content: space-between;
  }
  .teacher-item span { color: var(--muted); font-size: 13px; }
  .where-card { background: var(--active-bg); color: var(--active-fg); padding: 12px 14px; border-radius: 15px; margin-bottom: 12px; }
  .where-label { font-size: 11px; font-weight: 700; text-transform: uppercase; opacity: 0.8; }
  .where-main { font-size: 15px; font-weight: 700; margin-top: 3px; }
  .back-btn { border: 0; background: var(--pill); color: var(--text); padding: 7px 12px; border-radius: 10px; font-size: 13px; font-weight: 600; cursor: pointer; margin-bottom: 12px; }

  .section { background: var(--card); border-radius: 16px; padding: 14px; margin-bottom: 12px; }
  .section-title { font-size: 13px; font-weight: 700; color: var(--muted); text-transform: uppercase; letter-spacing: 0.3px; margin-bottom: 10px; }
  .swatches { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; }
  .swatch-btn {
    border: 2px solid transparent; background: var(--bg); color: var(--text);
    padding: 10px 6px; border-radius: 12px; cursor: pointer;
    display: flex; flex-direction: column; align-items: center; gap: 6px; font-size: 11.5px; font-weight: 600;
  }
  .swatch-btn.active { border-color: var(--active-fg); background: var(--active-bg); color: var(--active-fg); }
  .swatch-dot { width: 22px; height: 22px; border-radius: 50%; }
  .toggle-row {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    padding: 10px 0; border-bottom: 1px solid var(--pill);
  }
  .toggle-row:last-child { border-bottom: 0; padding-bottom: 2px; }
  .toggle-row:first-of-type { padding-top: 2px; }
  .toggle-label { font-size: 14.5px; font-weight: 600; }
  .toggle-sub { font-size: 12px; color: var(--muted); margin-top: 2px; }
  .sub-setting {
    padding: 10px 0 12px 12px;
    border-left: 2px solid var(--active-bg);
    border-bottom: 1px solid var(--pill);
    margin-top: 2px;
  }
  .sub-trigger {
    width: 100%; border: 0; background: transparent; padding: 0; text-align: left;
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    color: var(--text); cursor: pointer;
  }
  .sub-badge {
    background: var(--active-bg); color: var(--active-fg);
    font-size: 12px; font-weight: 700; padding: 5px 10px; border-radius: 9px; white-space: nowrap;
  }
  .sub-picker { margin-top: 10px; }
  .switch { position: relative; width: 46px; height: 27px; flex-shrink: 0; }
  .switch input { opacity: 0; width: 0; height: 0; }
  .slider { position: absolute; inset: 0; border-radius: 999px; background: var(--pill); transition: 0.2s; cursor: pointer; }
  .slider:before {
    content: ""; position: absolute; width: 21px; height: 21px; left: 3px; top: 3px;
    border-radius: 50%; background: #fff; transition: 0.2s; box-shadow: 0 1px 3px rgba(0,0,0,0.2);
  }
  .switch input:checked + .slider { background: var(--active-fg); }
  .switch input:checked + .slider:before { transform: translateX(19px); }
  .action-btn { width: 100%; border: 0; background: var(--active-bg); color: var(--active-fg); padding: 12px; border-radius: 13px; font-size: 14px; font-weight: 700; cursor: pointer; }
  .action-btn:disabled { opacity: 0.6; cursor: default; }
  .update-banner {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    background: var(--active-bg); color: var(--active-fg);
    padding: 10px 12px; border-radius: 13px; margin-bottom: 10px;
    font-size: 13px; font-weight: 600;
  }
  .update-banner button {
    border: 0; background: var(--active-fg); color: var(--bg);
    padding: 6px 12px; border-radius: 9px; font-size: 12px; font-weight: 700; cursor: pointer; white-space: nowrap;
  }
  .hint { font-size: 12px; color: var(--muted); line-height: 1.4; margin-top: 10px; }

  .nav {
    position: fixed; left: 0; right: 0; bottom: 0;
    background: var(--card); border-top: 1px solid var(--pill);
    display: grid; grid-template-columns: repeat(3, 1fr);
    padding: 8px 12px max(10px, env(safe-area-inset-bottom)); z-index: 20;
  }
  .nav-btn {
    border: 0; background: transparent; color: var(--muted);
    display: flex; flex-direction: column; align-items: center; gap: 3px;
    font-size: 11px; font-weight: 600; padding: 4px 0; cursor: pointer;
  }
  .nav-btn .ico { font-size: 18px; line-height: 1; }
  .nav-btn.active { color: var(--active-fg); }

  .toast {
    position: fixed; left: 50%; bottom: calc(76px + env(safe-area-inset-bottom));
    transform: translateX(-50%); background: var(--text); color: var(--bg);
    padding: 8px 14px; border-radius: 999px; font-size: 12.5px; font-weight: 600;
    opacity: 0; pointer-events: none; transition: opacity 0.2s; z-index: 30; white-space: nowrap;
  }
  .toast.show { opacity: 0.95; }
</style>
</head>
<body>
  <header class="nav-header">
    <div class="title" id="screenTitle">Расписание 19</div>
    <div class="subtitle" id="screenSub">Обновлено</div>
  </header>

  <div class="action-bar" id="actionBar">
    <button class="class-btn" id="classQuickBtn">Класс 9А ▾</button>
    <button class="refresh-btn" id="refreshBtn"><span class="spin-ico">↻</span><span>Обновить</span></button>
  </div>

  <!-- Вкладка 1: УРОКИ -->
  <main id="tab-lessons">
    <div id="updateBanner" class="update-banner hidden"></div>
    <div id="liveBar" class="live-bar hidden"></div>
    <div class="seg seg-6" id="dayTabs"></div>
    <div id="dayContent"></div>
  </main>

  <!-- Вкладка 2: СПРАВОЧНИК -->
  <main id="tab-ref" class="hidden">
    <div class="seg seg-2" id="refModeTabs">
      <button class="seg-btn active" data-mode="teachers">Учителя</button>
      <button class="seg-btn" data-mode="rooms">Свободные кабинеты</button>
    </div>

    <div id="ref-teachers">
      <div id="teacherListView">
        <input class="search" id="teacherSearch" type="search" placeholder="Поиск учителя по фамилии...">
        <div class="list" id="teacherList"></div>
      </div>
      <div id="teacherDetailView" class="hidden">
        <button class="back-btn" id="teacherBackBtn">← Все учителя</button>
        <div class="date-row" id="teacherTitleRow"></div>
        <div id="teacherWhere"></div>
        <div class="seg seg-6" id="teacherDayTabs"></div>
        <div class="list" id="teacherLessons"></div>
      </div>
    </div>

    <div id="ref-rooms" class="hidden">
      <div class="date-row" id="roomsDateRow"></div>
      <div class="seg seg-8" id="roomLessonTabs"></div>
      <div id="roomsContent"></div>
    </div>
  </main>

  <!-- Вкладка 3: НАСТРОЙКИ -->
  <main id="tab-settings" class="hidden">
    <div class="section">
      <div class="section-title">Класс</div>
      <input class="search" id="classSearch" type="search" placeholder="Найти класс (например, 9а)..." style="background:var(--bg);margin-bottom:10px;">
      <div class="chips" id="classChips"></div>
    </div>

    <div class="section">
      <div class="section-title">Оформление</div>
      <div class="seg seg-3" id="themeTabs" style="background:var(--bg);">
        <button class="seg-btn" data-theme="system">Системная</button>
        <button class="seg-btn" data-theme="light">Светлая</button>
        <button class="seg-btn" data-theme="dark">Тёмная</button>
      </div>
    </div>

    <div class="section">
      <div class="section-title">Виджет и уведомления</div>
      <div class="toggle-row">
        <div>
          <div class="toggle-label">Автопереключение на завтра</div>
          <div class="toggle-sub">После последнего урока показывать следующий день</div>
        </div>
        <label class="switch"><input type="checkbox" id="optAutoNext"><span class="slider"></span></label>
      </div>
      <div class="toggle-row">
        <div>
          <div class="toggle-label">Уведомления о заменах</div>
          <div class="toggle-sub">Пуш при новой замене, отмене или коротком дне</div>
        </div>
        <label class="switch"><input type="checkbox" id="optNotif"><span class="slider"></span></label>
      </div>
      <div class="sub-setting" id="notifyClassBlock">
        <button class="sub-trigger" id="notifyClassToggle">
          <div>
            <div class="toggle-label">Класс для уведомлений</div>
            <div class="toggle-sub" id="notifyClassSub">Как в приложении</div>
          </div>
          <span class="sub-badge" id="notifyClassBadge">9А ▾</span>
        </button>
        <div class="sub-picker hidden" id="notifyClassPicker">
          <input class="search" id="notifyClassSearch" type="search" placeholder="Найти класс..." style="background:var(--bg);margin-bottom:8px;">
          <div class="chips" id="notifyClassChips"></div>
        </div>
      </div>
      <div class="toggle-row">
        <div>
          <div class="toggle-label">Конец урока в виджете</div>
          <div class="toggle-sub">Показывать 08:00–08:45 вместо 08:00</div>
        </div>
        <label class="switch"><input type="checkbox" id="optEndTime"><span class="slider"></span></label>
      </div>
    </div>

    <div class="section">
      <div class="section-title" style="margin-bottom:8px;">Обновления · Версия: v${SCRIPT_VERSION}</div>
      <div id="settingsUpdateBanner" class="update-banner hidden"></div>
      <button class="action-btn" id="checkUpdateBtn" style="margin-bottom:10px;">Проверить обновления</button>
      <button class="action-btn" id="clearCacheBtn">Сбросить кэш и обновить</button>
      <div class="hint">Настройки сохраняются автоматически. Виджет на рабочем столе обновится при следующем системном обновлении iOS.</div>
    </div>
  </main>

  <nav class="nav">
    <button class="nav-btn active" data-tab="lessons"><span class="ico">📅</span><span>Уроки</span></button>
    <button class="nav-btn" data-tab="ref"><span class="ico">🔍</span><span>Справочник</span></button>
    <button class="nav-btn" data-tab="settings"><span class="ico">⚙️</span><span>Настройки</span></button>
  </nav>

  <div class="toast" id="toast"></div>

  <script>
    var STATE = ${safeJson};
    var cfg = STATE.config;
    var activeTab = 'lessons';
    var refMode = 'teachers';
    var activeDayIdx = STATE.activeDayIdx;
    var classesCache = null;
    var teachersCache = null;
    var selectedTeacher = null;
    var teacherDayIdx = activeDayIdx;
    var selectedRoomLesson = 1;
    var notifyPickerOpen = false;
    var toastTimer = null;

    function esc(s) {
      return String(s || '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;');
    }

    function showToast(msg) {
      var el = document.getElementById('toast');
      el.textContent = msg;
      el.classList.add('show');
      clearTimeout(toastTimer);
      toastTimer = setTimeout(function() { el.classList.remove('show'); }, 1800);
    }

    function sendBridge(url) {
      var iframe = document.createElement('iframe');
      iframe.style.display = 'none';
      iframe.src = url;
      document.body.appendChild(iframe);
      setTimeout(function() { if (iframe.parentNode) iframe.parentNode.removeChild(iframe); }, 100);
    }

    function persistConfig() {
      sendBridge('gymn19://save?data=' + encodeURIComponent(JSON.stringify(cfg)) + '&t=' + Date.now());
    }

    function nowMskMins() {
      var d = new Date(Date.now() + 3 * 3600 * 1000);
      return d.getUTCHours() * 60 + d.getUTCMinutes();
    }

    function formatClock(ms) {
      var d = new Date((ms || Date.now()) + 3 * 3600 * 1000);
      return String(d.getUTCHours()).padStart(2, '0') + ':' + String(d.getUTCMinutes()).padStart(2, '0');
    }

    function toMins(hhmm) {
      var p = String(hhmm || '').split(':');
      if (p.length !== 2) return 0;
      var h = Number(p[0]), m = Number(p[1]);
      return isNaN(h) || isNaN(m) ? 0 : h * 60 + m;
    }

    function normalizeDay(raw, fallbackClass, dateInfo) {
      var list = Array.isArray(raw && raw.lessons) ? raw.lessons : [];
      var lessons = list.map(function(l) {
        var parts = String(l.time || '').split(/\\s*[–—-]\\s*/);
        var start = parts[0] || '';
        var end = parts[1] || '';
        return {
          num: Number(l.num != null ? l.num : (l.number || 0)),
          time: start && end ? (start + '–' + end) : String(l.time || ''),
          start: start,
          startMins: toMins(start),
          endMins: toMins(end),
          subject: String(l.subject || '').trim(),
          room: String(l.room || '').trim(),
          replaced: Boolean(l.replaced),
          cancelled: Boolean(l.cancelled),
          note: l.note ? String(l.note).trim() : '',
          teacher: l.teacher ? String(l.teacher).trim() : '',
          groups: Array.isArray(l.groups) ? l.groups.map(function(g) {
            return {
              subject: String(g.subject || '').trim(),
              teacher: String(g.teacher || '').trim(),
              room: String(g.room || '').trim(),
              replaced: Boolean(g.replaced),
              cancelled: Boolean(g.cancelled),
              status: g.status ? String(g.status).trim() : ''
            };
          }) : []
        };
      });
      var isShortDay = lessons.some(function(l) {
        return l.startMins > 0 && l.endMins > l.startMins && (l.endMins - l.startMins) <= 35;
      });
      return {
        className: String((raw && raw.className) || fallbackClass).trim(),
        date: (raw && raw.date) || dateInfo.iso,
        dayName: (raw && raw.dayName) || dateInfo.dayName,
        releaseReason: raw && raw.releaseReason ? String(raw.releaseReason).trim() : '',
        isShortDay: isShortDay,
        lessons: lessons,
        savedAt: Date.now()
      };
    }

    function applyTheme() {
      var pal = STATE.palettes[cfg.accent] || STATE.palettes.mono;
      var prefersDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
      var isDark = cfg.theme === 'dark' || (cfg.theme === 'system' && prefersDark);
      var c = isDark ? pal.dark : pal.light;
      var r = document.documentElement.style;
      r.setProperty('--bg', c.bg);
      r.setProperty('--card', c.card);
      r.setProperty('--pill', c.pill);
      r.setProperty('--text', c.text);
      r.setProperty('--muted', c.muted);
      r.setProperty('--active-bg', c.activeBg);
      r.setProperty('--active-fg', c.activeFg);
      r.setProperty('--sub-bg', c.subBg);
      r.setProperty('--sub-fg', c.subFg);
      r.setProperty('--cancelled', c.cancelled);
    }

    if (window.matchMedia) {
      window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', applyTheme);
    }

    function renderHeader() {
      var firstOk = STATE.weekResults.find(function(r) { return r && !r.error; });
      var clsName = cfg.className;
      document.getElementById('classQuickBtn').textContent = 'Класс ' + clsName.toUpperCase() + ' ▾';
      var titles = { lessons: 'Расписание 19', ref: 'Справочник', settings: 'Настройки' };
      document.getElementById('screenTitle').textContent = titles[activeTab];
      document.getElementById('screenSub').textContent = activeTab === 'lessons'
        ? ((firstOk && firstOk.offline ? 'Офлайн-кэш · ' : 'Обновлено: ') + formatClock(firstOk ? firstOk.data.savedAt : Date.now()))
        : ('Класс ' + clsName.toUpperCase());
      document.getElementById('actionBar').classList.toggle('hidden', activeTab === 'settings');
    }

    function renderLiveStatus() {
      var bar = document.getElementById('liveBar');
      var todayIdx = STATE.weekDates.findIndex(function(d) { return d.iso === STATE.todayIso; });
      if (todayIdx < 0 || activeDayIdx !== todayIdx) { bar.classList.add('hidden'); return; }
      var res = STATE.weekResults[todayIdx];
      if (!res || res.error || !res.data || !res.data.lessons.length) { bar.classList.add('hidden'); return; }
      var now = nowMskMins();
      var active = res.data.lessons.filter(function(l) { return !l.cancelled && l.startMins > 0; });
      var cur = active.find(function(l) { return now >= l.startMins && now < l.endMins; });
      if (cur) {
        bar.innerHTML = '<span>Идёт ' + cur.num + ' урок · ' + esc(cur.subject) + '</span><small>ещё ' + (cur.endMins - now) + ' мин</small>';
        bar.classList.remove('hidden');
        return;
      }
      var next = active.find(function(l) { return l.startMins > now; });
      if (next && (next.startMins - now) <= 90) {
        var room = next.room ? ' · ' + esc(next.room) : '';
        bar.innerHTML = '<span>Далее ' + next.num + ' урок · ' + esc(next.subject) + room + '</span><small>через ' + (next.startMins - now) + ' мин</small>';
        bar.classList.remove('hidden');
        return;
      }
      bar.classList.add('hidden');
    }

    function renderDayTabs() {
      var wrap = document.getElementById('dayTabs');
      wrap.innerHTML = STATE.weekDates.map(function(d, i) {
        var cls = 'seg-btn' + (i === activeDayIdx ? ' active' : '');
        var dot = d.iso === STATE.todayIso ? '<span class="dot">•</span>' : '';
        return '<button class="' + cls + '" data-idx="' + i + '">' + dot + esc(d.dayShort) + '</button>';
      }).join('');
      wrap.querySelectorAll('button').forEach(function(b) {
        b.onclick = function() {
          activeDayIdx = Number(b.dataset.idx);
          renderDayTabs();
          renderDayContent();
          renderLiveStatus();
        };
      });
    }

    function renderDayContent() {
      var box = document.getElementById('dayContent');
      var d = STATE.weekDates[activeDayIdx];
      var res = STATE.weekResults[activeDayIdx];
      if (!res || res.error) {
        box.innerHTML = '<div class="empty error">' + esc((res && res.error) || 'Нет данных') + '</div>';
        return;
      }
      var data = res.data;
      var isToday = d.iso === STATE.todayIso;
      var now = nowMskMins();

      var head = '<div class="date-row"><span>' + esc(d.dayName + ', ' + d.shortDate) + '</span>'
        + (data.isShortDay ? '<span class="short-pill">Короткие звонки</span>' : '') + '</div>';
      var banner = data.releaseReason ? '<div class="banner">' + esc(data.releaseReason) + '</div>' : '';

      if (!data.lessons.length) {
        box.innerHTML = head + banner + '<div class="empty">Уроков нет</div>';
        return;
      }

      var cards = data.lessons.map(function(l) {
        var isNow = isToday && !l.cancelled && l.startMins > 0 && now >= l.startMins && now < l.endMins;
        var cls = 'card' + (isNow ? ' now' : '') + (l.replaced || l.cancelled ? ' sub' : '') + (l.cancelled ? ' cancelled' : '');
        var groups = Array.isArray(l.groups) ? l.groups : [];
        var hasMultiGroups = groups.length > 1;

        var distinctSubjects = [];
        if (hasMultiGroups) {
          groups.forEach(function(g) {
            if (g.subject && distinctSubjects.indexOf(g.subject) < 0) distinctSubjects.push(g.subject);
          });
        }
        var headerSubject = hasMultiGroups && distinctSubjects.length > 0
          ? (distinctSubjects.length === 1 ? distinctSubjects[0] : distinctSubjects.join(' / '))
          : (l.subject || '—');

        var teacherHtml = (!hasMultiGroups && l.teacher)
          ? '<div class="teacher-line">' + esc(l.teacher) + '</div>'
          : '';

        var roomHtml = '';
        if (!hasMultiGroups) {
          roomHtml = l.cancelled
            ? '<div class="room-pill cancel-pill">Отмена</div>'
            : (l.room ? '<div class="room-pill">' + esc(l.room) + '</div>' : '');
        }

        var groupCarriesStatus = hasMultiGroups && groups.some(function(g) { return Boolean(g.status); });
        var noteHtml = (l.note && !groupCarriesStatus) ? '<div class="note">' + esc(l.note) + '</div>' : '';

        var groupsHtml = '';
        if (hasMultiGroups) {
          var showSubjectPerRow = distinctSubjects.length > 1;
          var rows = groups.map(function(g, idx) {
            var primary = (showSubjectPerRow && g.subject && g.teacher)
              ? g.subject
              : (g.teacher || g.subject || ('Подгруппа ' + (idx + 1)));
            var secondaryHtml = (showSubjectPerRow && g.subject && g.teacher)
              ? '<div class="grp-secondary">' + esc(g.teacher) + '</div>'
              : '';
            var stText = g.status || (g.cancelled ? 'Отмена' : '');
            var statusHtml = stText ? '<div class="grp-status">' + esc(stText) + '</div>' : '';
            var gRoomHtml = (!g.cancelled && g.room)
              ? '<div class="grp-room' + (g.replaced ? ' replaced' : '') + '">' + esc(g.room) + '</div>'
              : '';
            return '<div class="grp-row' + (g.cancelled ? ' cancelled' : '') + '">'
              + '<div class="grp-info"><div class="grp-primary">' + esc(primary) + '</div>'
              + secondaryHtml + statusHtml + '</div>' + gRoomHtml + '</div>';
          }).join('');
          groupsHtml = '<div class="groups">' + rows + '</div>';
        }

        return '<div class="' + cls + '"><div class="card-top"><div class="num">' + l.num + '</div>'
          + '<div class="info"><div class="subj">' + esc(headerSubject) + '</div>' + teacherHtml
          + '<div class="time">' + esc(l.time) + '</div>' + noteHtml + '</div>' + roomHtml + '</div>'
          + groupsHtml + '</div>';
      }).join('');

      box.innerHTML = head + banner + '<div class="list">' + cards + '</div>';
    }

    async function reloadWeek(silent) {
      var btn = document.getElementById('refreshBtn');
      btn.classList.add('spinning');
      try {
        var promises = STATE.weekDates.map(function(d) {
          var url = STATE.apiBase + '/api/schedule?class=' + encodeURIComponent(cfg.className) + '&date=' + encodeURIComponent(d.iso);
          return fetch(url).then(function(r) { return r.json().then(function(j) { return { ok: r.ok, j: j }; }); })
            .then(function(o) {
              if (!o.ok || (o.j && o.j.error)) return { error: (o.j && o.j.error) || 'Ошибка загрузки' };
              return { data: normalizeDay(o.j, cfg.className, d), offline: false };
            })
            .catch(function() { return { error: 'Нет связи с сервером' }; });
        });
        STATE.weekResults = await Promise.all(promises);
        renderHeader();
        renderDayContent();
        renderLiveStatus();
        if (!silent) showToast('Расписание обновлено');
      } finally {
        btn.classList.remove('spinning');
      }
    }

    // ---- СПРАВОЧНИК ----
    async function loadTeachers() {
      var listEl = document.getElementById('teacherList');
      if (!teachersCache) {
        listEl.innerHTML = '<div class="empty">Загрузка учителей...</div>';
        try {
          var res = await fetch(STATE.apiBase + '/api/teachers');
          var raw = await res.json();
          var arr = Array.isArray(raw) ? raw : (raw.teachers || raw.items || []);
          teachersCache = arr.map(function(x) { return typeof x === 'string' ? x : (x.name || ''); }).filter(Boolean);
        } catch (e) {
          listEl.innerHTML = '<div class="empty error">Не удалось загрузить список учителей</div>';
          return;
        }
      }
      renderTeachersList();
    }

    function renderTeachersList() {
      var q = document.getElementById('teacherSearch').value.trim().toLowerCase();
      var listEl = document.getElementById('teacherList');
      var filtered = (teachersCache || []).filter(function(t) { return !q || t.toLowerCase().indexOf(q) >= 0; });
      if (!filtered.length) { listEl.innerHTML = '<div class="empty">Никого не найдено</div>'; return; }
      listEl.innerHTML = filtered.map(function(name) {
        return '<button class="teacher-item" data-name="' + esc(name) + '">' + esc(name) + '<span>›</span></button>';
      }).join('');
      listEl.querySelectorAll('button').forEach(function(b) {
        b.onclick = function() { openTeacher(b.dataset.name); };
      });
    }

    async function openTeacher(name) {
      selectedTeacher = name;
      document.getElementById('teacherListView').classList.add('hidden');
      document.getElementById('teacherDetailView').classList.remove('hidden');
      renderTeacherDays();
      await fetchTeacherDay();
    }

    function renderTeacherDays() {
      var wrap = document.getElementById('teacherDayTabs');
      wrap.innerHTML = STATE.weekDates.map(function(d, i) {
        return '<button class="seg-btn' + (i === teacherDayIdx ? ' active' : '') + '" data-idx="' + i + '">' + esc(d.dayShort) + '</button>';
      }).join('');
      wrap.querySelectorAll('button').forEach(function(b) {
        b.onclick = function() { teacherDayIdx = Number(b.dataset.idx); renderTeacherDays(); fetchTeacherDay(); };
      });
    }

    async function fetchTeacherDay() {
      var d = STATE.weekDates[teacherDayIdx];
      document.getElementById('teacherTitleRow').innerHTML = '<span>' + esc(selectedTeacher) + '</span><span>' + esc(d.shortDate) + '</span>';
      var whereEl = document.getElementById('teacherWhere');
      var box = document.getElementById('teacherLessons');
      whereEl.innerHTML = '';
      box.innerHTML = '<div class="empty">Загрузка...</div>';

      try {
        var res = await fetch(STATE.apiBase + '/api/teacher?name=' + encodeURIComponent(selectedTeacher) + '&date=' + encodeURIComponent(d.iso));
        var raw = await res.json();
        if (!res.ok || (raw && raw.error)) { box.innerHTML = '<div class="empty error">' + esc((raw && raw.error) || 'Ошибка') + '</div>'; return; }
        var list = Array.isArray(raw.lessons) ? raw.lessons : [];
        if (!list.length) { box.innerHTML = '<div class="empty">В этот день уроков нет</div>'; return; }

        var isToday = d.iso === STATE.todayIso;
        var now = nowMskMins();
        var activeNow = null;

        box.innerHTML = list.map(function(l) {
          var parts = String(l.time || '').split(/\\s*[–—-]\\s*/);
          var sM = toMins(parts[0]), eM = toMins(parts[1]);
          var isNow = isToday && !l.cancelled && sM > 0 && now >= sM && now < eM;
          if (isNow) activeNow = l;
          var clsLabel = l.className || l['class'] || (Array.isArray(l.classes) ? l.classes.join(', ') : '');
          var title = [clsLabel ? clsLabel.toUpperCase() : '', l.subject || ''].filter(Boolean).join(' · ');
          var cardCls = 'card' + (isNow ? ' now' : '') + (l.replaced || l.cancelled ? ' sub' : '') + (l.cancelled ? ' cancelled' : '');
          var roomHtml = l.room ? '<div class="room-pill">' + esc(l.room) + '</div>' : '';
          var noteHtml = l.note ? '<div class="note">' + esc(l.note) + '</div>' : '';
          return '<div class="' + cardCls + '"><div class="num">' + esc(l.num != null ? l.num : l.number) + '</div>'
            + '<div class="info"><div class="subj">' + esc(title || 'Урок') + '</div>'
            + '<div class="time">' + esc(l.time || '') + '</div>' + noteHtml + '</div>' + roomHtml + '</div>';
        }).join('');

        if (isToday) {
          if (activeNow) {
            var cName = activeNow.className || activeNow['class'] || '';
            whereEl.innerHTML = '<div class="where-card"><div class="where-label">Где сейчас</div>'
              + '<div class="where-main">' + esc((activeNow.room ? 'Каб. ' + activeNow.room : 'На уроке')
              + (cName ? ' · ' + cName.toUpperCase() : '') + (activeNow.subject ? ' (' + activeNow.subject + ')' : '')) + '</div></div>';
          } else {
            whereEl.innerHTML = '<div class="where-card" style="background:var(--card);color:var(--muted);">'
              + '<div class="where-label">Где сейчас</div><div class="where-main">Сейчас нет урока</div></div>';
          }
        }
      } catch (e) {
        box.innerHTML = '<div class="empty error">Нет связи с сервером</div>';
      }
    }

    function renderRoomLessonTabs() {
      var wrap = document.getElementById('roomLessonTabs');
      var d = STATE.weekDates[activeDayIdx];
      document.getElementById('roomsDateRow').innerHTML = '<span>Свободные кабинеты</span><span>' + esc(d.dayShort + ', ' + d.shortDate) + '</span>';
      wrap.innerHTML = [1, 2, 3, 4, 5, 6, 7, 8].map(function(n) {
        return '<button class="seg-btn' + (n === selectedRoomLesson ? ' active' : '') + '" data-num="' + n + '">' + n + '</button>';
      }).join('');
      wrap.querySelectorAll('button').forEach(function(b) {
        b.onclick = function() { selectedRoomLesson = Number(b.dataset.num); renderRoomLessonTabs(); loadFreeRooms(); };
      });
    }

    async function loadFreeRooms() {
      var box = document.getElementById('roomsContent');
      var d = STATE.weekDates[activeDayIdx];
      box.innerHTML = '<div class="empty">Поиск кабинетов...</div>';
      try {
        var res = await fetch(STATE.apiBase + '/api/free-rooms?date=' + encodeURIComponent(d.iso) + '&lesson=' + selectedRoomLesson);
        var raw = await res.json();
        if (!res.ok || (raw && raw.error)) { box.innerHTML = '<div class="empty error">' + esc((raw && raw.error) || 'Ошибка') + '</div>'; return; }
        var rooms = Array.isArray(raw) ? raw : (raw.freeRooms || raw.rooms || raw.free || []);
        if (!rooms.length) { box.innerHTML = '<div class="empty">Нет данных по свободным кабинетам</div>'; return; }
        box.innerHTML = '<div class="chips">' + rooms.map(function(r) {
          return '<div class="chip">' + esc(typeof r === 'string' ? r : (r.room || r.name || '')) + '</div>';
        }).join('') + '</div>';
      } catch (e) {
        box.innerHTML = '<div class="empty error">Нет связи с сервером</div>';
      }
    }

    // ---- НАСТРОЙКИ ----
    async function loadClasses() {
      var box = document.getElementById('classChips');
      if (!classesCache) {
        box.innerHTML = '<div class="empty" style="padding:10px">Загрузка классов...</div>';
        try {
          var res = await fetch(STATE.apiBase + '/api/classes');
          var raw = await res.json();
          var arr = Array.isArray(raw) ? raw : (raw.classes || raw.items || []);
          classesCache = arr.map(function(x) { return typeof x === 'string' ? x : (x.name || x.className || ''); }).filter(Boolean);
        } catch (e) {
          box.innerHTML = '<div class="empty error" style="padding:10px">Не удалось загрузить список классов</div>';
          return;
        }
      }
      renderClassChips();
      renderNotifyClassChips();
    }

    function renderClassChips() {
      var q = document.getElementById('classSearch').value.trim().toLowerCase();
      var box = document.getElementById('classChips');
      var list = (classesCache || []).filter(function(c) { return !q || c.toLowerCase().indexOf(q) >= 0; });
      if (!list.length) { box.innerHTML = '<div class="empty" style="padding:10px">Класс не найден</div>'; return; }
      box.innerHTML = list.map(function(name) {
        var active = name.toLowerCase() === cfg.className.toLowerCase();
        return '<button class="chip alt' + (active ? ' active' : '') + '" data-cls="' + esc(name) + '">' + esc(name.toUpperCase()) + '</button>';
      }).join('');
      box.querySelectorAll('button').forEach(function(b) {
        b.onclick = function() {
          cfg.className = b.dataset.cls;
          persistConfig();
          document.getElementById('classSearch').value = '';
          renderClassChips();
          renderNotifyClassSection();
          switchTab('lessons');
          window.scrollTo(0, 0);
          document.getElementById('liveBar').classList.add('hidden');
          document.getElementById('dayContent').innerHTML = '<div class="empty">Загрузка расписания...</div>';
          showToast('Выбран класс ' + cfg.className.toUpperCase());
          reloadWeek(true);
        };
      });
    }

    function renderNotifyClassSection() {
      var block = document.getElementById('notifyClassBlock');
      block.classList.toggle('hidden', !cfg.notifications);
      var explicit = String(cfg.notifyClassName || '').trim();
      var effective = explicit || cfg.className;
      document.getElementById('notifyClassSub').textContent = explicit
        ? ('Отдельный класс: ' + explicit.toUpperCase())
        : ('Как в приложении (' + cfg.className.toUpperCase() + ')');
      document.getElementById('notifyClassBadge').textContent = effective.toUpperCase() + (notifyPickerOpen ? ' ▴' : ' ▾');
      document.getElementById('notifyClassPicker').classList.toggle('hidden', !notifyPickerOpen);
      if (notifyPickerOpen) renderNotifyClassChips();
    }

    function renderNotifyClassChips() {
      var box = document.getElementById('notifyClassChips');
      if (!classesCache) {
        box.innerHTML = '<div class="empty" style="padding:8px">Загрузка классов...</div>';
        return;
      }
      var q = document.getElementById('notifyClassSearch').value.trim().toLowerCase();
      var explicit = String(cfg.notifyClassName || '').trim().toLowerCase();
      var list = classesCache.filter(function(c) { return !q || c.toLowerCase().indexOf(q) >= 0; });

      var html = '';
      if (!q) {
        html += '<button class="chip alt' + (!explicit ? ' active' : '') + '" data-ncls="">Как в приложении</button>';
      }
      html += list.map(function(name) {
        var active = explicit && name.toLowerCase() === explicit;
        return '<button class="chip alt' + (active ? ' active' : '') + '" data-ncls="' + esc(name) + '">' + esc(name.toUpperCase()) + '</button>';
      }).join('');

      box.innerHTML = html || '<div class="empty" style="padding:8px">Класс не найден</div>';
      box.querySelectorAll('button').forEach(function(b) {
        b.onclick = function() {
          cfg.notifyClassName = b.dataset.ncls;
          persistConfig();
          notifyPickerOpen = false;
          document.getElementById('notifyClassSearch').value = '';
          renderNotifyClassSection();
          showToast(cfg.notifyClassName
            ? ('Уведомления для ' + cfg.notifyClassName.toUpperCase())
            : ('Уведомления: как в приложении (' + cfg.className.toUpperCase() + ')'));
        };
      });
    }

    function renderSettings() {
      document.querySelectorAll('#themeTabs button').forEach(function(b) {
        b.classList.toggle('active', b.dataset.theme === cfg.theme);
        b.onclick = function() { cfg.theme = b.dataset.theme; applyTheme(); persistConfig(); renderSettings(); };
      });

      var oAuto = document.getElementById('optAutoNext');
      var oNotif = document.getElementById('optNotif');
      var oEnd = document.getElementById('optEndTime');
      oAuto.checked = Boolean(cfg.autoNextDay);
      oNotif.checked = Boolean(cfg.notifications);
      oEnd.checked = Boolean(cfg.showEndTimeInWidget);

      oAuto.onchange = function() { cfg.autoNextDay = oAuto.checked; persistConfig(); showToast('Сохранено'); };
      oNotif.onchange = function() {
        cfg.notifications = oNotif.checked;
        if (!cfg.notifications) notifyPickerOpen = false;
        persistConfig();
        renderNotifyClassSection();
        showToast('Сохранено');
      };
      oEnd.onchange = function() { cfg.showEndTimeInWidget = oEnd.checked; persistConfig(); showToast('Сохранено'); };

      renderNotifyClassSection();
    }

    // ---- НАВИГАЦИЯ ----
    function switchTab(tab) {
      activeTab = tab;
      ['lessons', 'ref', 'settings'].forEach(function(t) {
        document.getElementById('tab-' + t).classList.toggle('hidden', t !== tab);
      });
      document.querySelectorAll('.nav-btn').forEach(function(b) {
        b.classList.toggle('active', b.dataset.tab === tab);
      });
      renderHeader();
      if (tab === 'ref') {
        if (refMode === 'teachers') loadTeachers();
        else { renderRoomLessonTabs(); loadFreeRooms(); }
      }
      if (tab === 'settings') {
        renderSettings();
        loadClasses();
      }
    }

    document.querySelectorAll('.nav-btn').forEach(function(b) {
      b.onclick = function() { switchTab(b.dataset.tab); };
    });
    document.querySelectorAll('#refModeTabs button').forEach(function(b) {
      b.onclick = function() {
        refMode = b.dataset.mode;
        document.querySelectorAll('#refModeTabs button').forEach(function(x) { x.classList.toggle('active', x.dataset.mode === refMode); });
        document.getElementById('ref-teachers').classList.toggle('hidden', refMode !== 'teachers');
        document.getElementById('ref-rooms').classList.toggle('hidden', refMode !== 'rooms');
        if (refMode === 'teachers') loadTeachers();
        else { renderRoomLessonTabs(); loadFreeRooms(); }
      };
    });

    document.getElementById('teacherSearch').oninput = renderTeachersList;
    document.getElementById('classSearch').oninput = renderClassChips;
    document.getElementById('notifyClassSearch').oninput = renderNotifyClassChips;
    document.getElementById('notifyClassToggle').onclick = function() {
      notifyPickerOpen = !notifyPickerOpen;
      renderNotifyClassSection();
      if (notifyPickerOpen && !classesCache) loadClasses();
    };
    document.getElementById('teacherBackBtn').onclick = function() {
      document.getElementById('teacherDetailView').classList.add('hidden');
      document.getElementById('teacherListView').classList.remove('hidden');
    };
    const SCRIPT_VERSION_LOCAL = ${JSON.stringify(SCRIPT_VERSION)};
    const CORE_RAW_URL_REMOTE = ${JSON.stringify(CORE_RAW_URL)};
    var availableNewVersion = null;
    var isCheckingUpdate = false;

    function compareVersions(remote, local) {
      var a = String(remote || '').replace(/^v/i, '').split('.').map(function(n) { return parseInt(n, 10) || 0; });
      var b = String(local || '').replace(/^v/i, '').split('.').map(function(n) { return parseInt(n, 10) || 0; });
      for (var i = 0; i < 3; i++) {
        var av = a[i] || 0, bv = b[i] || 0;
        if (av !== bv) return av > bv ? 1 : -1;
      }
      return 0;
    }

    function renderUpdateUI() {
      var b1 = document.getElementById('updateBanner');
      var b2 = document.getElementById('settingsUpdateBanner');
      var btn = document.getElementById('checkUpdateBtn');
      if (availableNewVersion) {
        var html = '<span>Доступно обновление v' + esc(availableNewVersion) + '</span>' +
          '<button type="button" onclick="triggerCoreInstall()">Обновить</button>';
        b1.innerHTML = html; b1.classList.remove('hidden');
        b2.innerHTML = html; b2.classList.remove('hidden');
        btn.textContent = 'Обновить до v' + availableNewVersion;
      } else {
        b1.classList.add('hidden');
        b2.classList.add('hidden');
        btn.textContent = isCheckingUpdate ? 'Проверка…' : 'Проверить обновления';
      }
      btn.disabled = isCheckingUpdate;
    }

    window.triggerCoreInstall = function() {
      var btn = document.getElementById('checkUpdateBtn');
      btn.disabled = true;
      btn.textContent = 'Загрузка обновления…';
      sendBridge('gymn19://update-core?t=' + Date.now());
    };

    window.onCoreUpdateResult = function(ok, msg) {
      var btn = document.getElementById('checkUpdateBtn');
      btn.disabled = false;
      if (ok) {
        availableNewVersion = null;
        renderUpdateUI();
        showToast(msg || 'Обновление установлено');
      } else {
        renderUpdateUI();
        showToast(msg || 'Ошибка загрузки обновления');
      }
    };

    async function checkCoreUpdate(manual) {
      if (isCheckingUpdate) return;
      if (!manual) {
        try {
          var lastCheck = parseInt(localStorage.getItem('gymn19_upd_chk') || '0', 10);
          if (Date.now() - lastCheck < 3600000) return;
        } catch (e) {}
      }
      isCheckingUpdate = true;
      if (manual) renderUpdateUI();
      try {
        var resp = await fetch(CORE_RAW_URL_REMOTE + '?t=' + Date.now(), { cache: 'no-store' });
        if (!resp.ok) throw new Error('HTTP ' + resp.status);
        var text = await resp.text();
        if (text.indexOf('GYMN19_CORE') === -1) throw new Error('Invalid core');
        var m = text.match(/const\\s+SCRIPT_VERSION\\s*=\\s*["']([^"']+)["']/);
        if (m && compareVersions(m[1], SCRIPT_VERSION_LOCAL) > 0) {
          availableNewVersion = m[1];
        } else {
          availableNewVersion = null;
          if (manual) showToast('Установлена последняя версия (v' + SCRIPT_VERSION_LOCAL + ')');
        }
        try { localStorage.setItem('gymn19_upd_chk', String(Date.now())); } catch (e) {}
      } catch (e) {
        if (manual) showToast('Не удалось проверить обновления');
      } finally {
        isCheckingUpdate = false;
        renderUpdateUI();
      }
    }

    document.getElementById('checkUpdateBtn').onclick = function() {
      if (availableNewVersion) {
        window.triggerCoreInstall();
      } else {
        checkCoreUpdate(true);
      }
    };

    document.getElementById('refreshBtn').onclick = function() {
      if (activeTab === 'lessons') reloadWeek(false);
      else if (activeTab === 'ref' && refMode === 'rooms') loadFreeRooms();
      else if (activeTab === 'ref' && selectedTeacher) fetchTeacherDay();
      else reloadWeek(false);
    };
    document.getElementById('classQuickBtn').onclick = function() { switchTab('settings'); };
    document.getElementById('clearCacheBtn').onclick = function() {
      sendBridge('gymn19://clear-cache?t=' + Date.now());
      classesCache = null;
      teachersCache = null;
      reloadWeek(false);
    };

    applyTheme();
    renderHeader();
    renderDayTabs();
    renderDayContent();
    renderLiveStatus();
    setInterval(renderLiveStatus, 20000);
    setTimeout(function() { checkCoreUpdate(false); }, 600);
  </script>
</body>
</html>`;

  const wv = new WebView();
  wv.shouldAllowRequest = req => {
    const url = String(req.url || "");
    if (url.startsWith("gymn19://save")) {
      const m = url.match(/[?&]data=([^&]+)/);
      if (m) {
        try {
          saveConfig(JSON.parse(decodeURIComponent(m[1])));
        } catch (e) {}
      }
      return false;
    }
    if (url.startsWith("gymn19://clear-cache")) {
      clearScheduleCache();
      return false;
    }
    if (url.startsWith("gymn19://update-core")) {
      (async () => {
        try {
          const r = new Request(`${CORE_RAW_URL}?t=${Date.now()}`);
          r.timeoutInterval = 10;
          const fresh = await r.loadString();
          if (r.response && r.response.statusCode === 200 && fresh.includes("GYMN19_CORE")) {
            const fm = FileManager.local();
            const corePath = fm.joinPath(fm.cacheDirectory(), "gymn19_core.js");
            fm.writeString(corePath, fresh);
            await wv.evaluateJavaScript("window.onCoreUpdateResult(true, 'Обновление загружено')");
            const a = new Alert();
            a.title = "Обновление установлено";
            a.message = "Перезапустите скрипт, чтобы применить новую версию.";
            a.addAction("Перезапустить сейчас");
            a.addCancelAction("Позже");
            const idx = await a.presentAlert();
            if (idx === 0) Safari.open(URLScheme.forRunningScript());
          } else {
            await wv.evaluateJavaScript("window.onCoreUpdateResult(false, 'Ошибка загрузки')");
          }
        } catch (e) {
          await wv.evaluateJavaScript("window.onCoreUpdateResult(false, 'Нет подключения')");
        }
      })();
      return false;
    }
    return true;
  };

  await wv.loadHTML(html, API_BASE);
  await wv.present(true);
}

// ================= ЗАПУСК =================

function todayMskIso() {
  return new Date(Date.now() + 3 * 3600 * 1000).toISOString().slice(0, 10);
}

async function sendDailyPing(cfg, todayIso) {
  try {
    if (!cfg || cfg.lastPingDate === todayIso || !cfg.clientId) return;
    const req = new Request(`${API_BASE}/api/ping`);
    req.method = "POST";
    req.timeoutInterval = 15;
    req.headers = { "Content-Type": "application/json" };
    req.body = JSON.stringify({ id: cfg.clientId, platform: "ios" });
    await req.load();
    if (req.response && req.response.statusCode >= 200 && req.response.statusCode < 300) {
      cfg.lastPingDate = todayIso;
      writeJson(getConfigPath(), cfg);
    }
  } catch (e) {}
}

const cfg = loadConfig();
await sendDailyPing(cfg, todayMskIso());
const targetClass = (args.widgetParameter && args.widgetParameter.trim())
  ? args.widgetParameter.trim()
  : cfg.className;

const target = await resolveTargetDay(targetClass, cfg.autoNextDay);
const notifyClass = resolveNotifyClass(cfg, targetClass);
const sameAsTarget = notifyClass.toLowerCase() === targetClass.toLowerCase();

if (sameAsTarget) {
  if (!target.result.error && !target.result.offline) {
    await checkAndNotifyChanges(notifyClass, cfg, { [target.dateInfo.iso]: target.result });
  }
} else {
  await checkAndNotifyChanges(notifyClass, cfg, {});
}

if (config.runsInWidget) {
  Script.setWidget(buildWidget(target, cfg));
} else {
  await showAppUI(targetClass, cfg, target);
}
Script.complete();
