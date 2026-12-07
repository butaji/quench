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
// The one-argument functions take a number, or a string that converts to one (`luaL_checknumber`).
const $math = {__proto__: null,
  floor(x) { return typeof x === "number" ? Math.floor(x) : Math.floor($argNumber(x, 1, arguments.length)); },
  ceil(x) { return typeof x === "number" ? Math.ceil(x) : Math.ceil($argNumber(x, 1, arguments.length)); },
  abs(x) { return typeof x === "number" ? Math.abs(x) : Math.abs($argNumber(x, 1, arguments.length)); },
  sqrt(x) { return typeof x === "number" ? Math.sqrt(x) : Math.sqrt($argNumber(x, 1, arguments.length)); },
  sin(x) { return typeof x === "number" ? Math.sin(x) : Math.sin($argNumber(x, 1, arguments.length)); },
  cos(x) { return typeof x === "number" ? Math.cos(x) : Math.cos($argNumber(x, 1, arguments.length)); },
  tan(x) { return typeof x === "number" ? Math.tan(x) : Math.tan($argNumber(x, 1, arguments.length)); },
  asin(x) { return typeof x === "number" ? Math.asin(x) : Math.asin($argNumber(x, 1, arguments.length)); },
  acos(x) { return typeof x === "number" ? Math.acos(x) : Math.acos($argNumber(x, 1, arguments.length)); },
  exp(x) { return typeof x === "number" ? Math.exp(x) : Math.exp($argNumber(x, 1, arguments.length)); },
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
function $compileLua(source, name, chunk) {
  if ($luac === undefined) {
    const bytes = $fs.readFileSync($luacPath);
    $luac = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports;
  }
  const n = source.length;
  const at = $luac.alloc(n);
  const input = new Uint8Array($luac.memory.buffer, at, n);
  for (let i = 0; i < n; i++) input[i] = source.charCodeAt(i);
  $luac.compile(chunk << $MODE_BITS | $modes);
  const out = new Uint8Array($luac.memory.buffer, $luac.result_ptr(), $luac.result_len());
  let text = "";
  for (let i = 0; i < out.length; i += 8192) text += String.fromCharCode.apply(null, out.subarray(i, i + 8192));
  if ($luac.result_ok() === 1) return {ok: true, text};
  return {ok: false, text: $chunkid(name) + ":" + text};
}
// Direct eval: a compiled chunk refers to the library's bindings in this scope.
function $evalChunk(js, chunk) { return eval("(" + js + ")" + $CHUNK_URL + chunk); }
function loadstring(source, chunkname) {
  source = $tostr(source);
  if (source.startsWith($DUMP_SIGNATURE)) return $undump(source);
  const name = chunkname === undefined ? source : $tostr(chunkname);
  const chunk = $chunks.length;
  const compiled = $compileLua(source, name, chunk);
  if (!compiled.ok) return $results([undefined, compiled.text]);
  const fn = $evalChunk(compiled.text, chunk);
  $register(fn, name);
  return fn;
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
  loadstring, load, loadfile, dofile,
  gcinfo: () => process.memoryUsage().heapUsed / 1024,
  newproxy: (meta) => { const u = {__proto__: null}; if (meta === true) u[$M] = {__proto__: null}; else if (meta) u[$M] = meta[$M]; return u; },
});
