// ---- the os library: loslib.c over the host process -------------------------------------------
const $WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const $MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August",
  "September", "October", "November", "December"];
const $US_PER_SECOND = 1e6, $MS_PER_SECOND = 1000, $MS_PER_DAY = 86400000, $SECONDS_PER_MINUTE = 60;
const $DAYS_PER_WEEK = 7, $HOURS_PER_HALF_DAY = 12, $YEARS_PER_CENTURY = 100;
// C's `struct tm` for instant `ms`, in UTC when `utc`, else in the host's local time zone.
function $tm(ms, utc) {
  const d = new Date(ms);
  const get = utc ? (f) => d["getUTC" + f]() : (f) => d["get" + f]();
  const year = get("FullYear"), month = get("Month"), day = get("Date");
  return {
    year, month: month + 1, day, hour: get("Hours"), min: get("Minutes"), sec: get("Seconds"),
    wday: get("Day") + 1, yday: (Date.UTC(year, month, day) - Date.UTC(year, 0, 1)) / $MS_PER_DAY + 1,
    isdst: !utc && $isDst(d), date: d, utc,
  };
}
const $JULY = 6;
// The local zone's offsets (minutes west of UTC) at the start of `year` and in mid-year: one
// is standard time, the other daylight saving time where the zone has it.
function $zoneOffsets(year) {
  return [new Date(year, 0, 1).getTimezoneOffset(), new Date(year, $JULY, 1).getTimezoneOffset()];
}
// Daylight saving is in effect when the offset is below the year's standard (largest) offset.
function $isDst(d) { return d.getTimezoneOffset() < Math.max(...$zoneOffsets(d.getFullYear())); }
function $pad(n, width, fill) { return String(n).padStart(width, fill === undefined ? "0" : fill); }
// The week of the year whose weeks start on `first` (0 Sunday, 1 Monday), as %U and %W count.
function $weekOfYear(t, first) { return Math.floor((t.yday - 1 + $DAYS_PER_WEEK - ((t.wday - 1 - first + $DAYS_PER_WEEK) % $DAYS_PER_WEEK)) / $DAYS_PER_WEEK); }
function $zoneName(t) {
  if (t.utc) return "GMT";
  const part = new Intl.DateTimeFormat("en-US", {timeZoneName: "short"}).formatToParts(t.date).find((p) => p.type === "timeZoneName");
  return part === undefined ? "" : part.value;
}
// strftime's conversions in the C locale.
const $strftime = {__proto__: null,
  a: (t) => $WEEKDAYS[t.wday - 1].slice(0, 3), A: (t) => $WEEKDAYS[t.wday - 1],
  b: (t) => $MONTHS[t.month - 1].slice(0, 3), B: (t) => $MONTHS[t.month - 1],
  c: (t) => $strftimeAll("%a %b %e %H:%M:%S %Y", t), C: (t) => $pad(Math.floor(t.year / $YEARS_PER_CENTURY), 2),
  d: (t) => $pad(t.day, 2), D: (t) => $strftimeAll("%m/%d/%y", t), e: (t) => $pad(t.day, 2, " "),
  F: (t) => $strftimeAll("%Y-%m-%d", t), h: (t) => $strftime.b(t), H: (t) => $pad(t.hour, 2),
  I: (t) => $pad((t.hour + $HOURS_PER_HALF_DAY - 1) % $HOURS_PER_HALF_DAY + 1, 2), j: (t) => $pad(t.yday, 3),
  m: (t) => $pad(t.month, 2), M: (t) => $pad(t.min, 2), n: () => "\n",
  p: (t) => t.hour < $HOURS_PER_HALF_DAY ? "AM" : "PM", r: (t) => $strftimeAll("%I:%M:%S %p", t),
  R: (t) => $strftimeAll("%H:%M", t), S: (t) => $pad(t.sec, 2), t: () => "\t",
  T: (t) => $strftimeAll("%H:%M:%S", t), u: (t) => String(t.wday === 1 ? $DAYS_PER_WEEK : t.wday - 1),
  U: (t) => $pad($weekOfYear(t, 0), 2), w: (t) => String(t.wday - 1), W: (t) => $pad($weekOfYear(t, 1), 2),
  x: (t) => $strftimeAll("%m/%d/%y", t), X: (t) => $strftimeAll("%H:%M:%S", t),
  y: (t) => $pad(t.year % $YEARS_PER_CENTURY, 2), Y: (t) => String(t.year), Z: $zoneName,
  z: (t) => {
    const off = t.utc ? 0 : -t.date.getTimezoneOffset(), a = Math.abs(off);
    return (off < 0 ? "-" : "+") + $pad(Math.floor(a / $SECONDS_PER_MINUTE), 2) + $pad(a % $SECONDS_PER_MINUTE, 2);
  },
  "%": () => "%",
};
function $strftimeAll(format, t) {
  return format.replace(/%(.?)/g, (all, c) => {
    const conv = $strftime[c];
    return conv === undefined ? all : conv(t);
  });
}
function $osDate(format, time) {
  format = format === undefined ? "%c" : $argString(format, 1);
  const utc = format[0] === "!";
  if (utc) format = format.slice(1);
  const t = $tm(time === undefined ? Date.now() : $tonum(time) * $MS_PER_SECOND, utc);
  if (!format.startsWith("*t")) return $strftimeAll(format, t);
  return {__proto__: null, year: t.year, month: t.month, day: t.day, hour: t.hour, min: t.min,
    sec: t.sec, wday: t.wday, yday: t.yday, isdst: t.isdst};
}
const $TM_DEFAULT_HOUR = 12; // loslib's `getfield(L, "hour", 12)`
function $tmField(t, key, absent) {
  const v = $tonum(t[key]);
  if (v !== undefined) return Math.trunc(v);
  if (absent === undefined) $err("field '" + key + "' missing in date table");
  return absent;
}
// `mktime`: local fields, normalized; an explicit `isdst` that disagrees shifts by the difference.
function $osTime(t) {
  if (t === undefined) return Math.floor(Date.now() / $MS_PER_SECOND);
  const sec = $tmField(t, "sec", 0), min = $tmField(t, "min", 0), hour = $tmField(t, "hour", $TM_DEFAULT_HOUR);
  const day = $tmField(t, "day"), month = $tmField(t, "month"), year = $tmField(t, "year");
  const d = new Date(0);
  d.setFullYear(year, month - 1, day);
  d.setHours(hour, min, sec, 0);
  let ms = d.getTime();
  if (typeof t.isdst === "boolean" && t.isdst !== $isDst(d)) {
    const [winter, summer] = $zoneOffsets(d.getFullYear());
    const shift = Math.abs(winter - summer) * $SECONDS_PER_MINUTE * $MS_PER_SECOND;
    ms += t.isdst ? -shift : shift;
  }
  return Math.floor(ms / $MS_PER_SECOND);
}
// `os_pushresult`: true, or `nil, "name: strerror", errno`.
function $osResult(name, action) {
  try { action(); } catch (e) { return $ioFail(e, name); }
  return true;
}
// C's `remove`: a file, or else an empty directory.
function $remove(path) {
  try { $fs.unlinkSync(path); } catch (e) { if (e.code !== "EISDIR" && e.code !== "EPERM") throw e; $fs.rmdirSync(path); }
}
// `system`'s status: the exit code in the high byte of a wait status, or the killing signal.
const $WAIT_EXIT_SHIFT = 8;
function $execute(command) {
  if (command === undefined) return 1;
  $flushAll();
  const r = $shell($argString(command, 1), "inherit");
  if (r.signal !== null) return require("os").constants.signals[r.signal];
  return r.status << $WAIT_EXIT_SHIFT;
}
const $os = {__proto__: null,
  clock: () => { const u = process.cpuUsage(); return (u.user + u.system) / $US_PER_SECOND; },
  date: $osDate,
  difftime: (a, b) => $tonum(a) - (b === undefined ? 0 : $tonum(b)),
  execute: $execute,
  exit: (code) => { $flushAll(); process.exit(code === undefined || code === true ? 0 : code === false ? 1 : code); },
  getenv: (name) => process.env[$argString(name, 1)],
  remove: (path) => { path = $argString(path, 1); return $osResult(path, () => $remove(path)); },
  rename: (a, b) => {
    a = $argString(a, 1); b = $argString(b, 2);
    return $osResult(a, () => $fs.renameSync(a, b));
  },
  setlocale: (locale) => (locale === undefined || locale === "" || locale === "C") ? "C" : undefined,
  time: $osTime,
  tmpname: () => { const {name, fd} = $mkstemp("wx"); $fs.closeSync(fd); return name; },
};
$G.os = $loaded.os = $os;
