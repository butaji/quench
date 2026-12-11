// ---- debug information (manual 5.9) --------------------------------------------------------
// Derived from the lowered text, and only when a program asks (`debug`, error messages): every
// lowered function opens with its descriptor comment (`@F` chunk linedefined lastlinedefined
// first-slot nups) and every statement with its source line (`@N`). A stack frame's position in
// that text is the call or operation it is executing; nothing is recorded while code runs.

// The chunk table: per chunk index, a file chunk's name, or a loaded chunk's function held
// weakly (its name in `$loadedNames`), so a program that loads many chunks keeps none alive.
const $chunks = [];
const $loadedNames = new WeakMap();
// A descriptor's opening, split so the library's own text never contains it.
const $DESCRIPTOR = "/*@" + "F";
const $CHUNK_FILE = "lua-chunk-", $CHUNK_URL = "\n//# sourceURL=" + $CHUNK_FILE;
const $FRAME = /^\s+at (?:(.*) \()?(.*):(\d+):(\d+)\)?$/;
// `ldblib.c` LEVELS1 and LEVELS2: a long traceback shows its first and last levels.
const $TRACE_HEAD = 12, $TRACE_TAIL = 10;

// `lobject.c` `luaO_chunkid` with `LUA_IDSIZE` 60: `=name` verbatim, `@file` as a file name
// (its last part when long), else the source's first line as `[string "..."]`.
const $ID_SIZE = 60, $FILE_ROOM = $ID_SIZE - " '...' ".length - 1, $STRING_ROOM = $ID_SIZE - " [string \"...\"] ".length - 1;
function $chunkid(name) {
  if (name[0] === "=") return name.slice(1, $ID_SIZE);
  if (name[0] === "@") return name.length - 1 > $FILE_ROOM ? "..." + name.slice(name.length - $FILE_ROOM) : name.slice(1);
  const line = /^[^\n\r]*/.exec(name)[0].slice(0, $STRING_ROOM);
  return "[string \"" + (line.length < name.length ? line + "..." : line) + "\"]";
}
function $register(fn, name) {
  $loadedNames.set(fn, name);
  $chunks.push(new WeakRef(fn));
}
function $chunkFunction(id) { const c = $chunks[id]; return typeof c === "string" ? undefined : c.deref(); }
function $chunkName(id) {
  if (typeof $chunks[id] === "string") return $chunks[id];
  const fn = $chunkFunction(id);
  return fn === undefined ? "=?" : $loadedNames.get(fn);
}

// ---- the structure of a lowered text: functions (start, end, parent, descriptor), markers ----
function $isIdent(c) { return c !== undefined && /[\w$]/.test(c); }
function $stringEnd(text, i) {
  for (i++; text[i] !== "\""; i++) if (text[i] === "\\") i++;
  return i + 1;
}
function $scanComment(map, i, braces) {
  const end = map.text.indexOf("*/", i);
  if (map.text.startsWith($DESCRIPTOR, i)) {
    braces[braces.length - 1] = map.fStart.length;
    map.fStart.push(i - 1); map.fEnd.push(map.text.length); map.fParent.push(map.open.at(-1) ?? -1);
    map.fDesc.push(map.text.slice(i + $DESCRIPTOR.length, end).split(" ").map(Number));
    map.open.push(map.fStart.length - 1);
  } else if (map.text[i + 2] === "@") {
    map.mAt.push(i); map.mLine.push(+map.text.slice(i + 3, end)); map.mFunc.push(map.open.at(-1) ?? -1);
  }
  return end + 2;
}
function $scanText(text, from) {
  const lineStarts = [0];
  for (let i = text.indexOf("\n"); i >= 0; i = text.indexOf("\n", i + 1)) lineStarts.push(i + 1);
  const map = {text, from, lineStarts, fStart: [], fEnd: [], fParent: [], fDesc: [], mAt: [], mLine: [], mFunc: [], open: []};
  const braces = [];
  for (let i = from; i < text.length;) {
    const c = text[i];
    if (c === "\"") { i = $stringEnd(text, i); continue; }
    if (c === "/" && text[i + 1] === "*") { i = $scanComment(map, i, braces); continue; }
    if (c === "{") braces.push(-1);
    else if (c === "}") { const f = braces.pop(); if (f >= 0) { map.fEnd[f] = i + 1; map.open.pop(); } }
    i++;
  }
  return map;
}
function $lastBefore(sorted, at) {
  let lo = 0, hi = sorted.length;
  while (lo < hi) { const mid = (lo + hi) >> 1; if (sorted[mid] < at) lo = mid + 1; else hi = mid; }
  return lo - 1;
}
// The innermost function containing `at`.
function $funcAt(map, at) {
  let f = $lastBefore(map.fStart, at);
  while (f >= 0 && map.fEnd[f] <= at) f = map.fParent[f];
  return f;
}
// The line of the statement of function `f` that `at` is in.
function $lineAt(map, at, f) {
  for (let m = $lastBefore(map.mAt, at); m >= 0; m--) if (map.mFunc[m] === f) return map.mLine[m];
  return map.fDesc[f][1];
}

// ---- texts and maps, built on first use ------------------------------------------------------
let $mainText, $mainStart, $mainMap;
const $loadedMaps = new WeakMap();
function $mainSource() { return $mainText ??= $fs.readFileSync(__filename, "utf8"); }
// Where the lowered program starts in the main file, as a frame names it (line, column): the
// prelude before it holds library frames, told apart by their positions alone.
function $programStart() {
  if ($mainStart !== undefined) return $mainStart;
  const text = $mainSource(), from = text.indexOf($DESCRIPTOR) - 1;
  let line = 1, start = 0;
  for (let i = text.indexOf("\n"); i >= 0 && i < from; i = text.indexOf("\n", i + 1)) { line++; start = i + 1; }
  return $mainStart = {line, col: from - start + 1};
}
function $beforeProgram(line, col) {
  const start = $programStart();
  return line < start.line || line === start.line && col < start.col;
}
function $mapOfFile(file) {
  if (file === __filename) {
    if ($mainMap === undefined) { const text = $mainSource(); $mainMap = $scanText(text, text.indexOf($DESCRIPTOR) - 1); }
    return $mainMap;
  }
  if (!file.startsWith($CHUNK_FILE)) return undefined;
  const id = +file.slice($CHUNK_FILE.length), fn = $chunkFunction(id);
  if (fn === undefined) return undefined;
  let map = $loadedMaps.get(fn);
  if (map === undefined) {
    map = $scanText("(" + Function.prototype.toString.call(fn) + ")" + $CHUNK_URL + id, 0);
    $loadedMaps.set(fn, map);
  }
  return map;
}

// ---- stack frames: a Lua frame {map, at, func}, a library ("C") frame {name} -------------------
// The Lua name of each library function, by the host name its frames carry (`$require` is
// `require`).
let $libNames;
function $libraryNames() {
  if ($libNames !== undefined) return $libNames;
  $libNames = new Map();
  for (const lib of [$G, ...Object.values($loaded)]) {
    if (typeof lib !== "object") continue;
    for (const k in lib) if (typeof lib[k] === "function" && !$libNames.has(lib[k].name)) $libNames.set(lib[k].name, k);
  }
  return $libNames;
}
function $frameOf(name, file, line, col) {
  if (file === __filename && $beforeProgram(line, col)) {
    const own = $libraryNames().get(name === undefined ? "" : name.slice(name.lastIndexOf(".") + 1));
    return own === undefined ? undefined : {map: undefined, name: own};
  }
  const map = $mapOfFile(file);
  if (map === undefined) return undefined;
  const at = map.lineStarts[line - 1] + col - 1, func = $funcAt(map, at);
  return func < 0 ? undefined : {map, at, func};
}
function $luaFrame(frame) { return frame !== undefined && frame.map !== undefined ? frame : undefined; }
// The innermost `count` frames of a captured stack Lua can see, innermost first.
function $visibleFrames(stack, count = Infinity) {
  const frames = [];
  for (const line of String(stack).split("\n")) {
    if (frames.length === count) break;
    const m = $FRAME.exec(line);
    const frame = m === null ? undefined : $frameOf(m[1], m[2], +m[3], +m[4]);
    if (frame !== undefined) frames.push(frame);
  }
  return frames;
}
function $captureStack(limit) {
  const saved = Error.stackTraceLimit;
  Error.stackTraceLimit = limit;
  const stack = new Error().stack;
  Error.stackTraceLimit = saved;
  return stack;
}

// ---- reading the lowered text at a frame's position ------------------------------------------
function $identEnd(text, at) { while ($isIdent(text[at])) at++; return at; }
// The opening parenthesis matching the closing one before `end`.
function $openParen(text, end) {
  let depth = 0;
  for (let i = end - 1; i >= 0; i--) {
    if (text[i] === "\"") { do i = text.lastIndexOf("\"", i - 1); while (text[i - 1] === "\\"); continue; }
    if (text[i] === ")") depth++;
    else if (text[i] === "(" && --depth === 0) return i;
  }
  return 0;
}
// The start of the operand expression that ends at `end`: a name path, whose head may be a
// parenthesized group.
function $operandStart(text, end) {
  let i = end;
  for (;;) {
    while (i > 0 && ($isIdent(text[i - 1]) || text[i - 1] === ".")) i--;
    if (text[i - 1] !== ")" || (i < end && text[i] !== ".")) return i;
    i = $openParen(text, i);
  }
}
// The end of the expression starting at `at`: the first separator outside brackets.
function $exprEnd(text, at) {
  let depth = 0;
  for (let i = at; i < text.length; i++) {
    const c = text[i];
    if (c === "\"") { i = $stringEnd(text, i) - 1; continue; }
    if (c === "(" || c === "[" || c === "{") depth++;
    else if (c === ")" || c === "]" || c === "}") { if (depth-- === 0) return i; }
    else if ((c === "," || c === ";") && depth === 0) return i;
  }
  return text.length;
}
// The value a temporary was last bound to before `at`, in function `func`, as [start, end].
function $tempValue(map, func, temp, at) {
  const key = temp + " = ";
  for (let i = map.text.lastIndexOf(key, at); i > map.fStart[func]; i = map.text.lastIndexOf(key, i - 1)) {
    if (!$isIdent(map.text[i - 1])) return [i + key.length, $exprEnd(map.text, i + key.length)];
  }
  return undefined;
}
// How Lua names the operand at [start, end) of function `func` (`ldebug.c` getobjname):
// [namewhat, name], or undefined when it is not a variable or a constant field.
function $describe(map, func, start, end) {
  const text = map.text.slice(start, end);
  let m = /^\((\$\d+) = /.exec(text);
  if (m !== null && text.endsWith(")")) return $describe(map, func, start + m[0].length, end - 1);
  // A global reads `$G`, or under environments the running closure's (`emit.rs` `globals`).
  if ((m = /^(?:\$G|\$F\d+(?:\.\$plain)?\.\$env)\.([A-Za-z_]\w*)$/.exec(text)) !== null) return ["global", m[1]];
  if ((m = /^([A-Za-z_]\w*)_(\d+)$/.exec(text)) !== null) return [+m[2] < map.fDesc[func][3] ? "upvalue" : "local", m[1]];
  if (/^\$\d+$/.test(text)) {
    const value = $tempValue(map, func, text, start);
    return value === undefined ? undefined : $describe(map, func, value[0], value[1]);
  }
  if ((m = /^[\w$.]+\.([A-Za-z_]\w*)$/.exec(text)) !== null) return ["field", m[1]];
  return undefined;
}
// The callee of the call a Lua frame is executing: its position is the callee's last name, or
// the call's `(` after a parenthesized callee.
function $calleeAt(frame) {
  const {map, at, func} = frame, text = map.text;
  const open = text[at] === "(";
  const call = open ? at : $identEnd(text, at);
  const grouped = open && text[at - 1] === ")";
  const end = grouped ? at - 1 : call;
  const start = grouped ? $openParen(text, at) + 1 : $operandStart(text, end);
  const dot = text.lastIndexOf(".", end);
  if (dot <= start || !/^\.[A-Za-z_]\w*$/.test(text.slice(dot, end))) return $describe(map, func, start, end);
  const object = text.slice(start, dot);
  const receiver = /^\((\$\d+) = /.exec(object);
  const first = text.slice(call + 1, $exprEnd(text, call + 1));
  if (first === (receiver === null ? object : receiver[1])) return ["method", text.slice(dot + 1, end)];
  return $describe(map, func, start, end);
}
// The object a failed index at a Lua frame's position reads: the position is the key's name, its
// `[`, or a store's `=`.
function $indexedAt(frame) {
  const {map, at, func} = frame, text = map.text;
  let end = at;
  if (text[at] === "=") {
    let target = at;
    while (text[target - 1] === " ") target--;
    end = text[target - 1] === "]" ? text.lastIndexOf("[", target) : text.lastIndexOf(".", target);
  } else if (text[at - 1] === ".") end = at - 1;
  return $describe(map, func, $operandStart(text, end), end);
}
// Operand `index` of the library call (`$arith(event, a, b)`, `$cat(a, b)`, `$len(v)`) a Lua
// frame is executing.
function $operandAt(frame, index) {
  const {map, at, func} = frame, text = map.text;
  let start = text.indexOf("(", at) + 1;
  for (let i = 0; i < index; i++) start = $exprEnd(text, start) + ", ".length;
  return $describe(map, func, start, $exprEnd(text, start));
}

// ---- function and frame information ----------------------------------------------------------
// A function's descriptor [chunk, linedefined, lastlinedefined, first slot, nups], or undefined
// for a library function.
function $descriptor(fn) { return $descriptorOf(Function.prototype.toString.call(fn)); }
function $descriptorOf(text) {
  const at = text.indexOf("{") + 1;
  if (!text.startsWith($DESCRIPTOR, at)) return undefined;
  return text.slice(at + $DESCRIPTOR.length, text.indexOf("*/", at)).split(" ").map(Number);
}
function $sourceInfo(info, desc) {
  if (desc === undefined) {
    Object.assign(info, {source: "=[C]", short_src: "[C]", what: "C", linedefined: -1, lastlinedefined: -1});
    return;
  }
  const source = $chunkName(desc[0]);
  info.source = source; info.short_src = $chunkid(source);
  info.what = desc[1] === 0 ? "main" : "Lua";
  info.linedefined = desc[1]; info.lastlinedefined = desc[2];
}
function $frameInfo(frames, level) {
  const frame = $luaFrame(frames[level]), info = {__proto__: null};
  const desc = frame === undefined ? undefined : frame.map.fDesc[frame.func];
  $sourceInfo(info, desc);
  info.currentline = frame === undefined ? -1 : $lineAt(frame.map, frame.at, frame.func);
  info.nups = frame === undefined ? 0 : desc[4];
  const caller = $luaFrame(frames[level + 1]);
  const name = caller === undefined ? undefined : $calleeAt(caller);
  info.namewhat = name === undefined ? "" : name[0];
  info.name = name === undefined ? undefined : name[1];
  return info;
}
// The lines of a function's own statements, and its `end` (`getinfo` option `L`).
function $activeLines(fn, desc) {
  const map = $scanText(Function.prototype.toString.call(fn), 0);
  const lines = {__proto__: null, [desc[2]]: true};
  for (let m = 0; m < map.mAt.length; m++) if (map.mFunc[m] === 0) lines[map.mLine[m]] = true;
  return lines;
}
// The fields `getinfo` option letters select (`ldebug.c` auxgetinfo).
const $INFO_FIELDS = {S: ["source", "short_src", "what", "linedefined", "lastlinedefined"],
  l: ["currentline"], u: ["nups"], n: ["name", "namewhat"]};
function $selectInfo(info, what) {
  const out = {__proto__: null};
  for (const option of what) for (const field of $INFO_FIELDS[option] ?? []) out[field] = info[field];
  return out;
}
function $functionInfo(fn, what) {
  const desc = $descriptor(fn), info = {__proto__: null, currentline: -1, nups: desc === undefined ? 0 : desc[4], namewhat: ""};
  $sourceInfo(info, desc);
  const out = $selectInfo(info, what);
  if (what.includes("f")) out.func = fn;
  if (what.includes("L") && desc !== undefined) out.activelines = $activeLines(fn, desc);
  return out;
}

// ---- string.dump: a Lua function's lowered text after the binary-chunk signature -------------
const $DUMP_SIGNATURE = "\x1bLua";
// Upvalue accessors of undumped functions: [name, get, set] per upvalue, in order.
const $upvalues = new WeakMap();
function $dump(fn) {
  if (typeof fn !== "function" || $descriptor(fn) === undefined) $err("unable to dump given function");
  return $DUMP_SIGNATURE + Function.prototype.toString.call(fn);
}
// The locals of enclosing functions a lowered function's text names, in order of first use.
function $upvalueNames(text, firstSlot) {
  const names = [];
  for (const m of text.matchAll(/"(?:[^"\\]|\\.)*"|(?<![\w$.])([A-Za-z_]\w*)_(\d+)(?![\w$])/g)) {
    if (m[1] !== undefined && +m[2] < firstSlot && !names.includes(m[0])) names.push(m[0]);
  }
  return names;
}
// `lundump.c`: the dumped function, its upvalues fresh (nil) and reachable by `debug`.
function $undump(binary) {
  const js = binary.slice($DUMP_SIGNATURE.length), desc = $descriptorOf(js);
  if (desc === undefined) return $results([undefined, "bad binary chunk"]);
  const names = $upvalueNames(js, desc[3]);
  const access = names.map((n) => "[\"" + n.slice(0, n.lastIndexOf("_")) + "\", () => " + n + ", ($v) => { " + n + " = $v; }]");
  const declare = names.length === 0 ? "" : "let " + names.join(", ") + "; ";
  const f = eval("(() => { " + declare + "const $f = (" + js + "); $upvalues.set($f, [" + access.join(", ") + "]); return $f; })()");
  // A function lowered with environments opens by entering `$frames` (`emit.rs` `activation`);
  // undumped, it takes the global environment, as a loaded chunk does.
  return js.startsWith("$frames.push(", js.indexOf("*/") + "*/\n".length) ? $closure(f, $genv) : f;
}
function $upvalue(fn, n) {
  const access = typeof fn === "function" ? $upvalues.get(fn) : undefined;
  return access === undefined ? undefined : access[n - 1];
}

// ---- the debug library -----------------------------------------------------------------------
function $traceLine(info) {
  const line = info.short_src + ":" + (info.currentline > 0 ? info.currentline + ":" : "");
  if (info.namewhat !== "") return line + " in function '" + info.name + "'";
  if (info.what === "main") return line + " in main chunk";
  if (info.what === "C") return line + " ?";
  return line + " in function <" + info.short_src + ":" + info.linedefined + ">";
}
// The levels a traceback from `level` shows (`ldblib.c` db_errorfb), -1 for the elision.
function $traceLevels(level, count) {
  const levels = [];
  const elide = count > $TRACE_HEAD + $TRACE_TAIL + 1;
  for (let l = level; l < count; l++) {
    if (elide && l === $TRACE_HEAD) { levels.push(-1); l = count - $TRACE_TAIL - 1; continue; }
    levels.push(l);
  }
  return levels;
}
let $hook;
const $registry = {__proto__: null};
const $debug = {__proto__: null,
  traceback(message, level) {
    if (message !== undefined && typeof message !== "string" && typeof message !== "number") return message;
    const frames = $stackNow(Infinity);
    let out = message === undefined ? "stack traceback:" : $tostr(message) + "\nstack traceback:";
    for (const l of $traceLevels(level === undefined ? 1 : level, frames.length)) {
      out += l < 0 ? "\n\t..." : "\n\t" + $traceLine($frameInfo(frames, l));
    }
    return out;
  },
  getinfo(target, what) {
    what = what === undefined ? "flnSu" : $tostr(what);
    if (typeof target === "function") return $functionInfo(target, what);
    const level = $tonum(target);
    if (level === undefined) $argError(1, "function or level expected");
    const frames = $stackNow(Infinity);
    if (level < 0 || level >= frames.length) return undefined;
    return $selectInfo($frameInfo(frames, level), what);
  },
  // Hooks are kept but never called: the lowered code has no instruction boundaries to stop at.
  sethook(hook, mask, count) { $hook = hook === undefined ? undefined : [hook, mask, count === undefined ? 0 : count]; },
  gethook() { return $hook === undefined ? undefined : $results($hook); },
  getlocal() { return undefined; },
  // Upvalues are reachable in undumped functions only: a closure's captures are the host's.
  getupvalue(fn, n) { const up = $upvalue(fn, n); return up === undefined ? undefined : $results([up[0], up[1]()]); },
  setupvalue(fn, n, v) { const up = $upvalue(fn, n); if (up === undefined) return undefined; up[2](v); return up[0]; },
  getregistry() { return $registry; },
  getmetatable(v) { return typeof v === "object" ? $mtOf(v) : getmetatable(v); },
  setmetatable(v, mt) { return setmetatable(v, mt); },
};
$string.dump = $dump;
$G.debug = $debug;
$loaded.debug = $debug;
