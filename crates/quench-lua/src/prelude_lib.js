// ---- Lua patterns (lstrlib.c's matcher) ---------------------------------------------------
const $CAP_UNFINISHED = -1, $CAP_POSITION = -2, $MAXCAPTURES = 32;
function $classEnd(ms, p) {
  const pat = ms.pat;
  if (p >= pat.length) $err("malformed pattern (ends with '%')");
  const c = pat.charCodeAt(p++);
  if (c === 37) {
    if (p >= pat.length) $err("malformed pattern (ends with '%')");
    return p + 1;
  }
  if (c === 91) {
    if (pat.charCodeAt(p) === 94) p++;
    do {
      if (p >= pat.length) $err("malformed pattern (missing ']')");
      if (pat.charCodeAt(p++) === 37 && p < pat.length) p++;
    } while (pat.charCodeAt(p) !== 93);
    return p + 1;
  }
  return p;
}
function $matchClass(c, cl) {
  const lower = cl | 32;
  let res;
  switch (lower) {
    case 97: res = (c >= 65 && c <= 90) || (c >= 97 && c <= 122); break; // a
    case 99: res = c < 32 || c === 127; break; // c
    case 100: res = c >= 48 && c <= 57; break; // d
    case 103: res = c > 32 && c < 127; break; // g
    case 108: res = c >= 97 && c <= 122; break; // l
    case 112: res = (c >= 33 && c <= 47) || (c >= 58 && c <= 64) || (c >= 91 && c <= 96) || (c >= 123 && c <= 126); break; // p
    case 115: res = c === 32 || (c >= 9 && c <= 13); break; // s
    case 117: res = c >= 65 && c <= 90; break; // u
    case 119: res = (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122); break; // w
    case 120: res = (c >= 48 && c <= 57) || (c >= 65 && c <= 70) || (c >= 97 && c <= 102); break; // x
    case 122: res = c === 0; break; // z
    default: return cl === c;
  }
  return (cl >= 65 && cl <= 90) ? !res : res;
}
function $matchBracket(ms, c, p, ec) {
  const pat = ms.pat;
  let sig = true;
  if (pat.charCodeAt(p + 1) === 94) { sig = false; p++; }
  while (++p < ec) {
    const pc = pat.charCodeAt(p);
    if (pc === 37) {
      p++;
      if ($matchClass(c, pat.charCodeAt(p))) return sig;
    } else if (pat.charCodeAt(p + 1) === 45 && p + 2 < ec) {
      p += 2;
      if (pc <= c && c <= pat.charCodeAt(p)) return sig;
    } else if (pc === c) return sig;
  }
  return !sig;
}
function $singleMatch(ms, s, p, ep) {
  if (s >= ms.src.length) return false;
  const c = ms.src.charCodeAt(s);
  switch (ms.pat.charCodeAt(p)) {
    case 46: return true;
    case 37: return $matchClass(c, ms.pat.charCodeAt(p + 1));
    case 91: return $matchBracket(ms, c, p, ep - 1);
    default: return ms.pat.charCodeAt(p) === c;
  }
}
function $doMatch(ms, s, p) {
  if (ms.depth++ > 200) $err("pattern too complex");
  try { return $matchLoop(ms, s, p); } finally { ms.depth--; }
}
function $matchLoop(ms, s, p) {
  const pat = ms.pat;
  for (;;) {
    if (p >= pat.length) return s;
    switch (pat.charCodeAt(p)) {
      case 40:
        return pat.charCodeAt(p + 1) === 41
          ? $startCapture(ms, s, p + 2, $CAP_POSITION)
          : $startCapture(ms, s, p + 1, $CAP_UNFINISHED);
      case 41: return $endCapture(ms, s, p + 1);
      case 36:
        if (p + 1 === pat.length) return s === ms.src.length ? s : -1;
        break;
      case 37: {
        const next = pat.charCodeAt(p + 1);
        if (next === 98) {
          s = $matchBalance(ms, s, p + 2);
          if (s === -1) return -1;
          p += 4;
          continue;
        }
        if (next === 102) {
          p += 2;
          if (pat.charCodeAt(p) !== 91) $err("missing '[' after '%f' in pattern");
          const ep = $classEnd(ms, p);
          const prev = s === 0 ? 0 : ms.src.charCodeAt(s - 1);
          const cur = s < ms.src.length ? ms.src.charCodeAt(s) : 0;
          if (!$matchBracket(ms, prev, p, ep - 1) && $matchBracket(ms, cur, p, ep - 1)) { p = ep; continue; }
          return -1;
        }
        if (next >= 48 && next <= 57) {
          s = $matchCapture(ms, s, next);
          if (s === -1) return -1;
          p += 2;
          continue;
        }
        break;
      }
    }
    const ep = $classEnd(ms, p);
    const epc = pat.charCodeAt(ep);
    if (!$singleMatch(ms, s, p, ep)) {
      if (epc === 42 || epc === 63 || epc === 45) { p = ep + 1; continue; }
      return -1;
    }
    switch (epc) {
      case 63: {
        const res = $doMatch(ms, s + 1, ep + 1);
        if (res !== -1) return res;
        p = ep + 1;
        continue;
      }
      case 43: return $maxExpand(ms, s + 1, p, ep);
      case 42: return $maxExpand(ms, s, p, ep);
      case 45: return $minExpand(ms, s, p, ep);
      default: s++; p = ep;
    }
  }
}
function $maxExpand(ms, s, p, ep) {
  let i = 0;
  while ($singleMatch(ms, s + i, p, ep)) i++;
  while (i >= 0) {
    const res = $doMatch(ms, s + i, ep + 1);
    if (res !== -1) return res;
    i--;
  }
  return -1;
}
function $minExpand(ms, s, p, ep) {
  for (;;) {
    const res = $doMatch(ms, s, ep + 1);
    if (res !== -1) return res;
    if ($singleMatch(ms, s, p, ep)) s++; else return -1;
  }
}
function $startCapture(ms, s, p, what) {
  if (ms.level >= $MAXCAPTURES) $err("too many captures");
  ms.capInit[ms.level] = s;
  ms.capLen[ms.level] = what;
  ms.level++;
  const res = $doMatch(ms, s, p);
  if (res === -1) ms.level--;
  return res;
}
function $endCapture(ms, s, p) {
  let l = ms.level - 1;
  for (; l >= 0; l--) if (ms.capLen[l] === $CAP_UNFINISHED) break;
  if (l < 0) $err("invalid pattern capture");
  ms.capLen[l] = s - ms.capInit[l];
  const res = $doMatch(ms, s, p);
  if (res === -1) ms.capLen[l] = $CAP_UNFINISHED;
  return res;
}
function $matchBalance(ms, s, p) {
  if (p + 1 >= ms.pat.length) $err("missing arguments to '%b'");
  const src = ms.src;
  if (s >= src.length || src.charCodeAt(s) !== ms.pat.charCodeAt(p)) return -1;
  const b = ms.pat.charCodeAt(p), e = ms.pat.charCodeAt(p + 1);
  let cont = 1;
  while (++s < src.length) {
    const c = src.charCodeAt(s);
    if (c === e) { if (--cont === 0) return s + 1; }
    else if (c === b) cont++;
  }
  return -1;
}
function $matchCapture(ms, s, l) {
  l -= 49;
  if (l < 0 || l >= ms.level || ms.capLen[l] === $CAP_UNFINISHED) $err("invalid capture index");
  const len = ms.capLen[l];
  const cap = ms.src.substr(ms.capInit[l], len);
  if (ms.src.length - s >= len && ms.src.substr(s, len) === cap) return s + len;
  return -1;
}
function $newMatch(src, pat) {
  return {src, pat, level: 0, depth: 0, capInit: [], capLen: []};
}
function $oneCapture(ms, i, s, e) {
  if (i >= ms.level) {
    if (i === 0) return ms.src.slice(s, e);
    $err("invalid capture index");
  }
  const l = ms.capLen[i];
  if (l === $CAP_UNFINISHED) $err("unfinished capture");
  if (l === $CAP_POSITION) return ms.capInit[i] + 1;
  return ms.src.substr(ms.capInit[i], l);
}
function $captures(ms, s, e) {
  const n = ms.level === 0 ? 1 : ms.level;
  const list = new Array(n);
  for (let i = 0; i < n; i++) list[i] = $oneCapture(ms, i, s, e);
  return list;
}
function $posrelat(pos, len) {
  if (pos >= 0) return pos;
  if (-pos > len) return 0;
  return len + pos + 1;
}
const $SPECIALS = /[\^$*+?.()[\]%-]/;
function $strFind(s, pat, init, plain, find) {
  s = $tostr(s); pat = $tostr(pat);
  init = $posrelat(init === undefined ? 1 : $tonum(init), s.length);
  if (init < 1) init = 1;
  if (init > s.length + 1) init = s.length + 1;
  if (find && ($truthy(plain) || !$SPECIALS.test(pat))) {
    const at = s.indexOf(pat, init - 1);
    return at < 0 ? undefined : $results([at + 1, at + pat.length]);
  }
  const anchor = pat.charCodeAt(0) === 94;
  const p = anchor ? 1 : 0;
  let s1 = init - 1;
  const ms = $newMatch(s, pat);
  do {
    ms.level = 0;
    const e = $doMatch(ms, s1, p);
    if (e !== -1) {
      if (find) {
        const caps = ms.level === 0 ? [] : $captures(ms, s1, e);
        return $results([s1 + 1, e, ...caps]);
      }
      return $results($captures(ms, s1, e));
    }
  } while (s1++ < s.length && !anchor);
  return undefined;
}
function $gmatch(s, pat) {
  s = $tostr(s); pat = $tostr(pat);
  let pos = 0;
  const ms = $newMatch(s, pat);
  return function () {
    for (let src = pos; src <= s.length; src++) {
      ms.level = 0;
      const e = $doMatch(ms, src, 0);
      if (e !== -1) {
        pos = e === src ? e + 1 : e;
        return $results($captures(ms, src, e));
      }
    }
    return undefined;
  };
}
function $addValue(ms, s, e, repl, rtype) {
  let value;
  if (rtype === "string" || rtype === "number") {
    repl = $tostr(repl);
    let out = "";
    for (let i = 0; i < repl.length; i++) {
      const c = repl.charCodeAt(i);
      if (c !== 37) { out += repl[i]; continue; }
      i++;
      const d = repl.charCodeAt(i);
      if (d >= 48 && d <= 57) {
        out += d === 48 ? ms.src.slice(s, e) : $tostr($oneCapture(ms, d - 49, s, e));
      } else out += repl[i];
    }
    return out;
  }
  if (rtype === "function") {
    value = repl(...$captures(ms, s, e));
    $n = 1;
  } else {
    value = $index_get(repl, $oneCapture(ms, 0, s, e));
  }
  if (value === undefined || value === false) return ms.src.slice(s, e);
  if (typeof value === "string" || typeof value === "number") return $tostr(value);
  $err("invalid replacement value (a " + $type(value) + ")");
}
function $gsub(s, pat, repl, maxN) {
  s = $tostr(s); pat = $tostr(pat);
  const rtype = $type(repl);
  if (rtype !== "string" && rtype !== "number" && rtype !== "table" && rtype !== "function") {
    $err("bad argument #3 to 'gsub' (string/function/table expected)");
  }
  const anchor = pat.charCodeAt(0) === 94;
  const p = anchor ? 1 : 0;
  const max = maxN === undefined ? s.length + 1 : $tonum(maxN);
  const ms = $newMatch(s, pat);
  let src = 0, n = 0, out = "";
  while (n < max) {
    ms.level = 0;
    const e = $doMatch(ms, src, p);
    if (e !== -1) { n++; out += $addValue(ms, src, e, repl, rtype); }
    if (e !== -1 && e > src) src = e;
    else if (src < s.length) out += s[src++];
    else break;
    if (anchor) break;
  }
  return $results([out + s.slice(src), n]);
}

// ---- string.format -------------------------------------------------------------------------
function $padTo(body, width, left, zero, sign) {
  const total = sign.length + body.length;
  if (total >= width) return sign + body;
  if (left) return sign + body + " ".repeat(width - total);
  if (zero) return sign + "0".repeat(width - total) + body;
  return " ".repeat(width - total) + sign + body;
}
function $expC(s) { return s.replace(/e([+-])(\d)$/, "e$10$2"); }
function $formatOne(conv, arg, flags, width, prec) {
  const left = flags.includes("-");
  const zero = flags.includes("0") && !left;
  const numeric = (x) => {
    const v = $tonum(x);
    if (v === undefined) $err("bad argument to 'format' (number expected, got " + $type(x) + ")");
    return v;
  };
  const signOf = (v) => (v < 0 || (v === 0 && 1 / v < 0)) ? "-" : flags.includes("+") ? "+" : flags.includes(" ") ? " " : "";
  switch (conv) {
    case "d": case "i": {
      const v = Math.trunc(numeric(arg));
      let body = String(Math.abs(v));
      if (prec !== undefined) body = body.padStart(prec, "0");
      return $padTo(body, width, left, zero && prec === undefined, v < 0 ? "-" : signOf(v));
    }
    case "u": return $padTo(String(Math.trunc(numeric(arg)) >>> 0), width, left, zero, "");
    case "c": return $padTo(String.fromCharCode(numeric(arg) & 255), width, left, false, "");
    case "x": case "X": case "o": {
      let v = Math.trunc(numeric(arg));
      let body = v < 0 ? BigInt.asUintN(64, BigInt(v)).toString(conv === "o" ? 8 : 16) : v.toString(conv === "o" ? 8 : 16);
      if (conv === "X") body = body.toUpperCase();
      if (prec !== undefined) body = body.padStart(prec, "0");
      if (flags.includes("#") && v !== 0) body = (conv === "o" ? "0" : conv === "x" ? "0x" : "0X") + body;
      return $padTo(body, width, left, zero, "");
    }
    case "e": case "E": case "f": case "F": case "g": case "G": {
      const v = numeric(arg);
      const sign = signOf(v);
      const a = Math.abs(v);
      let body;
      if (!isFinite(a)) body = a !== a ? "nan" : "inf";
      else if (conv === "e" || conv === "E") body = $expC(a.toExponential(prec === undefined ? 6 : prec));
      else if (conv === "f" || conv === "F") body = $fixed(a, prec === undefined ? 6 : prec);
      else body = $fmtg(a, prec === undefined ? 6 : prec, flags.includes("#"));
      if (conv === "E" || conv === "G") body = body.toUpperCase();
      return $padTo(body, width, left, zero && isFinite(a), sign);
    }
    case "q": return $quote($tostr(arg));
    case "s": {
      let s = $tostr(arg);
      if (prec !== undefined) s = s.slice(0, prec);
      return $padTo(s, width, left, false, "");
    }
    default: $err("invalid option '%" + conv + "' to 'format'");
  }
}
// C's %.<p>f: doubles at or above 1e21 are integers, which BigInt prints exactly.
function $fixed(a, p) {
  if (a < 1e21) return p <= 100 ? a.toFixed(p) : a.toFixed(100) + "0".repeat(p - 100);
  return BigInt(a).toString() + (p > 0 ? "." + "0".repeat(p) : "");
}
// Lua 5.1 `addquoted`: quote, backslash and newline escaped, CR as \r, NUL as \000.
function $quote(s) {
  let out = "\"";
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === "\"" || c === "\\" || c === "\n") out += "\\" + c;
    else if (c === "\r") out += "\\r";
    else if (c === "\0") out += "\\000";
    else out += c;
  }
  return out + "\"";
}
function $format(fmt, ...a) {
  fmt = $tostr(fmt);
  let out = "", ai = 0;
  for (let i = 0; i < fmt.length; i++) {
    const c = fmt[i];
    if (c !== "%") { out += c; continue; }
    i++;
    if (fmt[i] === "%") { out += "%"; continue; }
    let flags = "";
    while ("-+ #0".includes(fmt[i]) && i < fmt.length) flags += fmt[i++];
    let width = "";
    while (fmt[i] >= "0" && fmt[i] <= "9") width += fmt[i++];
    let prec;
    if (fmt[i] === ".") {
      i++;
      let p = "";
      while (fmt[i] >= "0" && fmt[i] <= "9") p += fmt[i++];
      prec = +p;
    }
    if (ai >= a.length) $err("bad argument #" + (ai + 2) + " to 'format' (no value)");
    out += $formatOne(fmt[i], a[ai++], flags, +width, prec);
  }
  return out;
}

// ---- string library ------------------------------------------------------------------------
function $strsub(s, i, j) {
  s = $tostr(s);
  const l = s.length;
  let start = $posrelat(i === undefined ? 1 : i, l);
  let end = $posrelat(j === undefined ? -1 : j, l);
  if (start < 1) start = 1;
  if (end > l) end = l;
  return start <= end ? s.slice(start - 1, end) : "";
}
function $strbyte(s, i, j) {
  s = $tostr(s);
  const l = s.length;
  const start = $posrelat(i === undefined ? 1 : i, l);
  if (j === undefined) {
    return start >= 1 && start <= l ? s.charCodeAt(start - 1) : $results([]);
  }
  let end = $posrelat(j, l);
  const from = start < 1 ? 1 : start;
  if (end > l) end = l;
  const list = [];
  for (let k = from; k <= end; k++) list.push(s.charCodeAt(k - 1));
  return $results(list);
}
function $strchar(...codes) {
  let out = "";
  for (const c of codes) out += String.fromCharCode(c);
  return out;
}
function $strrep(s, n, sep) {
  s = $tostr(s);
  n = Math.floor(n);
  if (n <= 0) return "";
  if (sep === undefined || sep === "") return s.repeat(n);
  return (s + sep).repeat(n - 1) + s;
}
const $string = {__proto__: null,
  len: (s) => $tostr(s).length,
  sub: $strsub,
  byte: $strbyte,
  char: $strchar,
  rep: $strrep,
  upper: (s) => $tostr(s).replace(/[a-z]+/g, (m) => m.toUpperCase()),
  lower: (s) => $tostr(s).replace(/[A-Z]+/g, (m) => m.toLowerCase()),
  reverse: (s) => $tostr(s).split("").reverse().join(""),
  format: $format,
  find: (s, p, init, plain) => $strFind(s, p, init, plain, true),
  match: (s, p, init) => $strFind(s, p, init, false, false),
  gmatch: $gmatch,
  gsub: $gsub,
  gfind: $gmatch,
};
const $stringmeta = {__proto__: null, __index: $string};
for (const name of Object.keys($string)) {
  Object.defineProperty(String.prototype, name, {value: $string[name], writable: true, configurable: true});
}

// ---- table library -------------------------------------------------------------------------
function $tinsert(t, a, b) {
  const n = $len(t);
  if (arguments.length === 2) { t[n + 1] = a; t[$N] = n + 1; return; }
  for (let i = n; i >= a; i--) t[i + 1] = t[i];
  t[a] = b;
  t[$N] = n + 1;
}
function $tremove(t, pos) {
  const n = $len(t);
  if (pos === undefined) pos = n;
  if (n === 0) return undefined;
  const v = t[pos];
  for (let i = pos; i < n; i++) t[i] = t[i + 1];
  t[n] = undefined;
  t[$N] = n - 1;
  return v;
}
function $tconcat(t, sep, i, j) {
  sep = sep === undefined ? "" : $tostr(sep);
  i = i === undefined ? 1 : i;
  j = j === undefined ? $len(t) : j;
  let out = "";
  for (let k = i; k <= j; k++) {
    const v = t[k];
    if (typeof v !== "string" && typeof v !== "number") {
      $err("invalid value (at index " + k + ") in table for 'concat'");
    }
    out += typeof v === "number" ? $numstr(v) : v;
    if (k < j) out += sep;
  }
  return out;
}
function $insertionSort(a, lo, hi, lt) {
  for (let i = lo + 1; i <= hi; i++) {
    const v = a[i];
    let j = i - 1;
    while (j >= lo && lt(v, a[j])) { a[j + 1] = a[j]; j--; }
    a[j + 1] = v;
  }
}
function $qsort(a, lo, hi, lt) {
  while (hi - lo > 12) {
    const mid = (lo + hi) >>> 1;
    if (lt(a[mid], a[lo])) { const t = a[mid]; a[mid] = a[lo]; a[lo] = t; }
    if (lt(a[hi], a[mid])) {
      const t = a[mid]; a[mid] = a[hi]; a[hi] = t;
      if (lt(a[mid], a[lo])) { const u = a[mid]; a[mid] = a[lo]; a[lo] = u; }
    }
    const pivot = a[mid];
    let i = lo, j = hi;
    while (i <= j) {
      while (lt(a[i], pivot)) i++;
      while (lt(pivot, a[j])) j--;
      if (i <= j) { const t = a[i]; a[i] = a[j]; a[j] = t; i++; j--; }
    }
    if (j - lo < hi - i) { $qsort(a, lo, j, lt); lo = i; }
    else { $qsort(a, i, hi, lt); hi = j; }
  }
  $insertionSort(a, lo, hi, lt);
}
function $tsort(t, comp) {
  const n = $len(t);
  const a = new Array(n);
  for (let i = 0; i < n; i++) a[i] = t[i + 1];
  const lt = comp === undefined ? $lt : (x, y) => { const v = comp(x, y); $n = 1; return v !== undefined && v !== false; };
  $qsort(a, 0, n - 1, lt);
  for (let i = 0; i < n; i++) t[i + 1] = a[i];
}
const $table = {__proto__: null,
  insert: $tinsert, remove: $tremove, concat: $tconcat, sort: $tsort, unpack,
  getn: $len,
  maxn: (t) => { let m = 0; for (const k of $keys(t)) if (typeof k === "number" && k > m) m = k; return m; },
  pack: (...a) => { const t = {__proto__: null, n: a.length}; $fill(t, 1, a); return t; },
};

// ---- math and bit --------------------------------------------------------------------------
function $max(x) {
  let m = x;
  for (let i = 1; i < arguments.length; i++) { const v = arguments[i]; if (m < v) m = v; }
  return m;
}
function $min(x) {
  let m = x;
  for (let i = 1; i < arguments.length; i++) { const v = arguments[i]; if (v < m) m = v; }
  return m;
}
function $random(m, n) {
  const r = Math.random();
  if (m === undefined) return r;
  if (n === undefined) return Math.floor(r * m) + 1;
  return Math.floor(r * (n - m + 1)) + m;
}
const $math = {__proto__: null,
  floor: Math.floor, ceil: Math.ceil, abs: Math.abs, sqrt: Math.sqrt, sin: Math.sin,
  cos: Math.cos, tan: Math.tan, asin: Math.asin, acos: Math.acos, exp: Math.exp,
  sinh: Math.sinh, cosh: Math.cosh, tanh: Math.tanh,
  atan: (y, x) => x === undefined ? Math.atan(y) : Math.atan2(y, x),
  atan2: Math.atan2, log10: Math.log10, pow: Math.pow,
  log: (x, b) => b === undefined ? Math.log(x) : Math.log(x) / Math.log(b),
  fmod: (a, b) => a % b,
  modf: (x) => { const i = x >= 0 ? Math.floor(x) : Math.ceil(x); return $results([i, isFinite(x) ? x - i : 0]); },
  frexp: (x) => {
    if (x === 0 || !isFinite(x)) return $results([x, 0]);
    let e = Math.max(-1023, Math.floor(Math.log2(Math.abs(x))) + 1);
    let m = x * 2 ** -e;
    while (Math.abs(m) < 0.5) { m *= 2; e--; }
    while (Math.abs(m) >= 1) { m /= 2; e++; }
    return $results([m, e]);
  },
  ldexp: (m, e) => m * 2 ** e,
  deg: (x) => x * (180 / Math.PI), rad: (x) => x * (Math.PI / 180),
  max: $max, min: $min, random: $random, randomseed: () => undefined,
  huge: Infinity, pi: Math.PI,
};
function $bitfold(op, args, init) {
  let v = init;
  for (let i = 0; i < args.length; i++) v = op(v, args[i]);
  return v;
}
const $bit = {__proto__: null,
  tobit: (x) => x | 0,
  bnot: (x) => ~x,
  band: function (a, b) { return arguments.length === 2 ? a & b : $bitfold((x, y) => x & y, arguments, -1); },
  bor: function (a, b) { return arguments.length === 2 ? a | b : $bitfold((x, y) => x | y, arguments, 0); },
  bxor: function (a, b) { return arguments.length === 2 ? a ^ b : $bitfold((x, y) => x ^ y, arguments, 0); },
  lshift: (x, n) => x << n,
  rshift: (x, n) => (x >>> n) | 0,
  arshift: (x, n) => x >> n,
  rol: (x, n) => (x << n) | (x >>> (32 - n)),
  ror: (x, n) => (x >>> n) | (x << (32 - n)),
  bswap: (x) => ((x & 255) << 24) | ((x & 0xff00) << 8) | ((x >>> 8) & 0xff00) | (x >>> 24),
  tohex: (x, n) => {
    n = n === undefined ? 8 : n;
    const upper = n < 0;
    const s = (x >>> 0).toString(16).padStart(8, "0").slice(8 - Math.abs(n));
    return upper ? s.toUpperCase() : s;
  },
};

// ---- os and io -----------------------------------------------------------------------------
const $os = {__proto__: null,
  clock: () => { const u = process.cpuUsage(); return (u.user + u.system) / 1e6; },
  time: () => Math.floor(Date.now() / 1000),
  date: () => new Date().toString(),
  difftime: (a, b) => a - (b === undefined ? 0 : b),
  getenv: (name) => process.env[name],
  exit: (code) => { $flush(); process.exit(code === undefined || code === true ? 0 : code === false ? 1 : code); },
  remove: (path) => { try { $fs.unlinkSync(path); return true; } catch (e) { return $results([undefined, e.message]); } },
  rename: (a, b) => { try { $fs.renameSync(a, b); return true; } catch (e) { return $results([undefined, e.message]); } },
  setlocale: (locale) => (locale === undefined || locale === "" || locale === "C") ? "C" : undefined,
  tmpname: () => "/tmp/lua_" + Math.random().toString(36).slice(2),
};
function $readFormat(file, fmt) {
  if (typeof fmt === "number") {
    if (file.pos >= file.text.length && fmt > 0) return undefined;
    const s = file.text.substr(file.pos, fmt);
    file.pos += s.length;
    return s;
  }
  fmt = fmt === undefined ? "l" : $tostr(fmt).replace(/^\*/, "");
  const text = file.text;
  switch (fmt[0]) {
    case "a": { const s = text.slice(file.pos); file.pos = text.length; return s; }
    case "n": {
      const m = /^\s*[-+]?(?:0[xX][0-9a-fA-F]+|(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)/.exec(text.slice(file.pos));
      if (m === null) return undefined;
      file.pos += m[0].length;
      return $tonum(m[0]);
    }
    default: {
      if (file.pos >= text.length) return undefined;
      let end = text.indexOf("\n", file.pos);
      const keep = fmt[0] === "L";
      if (end < 0) end = text.length;
      const s = text.slice(file.pos, keep ? Math.min(end + 1, text.length) : end);
      file.pos = end + 1;
      return s;
    }
  }
}
function $fileRead(file, ...fmts) {
  if (fmts.length === 0) return $readFormat(file, "l");
  const list = fmts.map((f) => $readFormat(file, f));
  return $results(list);
}
function $fileLines(file) { return () => $readFormat(file, "l"); }
function $newFile(text, sink) {
  const file = {__proto__: null, text, pos: 0, sink, buffer: ""};
  file.read = (self, ...fmts) => { if (self.text === undefined) self.text = self.load(); return $fileRead(self, ...fmts); };
  file.lines = (self) => { if (self.text === undefined) self.text = self.load(); return $fileLines(self); };
  file.write = (self, ...parts) => {
    for (const p of parts) self.sink($tostr(p));
    return self;
  };
  file.close = (self) => { if (self.finish) self.finish(); return true; };
  file.flush = (self) => self;
  file.setvbuf = () => true;
  file.seek = (self, whence, offset) => {
    if (self.text === undefined) return 0;
    if (whence === "set") self.pos = offset || 0;
    else if (whence === "end") self.pos = self.text.length + (offset || 0);
    else if (offset) self.pos += offset;
    return self.pos;
  };
  return file;
}
const $stdout = $newFile("", $write);
const $stderr = $newFile("", (s) => $fs.writeSync(2, Buffer.from(s, "latin1")));
const $stdinFile = $newFile(undefined, null);
$stdinFile.load = () => { try { return $fs.readFileSync(0, "latin1"); } catch (e) { return ""; } };
function $open(path, mode) {
  mode = mode === undefined ? "r" : mode;
  try {
    if (mode[0] === "r") return $newFile($fs.readFileSync(path, "latin1"), null);
    let content = mode[0] === "a" && $fs.existsSync(path) ? $fs.readFileSync(path, "latin1") : "";
    const file = $newFile(undefined, (s) => { content += s; });
    file.finish = () => $fs.writeFileSync(path, Buffer.from(content, "latin1"));
    return file;
  } catch (e) {
    return $results([undefined, path + ": " + e.message, 2]);
  }
}
const $io = {__proto__: null,
  write: (...parts) => { for (const p of parts) $write($tostr(p)); return $stdout; },
  read: (...fmts) => $stdinFile.read($stdinFile, ...fmts),
  lines: (path) => path === undefined ? $stdinFile.lines($stdinFile) : $fileLines($open(path)),
  open: $open,
  stdout: $stdout, stderr: $stderr, stdin: $stdinFile,
};

// ---- globals and the entry point -----------------------------------------------------------
Object.assign($G, {
  print, type, tostring, tonumber, assert, error, pcall, xpcall, select, unpack, rawget, rawset,
  rawequal, rawlen, next, ipairs, pairs, setmetatable, getmetatable, collectgarbage,
  require: $require, string: $string, table: $table, math: $math, bit: $bit, os: $os, io: $io,
  _VERSION: "Lua 5.1",
});
$G._G = $G;
$G.package = {__proto__: null, loaded: $loaded, preload: {__proto__: null}, path: "./?.lua", cpath: "./?.so"};
Object.assign($loaded, {
  _G: $G, string: $string, table: $table, math: $math, bit: $bit, os: $os, io: $io,
  package: $G.package,
});
function $run(main, script, args) {
  const argt = {__proto__: null, 0: script};
  $fill(argt, 1, args);
  $G.arg = argt;
  try {
    main(...args);
  } catch (e) {
    $flush();
    if (process.env.QUENCH_LUA_TRACE && e instanceof Error) $fs.writeSync(2, e.stack + "\n");
    const v = $errorValue(e);
    const text = typeof v === "string" || typeof v === "number" ? $tostr(v) : "(error object is a " + $type(v) + " value)";
    $fs.writeSync(2, "lua: " + text + "\n");
    process.exitCode = 1;
    return;
  }
  $flush();
}

// ---- runtime compilation: the compiler is quench-lua's WebAssembly build (`wasm_api.rs`) ----
let $luac;
function $compileLua(source, name) {
  if ($luac === undefined) {
    const bytes = $fs.readFileSync($luacPath);
    $luac = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports;
  }
  const n = source.length;
  const at = $luac.alloc(n);
  const input = new Uint8Array($luac.memory.buffer, at, n);
  for (let i = 0; i < n; i++) input[i] = source.charCodeAt(i);
  $luac.compile($modes);
  const out = new Uint8Array($luac.memory.buffer, $luac.result_ptr(), $luac.result_len());
  let text = "";
  for (let i = 0; i < out.length; i += 8192) text += String.fromCharCode.apply(null, out.subarray(i, i + 8192));
  if ($luac.result_ok() === 1) return {ok: true, text};
  return {ok: false, text: $chunkid(name) + ":" + text};
}
// `lobject.c` `luaO_chunkid`: `=name` verbatim, `@file` as a file, else the source's first line.
function $chunkid(name) {
  if (name[0] === "=" || name[0] === "@") return name.slice(1);
  const line = name.split("\n")[0];
  return "[string \"" + (line.length < name.length ? line + "..." : line) + "\"]";
}
// Direct eval: a compiled chunk refers to the library's bindings in this scope.
function $evalChunk(js) { return eval("(" + js + ")"); }
function loadstring(source, chunkname) {
  source = $tostr(source);
  const name = chunkname === undefined ? source : $tostr(chunkname);
  const compiled = $compileLua(source, name);
  if (!compiled.ok) return $results([undefined, compiled.text]);
  return $evalChunk(compiled.text);
}
function load(chunk, chunkname) {
  if (typeof chunk === "string") return loadstring(chunk, chunkname);
  let source = "";
  try {
    for (;;) {
      const piece = chunk();
      $n = 1;
      if (piece === undefined || piece === "") break;
      source += piece;
    }
  } catch (e) {
    $n = 1;
    return $results([undefined, $tostr($errorValue(e))]);
  }
  return loadstring(source, chunkname === undefined ? "=(load)" : chunkname);
}
function loadfile(path) {
  let source;
  try { source = path === undefined ? $fs.readFileSync(0, "latin1") : $fs.readFileSync(path, "latin1"); }
  catch (e) { return $results([undefined, "cannot open " + path]); }
  if (source.startsWith("#")) source = "--" + source;
  return loadstring(source, path);
}
function dofile(path) {
  const f = loadfile(path);
  if (f === undefined) { const message = $r[1]; $n = 1; $err(message); }
  return f();
}
// ---- function environments (5.1 §2.9): a closure of a chunk lowered with environments
// (`modes.rs` `Modes::ENVIRONMENTS`) carries its global table as `$env`, and is on `$frames`,
// innermost last, while it runs; its generator twin reaches it as `$plain`. Any other
// function's environment is `$G`. The running coroutine's frames start at `$frameBase`
// (`prelude_coroutine.js` moves them in and out). `$genv` is the thread's global table, which
// chunks loaded from now on take.
let $genv = $G;
const $frames = [];
let $frameBase = 0;
function $closure(f, env) {
  f.$env = env;
  const twin = f[$Y];
  if (twin !== undefined) twin.$plain = f;
  return f;
}
// The function at call `level` above the caller of `getfenv`/`setfenv` (`lbaselib.c` `getfunc`).
function $fenvFunction(f, name) {
  if (typeof f === "function") return f;
  const level = f === undefined ? 1 : $tonum(f);
  if (level === undefined) $err("bad argument #1 to '" + name + "' (number expected, got " + $type(f) + ")");
  if (level < 0) $err("bad argument #1 to '" + name + "' (level must be non-negative)");
  if (level > $frames.length - $frameBase) $err("bad argument #1 to '" + name + "' (invalid level)");
  return $frames[$frames.length - level];
}
function getfenv(f) {
  if (f === 0) return $genv;
  const fn = $fenvFunction(f, "getfenv");
  return $hasOwn.call(fn, "$env") ? fn.$env : $G;
}
function setfenv(f, env) {
  if (typeof env !== "object") $err("bad argument #2 to 'setfenv' (table expected, got " + $type(env) + ")");
  $modes |= $ENVIRONMENTS;
  if (f === 0) { $genv = env; $r = $none; $n = 0; return undefined; }
  const fn = $fenvFunction(f, "setfenv");
  if (!$hasOwn.call(fn, "$env")) $err("'setfenv' cannot change environment of given object");
  fn.$env = env;
  return fn;
}
const $debug = {__proto__: null,
  traceback: (message) => message === undefined ? "stack traceback:" : $tostr(message) + "\nstack traceback:",
  getinfo: () => ({__proto__: null, currentline: -1, source: "=?", short_src: "?", what: "Lua"}),
  sethook: () => undefined, gethook: () => undefined,
  getmetatable: (v) => typeof v === "object" ? $mtOf(v) : getmetatable(v),
  setmetatable: (v, mt) => setmetatable(v, mt),
};
Object.assign($table, {
  foreach: (t, f) => { for (const k of $keys(t)) { const v = $pv(t, k); if (v === undefined) continue; const r = f(k, v); $n = 1; if (r !== undefined) return r; } },
  foreachi: (t, f) => { const n = $len(t); for (let i = 1; i <= n; i++) { const r = f(i, t[i]); $n = 1; if (r !== undefined) return r; } },
  setn: () => $err("'setn' is obsolete"),
});
$math.mod = $math.fmod;
let $output = $stdout;
Object.assign($io, {
  close: (file) => { const f = file === undefined ? $output : file; return f.close(f); },
  output: (file) => { if (typeof file === "string") $output = $open(file, "w"); else if (file !== undefined) $output = file; return $output; },
  input: (file) => { if (typeof file === "string") return $open(file, "r"); return $stdinFile; },
  type: (v) => (v === $stdout || v === $stderr || v === $stdinFile || (typeof v === "object" && v !== null && "sink" in v)) ? "file" : undefined,
});
$io.write = (...parts) => { for (const p of parts) $output.sink($tostr(p)); return $output; };
$os.execute = (command) => command === undefined ? 1 : require("child_process").spawnSync("sh", ["-c", $tostr(command)], {stdio: "inherit"}).status;
Object.assign($G, {
  loadstring, load, loadfile, dofile, debug: $debug,
  getfenv, setfenv,
  gcinfo: () => process.memoryUsage().heapUsed / 1024,
  newproxy: (meta) => { const u = {__proto__: null}; if (meta === true) u[$M] = {__proto__: null}; else if (meta) u[$M] = meta[$M]; return u; },
});
$loaded.debug = $debug;
