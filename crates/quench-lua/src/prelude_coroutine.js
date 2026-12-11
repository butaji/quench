// ---- coroutines: a thread drives the generator twin of its body (emit/twin.rs) -------------
// A thread is a symbol (Lua type "thread"); its state lives in `$threads`. Its status is the
// lifecycle "suspended" -> "running" (-> "normal" while it resumes another) -> "suspended" on a
// yield, or "dead" on return or error.
const $Y = Symbol("lua.twin");
function $twin(f, generator) { f[$Y] = generator; return f; }
const $threads = new WeakMap();
// The running thread; undefined while the main program runs.
let $running;
function $threadState(co, fname) {
  const state = $threads.get(co);
  if (state === undefined) $err("bad argument #1 to '" + fname + "' (coroutine expected)");
  return state;
}
// A body without a twin (a library function) runs to completion on the first resume.
function* $plainBody(f, args) { return f(...args); }
function $start(body, args) {
  const twin = body[$Y];
  return twin === undefined ? $plainBody(body, args) : twin(...args);
}
function $setStatus(co, status) { if (co !== undefined) $threads.get(co).status = status; }
// One resume: `[true, ...values yielded or returned]`, or `[false, error]`.
function $resumeList(co, args) {
  const state = $threadState(co, "resume");
  if (state.status !== "suspended") return [false, "cannot resume " + state.status + " coroutine"];
  const caller = $running;
  $setStatus(caller, "normal");
  state.status = "running";
  $running = co;
  const outer = $enterThread(state);
  let list;
  try {
    const step = state.gen === undefined ? (state.gen = $start(state.body, args)).next() : state.gen.next(args);
    state.status = step.done ? "dead" : "suspended";
    list = !step.done ? [true, ...step.value] : $n === 1 ? [true, step.value] : [true, ...$r];
  } catch (e) {
    state.status = "dead";
    list = [false, $errorValue(e)];
  }
  $leaveThread(state, outer);
  $running = caller;
  $setStatus(caller, "running");
  return list;
}
// A thread owns its global table (`$genv`, the creator's at creation) and the environment
// frames of its suspended functions (`prelude_lib.js` `$frames`): entering moves them in above
// the resumer's, leaving moves them out. Returns what leaving restores.
function $enterThread(state) {
  const outer = {genv: $genv, base: $frameBase};
  $genv = state.genv;
  $frameBase = $frames.length;
  if (state.frames.length !== 0) $frames.push(...state.frames);
  return outer;
}
function $leaveThread(state, outer) {
  state.genv = $genv;
  state.frames = $frames.length > $frameBase ? $frames.splice($frameBase) : $none;
  $genv = outer.genv;
  $frameBase = outer.base;
}
function $create(f) {
  if (typeof f !== "function") $err("bad argument #1 to 'create' (Lua function expected)");
  const co = Symbol("thread");
  $threads.set(co, {status: "suspended", body: f, gen: undefined, genv: $genv, frames: $none});
  return co;
}
// A yield reached as a plain call: no twin frame leads from a resume to it (Lua 5.1 reports the
// main program alike).
function $yield() { $err("attempt to yield across metamethod/C-call boundary"); }
$yield[$Y] = function* (...values) { return $results(yield values); };
const $coroutine = {__proto__: null,
  create: $create,
  resume: (co, ...args) => $results($resumeList(co, args)),
  yield: $yield,
  status: (co) => $threadState(co, "status").status,
  running: () => $running,
  wrap: (f) => {
    const co = $create(f);
    return (...args) => {
      const list = $resumeList(co, args);
      if (list[0] === false) throw list[1];
      return $results(list.slice(1));
    };
  },
};
$G.coroutine = $coroutine;
$loaded.coroutine = $coroutine;
