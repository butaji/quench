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
Object.assign($G, {getfenv, setfenv});
