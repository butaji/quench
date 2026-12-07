"use strict";
// Lua 5.1 base library for programs lowered by quench-lua. Strings hold one byte per code
// unit; nil is undefined; tables are null-prototype objects (see emit.rs for the mapping).
let $n = 1, $r = undefined;
// The results of a call that returns none: shared, since no reader writes into `$r`.
const $none = [];
const $H = Symbol("lua.hash"), $N = Symbol("lua.border");
const $M = Symbol("lua.metatable");
// A userdata is an object holding its host payload under `$U`: the one mark `type` reads.
const $U = Symbol("lua.userdata");
function $mtOf(t) { return $hasOwn.call(t, $M) ? t[$M] : undefined; }
const $hasOwn = Object.prototype.hasOwnProperty;
const $fs = require("fs");
const $G = {__proto__: null};

// A library error: the message, after the position of the Lua code that caused it.
function $err(message) { $raise($where($raiser($raiseFrames(0))) + message); }
// Whether `k` is a property key: a number other than NaN, or a string that does not spell a
// canonical number (whose property the number owns; such strings are hashed like other keys).
// Each `typeof k === name` is one fused type test, numbers (array indices) first.
function $keyed(k) {
  if (typeof k === "number") return k === k;
  if (typeof k !== "string") return false;
  const c = k.charCodeAt(0);
  return !(c >= 48 && c <= 57 || c === 45) || String(+k) !== k;
}
function $type(v) {
  switch (typeof v) {
    case "undefined": return "nil";
    case "object": return v === null ? "nil" : $hasOwn.call(v, $U) ? "userdata" : "table";
    case "symbol": return "thread";
    default: return typeof v;
  }
}
function $truthy(v) { return v !== undefined && v !== false; }

// ---- hash part: keys that are not strings or numbers --------------------------------------
function $hmap(t, create) {
  if ($hasOwn.call(t, $H)) return t[$H];
  if (!create) return undefined;
  const m = new Map();
  Object.defineProperty(t, $H, {value: m, writable: true});
  return m;
}
function $hget(t, k) {
  if (typeof t === "string") return $string[k];
  for (let o = t; o !== undefined && o !== null;) {
    const m = $hmap(o, false);
    if (m !== undefined && m.has(k)) return m.get(k);
    const mt = $mtOf(o);
    const idx = mt === undefined ? undefined : mt.__index;
    if (idx === undefined) return undefined;
    if (typeof idx === "function") { const v = idx(o, k); $n = 1; return v; }
    o = idx;
  }
  return undefined;
}
function $hset(t, k, v) {
  if (k === undefined) $err("table index is nil");
  if (k !== k) $err("table index is NaN");
  const m = $hmap(t, false);
  const mt = $mtOf(t);
  if ((m === undefined || !m.has(k)) && mt !== undefined) {
    const ni = mt.__newindex;
    if (typeof ni === "function") { ni(t, k, v); $n = 1; return; }
    if (ni !== undefined) { $index_set(ni, k, v); return; }
  }
  if (v === undefined) { if (m !== undefined) m.delete(k); return; }
  $hmap(t, true).set(k, v);
}
function $index_get(t, k) { return $keyed(k) ? t[k] : $hget(t, k); }
function $index_set(t, k, v) { if ($keyed(k)) t[k] = v; else $hset(t, k, v); }
// `t[k] = nil` (emit/store.rs): the key stays as an own undefined, keeping the table's shape,
// unless it would shadow what `__index` gives for `k`: when the prototype chain has `k`, or
// runs through the proxy of a function `__index` or a `__newindex` (`$viaProxy`), the key goes.
function $storeNil(t, k) {
  t[k] = undefined;
  const p = Object.getPrototypeOf(t);
  if (p !== null && (k in p || $viaProxy in p)) delete t[k];
}
function $pv(t, k) { return $keyed(k) ? t[k] : $hmap(t, false).get(k); }
function $propkey(k) {
  if (typeof k !== "string") return k;
  const c = k.charCodeAt(0);
  if ((c >= 48 && c <= 57) || c === 45) { const n = +k; if (String(n) === k) return n; }
  return k;
}
function $keys(t) {
  const ks = Object.keys(t);
  for (let i = 0; i < ks.length; i++) ks[i] = $propkey(ks[i]);
  const m = $hmap(t, false);
  if (m !== undefined) for (const k of m.keys()) ks.push(k);
  return ks;
}
function $fill(t, at, list) { for (let i = 0; i < list.length; i++) t[at + i] = list[i]; }
// A vararg function's local `arg` (5.1 `LUA_COMPAT_VARARG`): its extra arguments and their count.
function $argTable(va) {
  const t = {__proto__: null, n: va.length};
  for (let i = 0; i < va.length; i++) if (va[i] !== undefined) t[i + 1] = va[i];
  return t;
}

// ---- metatables: an __index table is the prototype; other handlers go through a proxy -----
const $proxies = new WeakMap();
// The key every metatable proxy's target holds, so `$viaProxy in p` finds a proxy on a chain.
const $viaProxy = Symbol("lua.proxy");
// A metatable's tables take as prototype what `$handlersOf` gives, or, while it handles
// neither event, a holder (`$holder`) that follows it.
function $protoOf(mt) {
  const proto = $handlersOf(mt);
  return proto === null ? $holder(mt) : proto;
}
// The metatable's `__index` table, a proxy for any other handlers, or null for none.
function $handlersOf(mt) {
  const idx = mt.__index;
  if (mt.__newindex === undefined && (idx === undefined || typeof idx === "object")) {
    return idx === undefined ? null : idx;
  }
  let proxy = $proxies.get(mt);
  if (proxy === undefined) {
    proxy = new Proxy({__proto__: null, [$viaProxy]: true}, {
      get(_, k, receiver) {
        if (typeof k === "symbol") return undefined;
        const idx = mt.__index;
        if (idx === undefined) return undefined;
        k = $propkey(k);
        if (typeof idx === "function") { const v = idx(receiver, k); $n = 1; return v; }
        return $index_get(idx, k);
      },
      set(_, k, v, receiver) {
        const ni = mt.__newindex;
        if (typeof k === "symbol" || ni === undefined) {
          Object.defineProperty(receiver, k, {value: v, writable: true, enumerable: true, configurable: true});
        } else if (typeof ni === "function") { ni(receiver, $propkey(k), v); $n = 1; }
        else $index_set(ni, $propkey(k), v);
        return true;
      },
    });
    $proxies.set(mt, proxy);
  }
  return proxy;
}
// The holder of a metatable without `__index` and `__newindex`: an empty object between its
// tables and their prototype. Accessors on the metatable re-prototype it when either is
// assigned, so the change takes effect on the tables (manual 2.8).
const $holders = new WeakMap();
function $holder(mt) {
  let h = $holders.get(mt);
  if (h !== undefined) return h;
  h = {__proto__: null};
  for (const event of ["__index", "__newindex"]) {
    let handler;
    Object.defineProperty(mt, event, {
      get() { return handler; },
      set(v) { handler = v; Object.setPrototypeOf(h, $handlersOf(mt)); },
      enumerable: true, configurable: true,
    });
  }
  $holders.set(mt, h);
  return h;
}
function setmetatable(t, mt) {
  if (typeof t !== "object") $err("bad argument #1 to 'setmetatable' (table expected)");
  const old = $mtOf(t);
  if (old !== undefined && old.__metatable !== undefined) $err("cannot change a protected metatable");
  if (mt === undefined) { t[$M] = undefined; Object.setPrototypeOf(t, null); return t; }
  t[$M] = mt;
  const proto = $protoOf(mt);
  if (Object.getPrototypeOf(t) !== proto) Object.setPrototypeOf(t, proto);
  return t;
}
// The prototype a new table with metatable `mt` is created with (`setmetatable({...}, mt)`).
function $proto(mt) {
  if (typeof mt !== "object") $err("bad argument #2 to 'setmetatable' (nil or table expected)");
  return $protoOf(mt);
}
// A userdata carrying `payload`, with metatable `mt` (none when undefined).
function $userdata(payload, mt) {
  const u = {__proto__: mt === undefined ? null : $protoOf(mt), [$U]: payload};
  if (mt !== undefined) u[$M] = mt;
  return u;
}
function getmetatable(v) {
  if (typeof v === "string") return $stringmeta;
  const mt = typeof v === "object" ? $mtOf(v) : undefined;
  if (mt === undefined) return undefined;
  return mt.__metatable !== undefined ? mt.__metatable : mt;
}
function $meta(v, event) {
  if (typeof v === "string") return $stringmeta[event];
  if (typeof v !== "object") return undefined;
  const mt = $mtOf(v);
  return mt === undefined ? undefined : mt[event];
}

// ---- numbers and strings ------------------------------------------------------------------
const $numeral = /^[ \t\n\r\f\v]*(?:([-+]?)0[xX]([0-9a-fA-F]+)|([-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?))[ \t\n\r\f\v]*$/;
function $tonum(v) {
  if (typeof v === "number") return v;
  if (typeof v !== "string") return undefined;
  const m = $numeral.exec(v);
  if (m === null) return undefined;
  if (m[2] !== undefined) { const n = parseInt(m[2], 16); return m[1] === "-" ? -n : n; }
  return +m[3];
}
function $pad2(e) { return e < 10 ? "0" + e : "" + e; }
function $trimZeros(s) {
  if (s.indexOf(".") < 0) return s;
  s = s.replace(/0+$/, "");
  return s.endsWith(".") ? s.slice(0, -1) : s;
}
// C's %.<p>g, with `alt` keeping trailing zeros (%#g).
function $fmtg(x, p, alt) {
  if (x !== x) return "nan";
  if (x === Infinity) return "inf";
  if (x === -Infinity) return "-inf";
  if (p === 0) p = 1;
  if (x === 0) return (1 / x < 0 ? "-0" : "0") + (alt ? "." + "0".repeat(p - 1) : "");
  const exp = x.toExponential(p - 1);
  const at = exp.indexOf("e");
  const e = +exp.slice(at + 1);
  if (e < -4 || e >= p) {
    const mant = alt ? exp.slice(0, at) : $trimZeros(exp.slice(0, at));
    return mant + "e" + (e < 0 ? "-" : "+") + $pad2(Math.abs(e));
  }
  const fixed = x.toFixed(p - 1 - e);
  return alt ? fixed : $trimZeros(fixed);
}
function $numstr(n) {
  if (Number.isInteger(n) && n < 1e15 && n > -1e15) return (n === 0 && 1 / n < 0) ? "-0" : String(n);
  return $fmtg(n, 14, false);
}
const $ids = new WeakMap();
let $nextId = 0x55550000;
function $addr(v) {
  let id = $ids.get(v);
  if (id === undefined) { id = ($nextId += 0x20); $ids.set(v, id); }
  return "0x" + id.toString(16).padStart(8, "0");
}
function $tostr(v) {
  switch (typeof v) {
    case "string": return v;
    case "number": return $numstr(v);
    case "undefined": return "nil";
    case "boolean": return v ? "true" : "false";
    case "function": return "function: " + $addr(v);
    case "symbol": return "thread: " + $addr(v);
    default: {
      const h = $meta(v, "__tostring");
      if (h !== undefined) { const s = h(v); $n = 1; return s; }
      return $type(v) + ": " + $addr(v);
    }
  }
}

// ---- operator slow paths: coercion, then metamethods ------------------------------------
const $arithOps = {
  add: (x, y) => x + y, sub: (x, y) => x - y, mul: (x, y) => x * y, div: (x, y) => x / y,
  mod: (x, y) => x - Math.floor(x / y) * y, pow: (x, y) => x ** y, unm: (x) => -x,
};
function $arith(event, a, b) {
  const x = $tonum(a), y = $tonum(b);
  if (x !== undefined && y !== undefined) return $arithOps[event](x, y);
  const name = "__" + event;
  let h = $meta(a, name);
  if (h === undefined) h = $meta(b, name);
  if (h === undefined) {
    if (x === undefined) $operandError("perform arithmetic on", 1, a);
    $operandError("perform arithmetic on", 2, b);
  }
  const v = h(a, b);
  $n = 1;
  return v;
}
function $cat(a, b) {
  const ta = typeof a, tb = typeof b;
  if ((ta === "string" || ta === "number") && (tb === "string" || tb === "number")) {
    return (ta === "number" ? $numstr(a) : a) + (tb === "number" ? $numstr(b) : b);
  }
  let h = $meta(a, "__concat");
  if (h === undefined) h = $meta(b, "__concat");
  if (h === undefined) {
    if (ta === "string" || ta === "number") $operandError("concatenate", 1, b);
    $operandError("concatenate", 0, a);
  }
  const v = h(a, b);
  $n = 1;
  return v;
}
function $compareError(a, b) {
  const ta = $type(a), tb = $type(b);
  $err(ta === tb ? "attempt to compare two " + ta + " values" : "attempt to compare " + ta + " with " + tb);
}
function $order(a, b, event) {
  const h = $meta(a, event);
  if (h !== undefined && h === $meta(b, event)) { const v = h(a, b); $n = 1; return $truthy(v); }
  return undefined;
}
function $lt(a, b) {
  const ta = typeof a;
  if (ta === typeof b && (ta === "number" || ta === "string")) return a < b;
  const v = $order(a, b, "__lt");
  return v === undefined ? $compareError(a, b) : v;
}
function $le(a, b) {
  const ta = typeof a;
  if (ta === typeof b && (ta === "number" || ta === "string")) return a <= b;
  const v = $order(a, b, "__le");
  if (v !== undefined) return v;
  const w = $order(b, a, "__lt");
  return w === undefined ? $compareError(a, b) : !w;
}
function $eq(a, b) {
  if (a === null || b === null) return false;
  const h = $meta(a, "__eq");
  if (h === undefined || h !== $meta(b, "__eq")) return false;
  const v = h(a, b);
  $n = 1;
  return $truthy(v);
}
function $len(v) {
  if (typeof v === "string") return v.length;
  if (typeof v !== "object") $operandError("get length of", 0, v);
  let n = v[$N];
  if (n === undefined) n = 0;
  if (n > 0 && v[n] === undefined) {
    do n--; while (n > 0 && v[n] === undefined);
  } else {
    while (v[n + 1] !== undefined) n++;
  }
  v[$N] = n;
  return n;
}
function $setBorder(t, n) { t[$N] = n; }

// ---- multi-value helpers -----------------------------------------------------------------
function $results(list) { $r = list; $n = list.length; return list[0]; }

// ---- base library ------------------------------------------------------------------------
let $out = "";
function $write(s) { $out += s; if ($out.length > 65536) $flush(); }
function $flush() { if ($out.length > 0) { $fs.writeSync(1, Buffer.from($out, "latin1")); $out = ""; } }
function print(...a) {
  let line = "";
  for (let i = 0; i < a.length; i++) { if (i > 0) line += "\t"; line += $tostr(a[i]); }
  $write(line + "\n");
}
function type(v) { return $type(v); }
function tostring(v) {
  if (v === undefined) $argAny(1, arguments.length);
  return $tostr(v);
}
function tonumber(v, base) {
  if (v === undefined) $argAny(1, arguments.length);
  if (base === undefined || base === 10) return $tonum(v);
  const s = String(v).trim().toLowerCase();
  let neg = false, i = 0, n = 0;
  if (s[0] === "-") { neg = true; i = 1; }
  if (i >= s.length) return undefined;
  for (; i < s.length; i++) {
    const c = s.charCodeAt(i);
    const d = c >= 48 && c <= 57 ? c - 48 : c >= 97 && c <= 122 ? c - 87 : 99;
    if (d >= base) return undefined;
    n = n * base + d;
  }
  return neg ? -n : n;
}
function assert(v, message, ...rest) {
  if (v === undefined || v === false) {
    if (process.env.QUENCH_LUA_TRACE) throw new Error(message === undefined ? "assertion failed!" : $tostr(message));
    if (message === undefined) $err("assertion failed!");
    if (typeof message === "string" || typeof message === "number") $err(message);
    $raise(message);
  }
  return message === undefined && rest.length === 0 ? v : $results([v, message, ...rest]);
}
// A string or number message is prefixed with the position of the function at `level`.
function error(value, level) {
  level = level === undefined ? 1 : $tonum(level);
  if ((typeof value === "string" || typeof value === "number") && level > 0) {
    value = $where($raiseFrames(level)[level]) + $tostr(value);
  } else if ($xpcalls > 0) $raiseFrames(0);
  $raise(value);
}
function $errorValue(e) { return e instanceof Error ? $hostErrorValue(e) : e; }
function pcall(f, ...a) {
  try {
    const v = f(...a);
    const list = $n === 1 ? [true, v] : [true, ...$r];
    return $results(list);
  } catch (e) {
    return $results([false, $errorValue(e)]);
  }
}
// While any xpcall runs, host errors keep their whole stack for its handler (`$handle`).
function xpcall(f, handler, ...a) {
  const limit = Error.stackTraceLimit;
  $xpcalls++;
  Error.stackTraceLimit = Infinity;
  try {
    const v = f(...a);
    return $results($n === 1 ? [true, v] : [true, ...$r]);
  } catch (e) {
    let h = "error in error handling";
    try { h = $handle(handler, e); } catch (_) {}
    return $results([false, h]);
  } finally {
    if (--$xpcalls === 0) Error.stackTraceLimit = limit;
  }
}
function select(n, ...a) {
  if (n === "#") return a.length;
  n = $tonum(n);
  if (n < 0) n = a.length + n; else n = n - 1;
  return $results(a.slice(n));
}
function unpack(t, i, j) {
  i = i === undefined ? 1 : i;
  j = j === undefined ? $len(t) : j;
  const list = [];
  for (let k = i; k <= j; k++) list.push(t[k]);
  return $results(list);
}
function rawget(t, k) {
  if (!$keyed(k)) { const m = $hmap(t, false); return m === undefined ? undefined : m.get(k); }
  return $hasOwn.call(t, k) ? t[k] : undefined;
}
function rawset(t, k, v) {
  if (!$keyed(k)) { const m = $hmap(t, true); if (v === undefined) m.delete(k); else m.set(k, v); return t; }
  Object.defineProperty(t, k, {value: v, writable: true, enumerable: true, configurable: true});
  return t;
}
function rawequal(a, b) { return a === b; }
function rawlen(v) { return $len(v); }
// The traversal `next` last continued: its table, key snapshot and position, so a walk that
// passes back the key it was given steps in O(1).
let $walkT, $walkKeys, $walkAt = 0;
function next(t, k) {
  let i = 0;
  if (k === undefined) {
    $walkT = t; $walkKeys = $keys(t);
  } else if (t === $walkT && $walkKeys[$walkAt] === k) {
    i = $walkAt + 1;
  } else {
    $walkT = t; $walkKeys = $keys(t);
    i = $walkKeys.indexOf(k) + 1;
    if (i === 0) $err("invalid key to 'next'");
  }
  const ks = $walkKeys;
  for (; i < ks.length; i++) {
    const v = $pv(t, ks[i]);
    if (v !== undefined) { $walkAt = i; return $results([ks[i], v]); }
  }
  $walkT = undefined;
  return undefined;
}
function $fornum(v, what) {
  const n = typeof v === "number" ? v : $tonum(v);
  if (n === undefined) $err("'for' " + what + " value must be a number");
  return n;
}
const $next = next;
function $inext(t, i) {
  i = i + 1;
  const v = t[i];
  if (v === undefined) return undefined;
  return $results([i, v]);
}
function ipairs(t) { return $results([$inext, t, 0]); }
function pairs(t) {
  const h = $meta(t, "__pairs");
  if (h !== undefined) { const f = h(t); return f; }
  return $results([$next, t, undefined]);
}

// ---- modules -------------------------------------------------------------------------------
// The program's own module files (`lib.rs`), and `package.loaded` (`prelude_package.js`).
const $modules = {__proto__: null};
const $loaded = {__proto__: null};
