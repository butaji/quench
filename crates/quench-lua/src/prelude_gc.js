// ---- the collector: lgc.c's incremental cycle, modeled over the host heap -------------------
// The host collects on its own schedule and shows no Lua heap or live set, so `collectgarbage`
// reports a model: the memory in use is the live estimate of the last finished cycle plus the
// host heap growth observed since (a host heap that shrank was the host's own collection, which
// the model does not count); a cycle's work is the memory in use, paid in lgc.c's steps.
const $GC_PAUSE = 200, $GC_STEPMUL = 200; // LUAI_GCPAUSE and LUAI_GCMUL, percentages
const $GC_STEP_KB = 1; // GCSTEPSIZE: the allocation debt one step pays
const $GC_FRESH_KB = 20; // the memory a fresh Lua 5.1 state uses
const $PERCENT = 100, $BYTES_PER_KB = 1024;
let $gc;
function $heapKB() { return process.memoryUsage().heapUsed / $BYTES_PER_KB; }
function $gcState() {
  if ($gc === undefined) {
    const host = $heapKB();
    $gc = {host, origin: host, allocated: 0, estimate: $GC_FRESH_KB, work: 0, running: true, pause: $GC_PAUSE, stepmul: $GC_STEPMUL};
  }
  return $gc;
}
function $gcObserve(gc) {
  const host = $heapKB();
  if (host > gc.host) gc.allocated += host - gc.host;
  gc.host = host;
}
// A finished cycle frees everything allocated since the last; when the host lets the program
// collect (`globalThis.gc`), the live estimate is the host heap's growth that survives it.
// Unreachable files cannot be told apart, so the cycle flushes every stream as their
// finalizers would (flushing early is always allowed to a buffered stream).
function $gcFinish(gc) {
  $flushAll();
  if (typeof globalThis.gc === "function") {
    globalThis.gc();
    gc.host = $heapKB();
    gc.estimate = Math.max($GC_FRESH_KB, $GC_FRESH_KB + gc.host - gc.origin);
  }
  gc.allocated = 0;
  gc.work = 0;
}
// The memory in use; a running collector finishes a cycle once it reaches the pause threshold.
function $gcCount(gc) {
  $gcObserve(gc);
  if (gc.running && gc.allocated * $PERCENT >= gc.estimate * (gc.pause - $PERCENT)) $gcFinish(gc);
  return gc.estimate + gc.allocated;
}
// `lua_gc(LUA_GCSTEP, kb)`: steps paying `kb` of debt, each doing `stepmul`% of a step's work;
// true when they finish the cycle.
function $gcStep(gc, kb) {
  $gcObserve(gc);
  if (gc.work <= 0) gc.work = gc.estimate + gc.allocated;
  gc.work -= (Math.floor(kb / $GC_STEP_KB) + 1) * $GC_STEP_KB * gc.stepmul / $PERCENT;
  if (gc.work > 0) return false;
  $gcFinish(gc);
  return true;
}
function $gcSet(gc, key, value) {
  const old = gc[key];
  gc[key] = value === undefined ? 0 : $tonum(value);
  return old;
}
function collectgarbage(option, arg) {
  const gc = $gcState();
  switch (option === undefined ? "collect" : $argString(option, 1)) {
    case "collect": $gcFinish(gc); return 0;
    case "count": return $gcCount(gc);
    case "step": return $gcStep(gc, arg === undefined ? 0 : $tonum(arg));
    case "stop": gc.running = false; return 0;
    case "restart": gc.running = true; return 0;
    case "isrunning": return gc.running;
    case "setpause": return $gcSet(gc, "pause", arg);
    case "setstepmul": return $gcSet(gc, "stepmul", arg);
    default: return $argError(1, "invalid option '" + $tostr(option) + "'");
  }
}
$G.collectgarbage = collectgarbage;
$G.gcinfo = () => Math.floor($gcCount($gcState()));
