// ---- error messages and positions (manual 2.7, `ldebug.c`, `lauxlib.c`) ---------------------
// A raise site reads the stack once, for the position ("chunk:line: ") and the name of the
// variable involved; a program pays only when it raises.

// Raw frames read to find an error's position: the library helpers between a raise and the
// Lua function that caused it are fewer.
const $HELPER_FRAMES = 16;
// An xpcall handler runs where the error was raised (`ldo.c` luaG_errormsg): while one runs, the
// stack it sees is its own frames above the xpcall, then the frames the error was raised in.
let $xpcalls = 0, $handlerFrames;
// The last error a raise site threw and, inside an xpcall, the whole stack it was thrown from.
let $raised, $raisedStack;
// The frames a debug function sees.
function $stackNow(limit) {
  const frames = $visibleFrames($captureStack(limit));
  if ($handlerFrames === undefined) return frames;
  const at = frames.findIndex((frame) => frame.name === "xpcall");
  return frames.slice(0, at).concat($handlerFrames);
}
// The frames at a raise site up to the caller of the function `levels` out, which is all a raise
// reads (`$raiser`, `error`); inside an xpcall the whole stack is kept for its handler.
function $raiseFrames(levels) {
  const stack = $captureStack($xpcalls > 0 ? Infinity : $HELPER_FRAMES + levels);
  if ($xpcalls > 0) $raisedStack = stack;
  return $visibleFrames(stack, levels + 2);
}
function $raise(value) { $raised = value; throw value; }
// Call an xpcall handler with the error `e`, at the frames it was raised in.
function $handle(handler, e) {
  const stack = e instanceof Error ? e.stack : e === $raised ? $raisedStack : undefined;
  const saved = $handlerFrames;
  $handlerFrames = stack === undefined ? undefined : $visibleFrames(stack);
  try { $n = 1; return handler($errorValue(e)); }
  finally { $handlerFrames = saved; $n = 1; }
}

// `luaL_where`: "chunk:line: " of a Lua frame, nothing for a library frame.
function $where(frame) {
  if ($luaFrame(frame) === undefined) return "";
  const desc = frame.map.fDesc[frame.func];
  return $chunkid($chunkName(desc[0])) + ":" + $lineAt(frame.map, frame.at, frame.func) + ": ";
}
// The Lua frame an error raised by the library belongs to: the frame running the operation, or
// the caller of the library function that raised it.
function $raiser(frames) {
  if (frames[0] !== undefined && frames[0].map === undefined) return frames[1];
  return frames[0];
}
// `luaG_typeerror`: "attempt to <verb> [namewhat 'name' ](a <type> value)".
function $typeError(verb, name, type) {
  if (name === undefined) return "attempt to " + verb + " a " + type + " value";
  return "attempt to " + verb + " " + name[0] + " '" + name[1] + "' (a " + type + " value)";
}
// An operand error ("attempt to perform arithmetic on local 'x' (a nil value)") for operand
// `index` of the library call running it.
function $operandError(verb, index, value) {
  const frames = $raiseFrames(0), lua = $luaFrame(frames[0]);
  const name = lua === undefined ? undefined : $operandAt(lua, index);
  $raise($where($raiser(frames)) + $typeError(verb, name, $type(value)));
}
// Numbers and booleans index nothing: a read of a property their host prototype lacks is Lua's
// "attempt to index" error, raised from the prototype's own prototype. The host's methods stay
// readable, and an ordinary program never reads a missing one, so nothing else pays.
function $indexError(value) {
  const frames = $raiseFrames(0), lua = $luaFrame(frames[0]);
  $raise($where($raiser(frames)) + $typeError("index", lua === undefined ? undefined : $indexedAt(lua), $type(value)));
}
const $unindexable = new Proxy({__proto__: null}, {
  get(_, key, receiver) { return typeof key === "symbol" ? undefined : $indexError(receiver); },
});
Object.setPrototypeOf(Number.prototype, $unindexable);
Object.setPrototypeOf(Boolean.prototype, $unindexable);
// `luaL_argerror`: "bad argument #n to 'name' (message)", the name read at the call site; a
// method call does not count its receiver.
function $argError(n, message) {
  const site = $raiser($raiseFrames(0)), lua = $luaFrame(site);
  const name = lua === undefined ? undefined : $calleeAt(lua);
  const method = name !== undefined && name[0] === "method";
  if (method && n === 1) $raise($where(site) + "calling '" + name[1] + "' on bad self (" + message + ")");
  const shown = method ? n - 1 : n;
  $raise($where(site) + "bad argument #" + shown + " to '" + (name === undefined ? "?" : name[1]) + "' (" + message + ")");
}
// `luaL_checknumber` for argument `n` of a call that passed `count` arguments.
function $argNumber(v, n, count) {
  const x = $tonum(v);
  if (x === undefined) $argError(n, "number expected, got " + (count < n ? "no value" : $type(v)));
  return x;
}
// `luaL_checklstring` for argument `n`: a string, or a number in its string form.
function $argString(v, n) {
  if (typeof v === "string") return v;
  if (typeof v === "number") return $numstr(v);
  return $argError(n, "string expected, got " + $type(v));
}
// `luaL_checkany`.
function $argAny(n, count) { if (count < n) $argError(n, "value expected"); }
// The Lua message of a host error thrown while running lowered code.
function $hostErrorValue(e) {
  const frames = $visibleFrames(e.stack), site = $luaFrame(frames[0]);
  if (e instanceof RangeError) return $where($raiser(frames)) + "stack overflow";
  if (site === undefined || !(e instanceof TypeError)) return e.message;
  if (e.message.endsWith(" is not a function")) {
    const name = $calleeAt(site);
    const type = name !== undefined && name[0] === "global" ? $type($G[name[1]]) : "nil";
    return $where(site) + $typeError("call", name, type);
  }
  if (/^Cannot (read|set) properties of/.test(e.message)) {
    return $where(site) + $typeError("index", $indexedAt(site), "nil");
  }
  const store = /^Cannot create property .* on (number|boolean) /.exec(e.message);
  if (store !== null) return $where(site) + $typeError("index", $indexedAt(site), store[1]);
  return $where(site) + e.message;
}
