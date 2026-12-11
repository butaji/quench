// ---- file handles: userdata whose payload is a stream -----------------------------------------
const $METHOD_ARG = 2; // a method's first argument after the handle
function $lineIterator(s, closeAtEnd) {
  return () => {
    if (s.closed) $err("file is already closed");
    const line = $readLine(s, false);
    if (line === undefined && closeAtEnd) $streamClose(s);
    return line;
  };
}
function $fileSeek(f, whence, offset) {
  const s = $openStream(f);
  whence = whence === undefined ? "cur" : $argString(whence, 2);
  if (whence !== "set" && whence !== "cur" && whence !== "end") $argError(2, "invalid option '" + whence + "'");
  if (s.pos === null) return $ioFail($sysError("ESPIPE"));
  try { return $streamSeek(s, whence, offset === undefined ? 0 : $tonum(offset)); } catch (e) { return $ioFail(e); }
}
function $fileSetvbuf(f, mode, size) {
  const s = $openStream(f);
  const vmode = $vbufModes[mode];
  if (vmode === undefined) $argError(2, "invalid option '" + $tostr(mode) + "'");
  try { $streamFlush(s); } catch (e) { return $ioFail(e); }
  s.vmode = vmode;
  s.vsize = size === undefined ? $BUFSIZ : $tonum(size);
  return true;
}
const $fileMethods = {__proto__: null,
  close: (f) => $streamClose($openStream(f)),
  flush: (f) => {
    const s = $openStream(f);
    try { $streamFlush(s); s.kind.sync(s.dev); } catch (e) { return $ioFail(e); }
    return true;
  },
  lines: (f) => $lineIterator($openStream(f), false),
  read: (f, ...fmts) => $streamRead($openStream(f), fmts, $METHOD_ARG),
  seek: $fileSeek,
  setvbuf: $fileSetvbuf,
  write: (f, ...parts) => $streamWriteAll($openStream(f), parts, $METHOD_ARG),
};
const $fileMeta = {__proto__: null,
  __index: $fileMethods,
  __tostring: (f) => f[$U].closed ? "file (closed)" : "file (" + $addr(f) + ")",
  // liolib's `io_gc`: the collector closes a handle still open (a standard file stays open).
  __gc: function (f) { const s = $fileStream(f, arguments.length); if (!s.closed) $streamClose(s); },
};
function $file(s) { return $userdata(s, $fileMeta); }
function $isFile(v) { return typeof v === "object" && v !== null && $mtOf(v) === $fileMeta; }
// The stream of handle `f`, argument #1 of the library function running, which got `count`
// arguments (`luaL_checkudata`).
function $fileStream(f, count) {
  if (!$isFile(f)) $argError(1, "FILE* expected, got " + (count === 0 ? "no value" : $type(f)));
  return f[$U];
}
// The open stream of handle `f`.
function $openStream(f) {
  const s = $fileStream(f);
  if (s.closed) $err("attempt to use a closed file");
  return s;
}
function $fdStream(fd, append, readable, writable) {
  const pos = $fs.fstatSync(fd).isFile() ? 0 : null;
  return $stream($fdKind, {fd, append}, pos, readable, writable, $V_FULL);
}
// `fopen`: the first mode letter picks reading, writing or appending; a later `+` adds the other.
function $openFile(name, mode) {
  const first = mode[0], plus = mode.indexOf("+", 1) > 0;
  if (first !== "r" && first !== "w" && first !== "a") throw $sysError("EINVAL");
  const fd = $fs.openSync(name, plus ? first + "+" : first);
  return $file($fdStream(fd, first === "a", first === "r" || plus, first !== "r" || plus));
}
const $TMPNAME_PREFIX = "/tmp/lua_"; // luaconf.h's `lua_tmpnam` template, less its XXXXXX
const $TMPNAME_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const $TMPNAME_SUFFIX = 6;
// `mkstemp`: a fresh file created exclusively under a random name, opened with `flags`.
function $mkstemp(flags) {
  for (;;) {
    let name = $TMPNAME_PREFIX;
    for (let i = 0; i < $TMPNAME_SUFFIX; i++) name += $TMPNAME_ALPHABET[Math.floor(Math.random() * $TMPNAME_ALPHABET.length)];
    try { return {name, fd: $fs.openSync(name, flags)}; } catch (e) { if (e.code !== "EEXIST") throw e; }
  }
}

// ---- the io library ---------------------------------------------------------------------------
const $stdin = $file($stream($stdKind, {fd: 0, append: false}, null, true, false, $V_FULL));
const $stdout = $file($stream($stdoutKind, {fd: 1, append: false}, null, false, true, $V_NO));
const $stderr = $file($stream($stdKind, {fd: 2, append: false}, null, false, true, $V_NO));
// The default input and output files (liolib's IO_INPUT and IO_OUTPUT).
const $ioDefault = {__proto__: null, input: $stdin, output: $stdout};
function $defaultStream(which) {
  const s = $ioDefault[which][$U];
  if (s.closed) $err("standard " + which + " file is closed");
  return s;
}
// `io.input`/`io.output`: make `f`, a handle or a name opened in `mode`, the default `which` file.
function $setDefault(which, mode, f) {
  if (typeof f === "string" || typeof f === "number") {
    const name = $tostr(f);
    try { $ioDefault[which] = $openFile(name, mode); } catch (e) { $argError(1, $ioMessage(e, name)); }
  } else if (f !== undefined) {
    $openStream(f);
    $ioDefault[which] = f;
  }
  return $ioDefault[which];
}
function $ioLines(name) {
  if (name === undefined) return $lineIterator($openStream($ioDefault.input), false);
  name = $argString(name, 1);
  let f;
  try { f = $openFile(name, "r"); } catch (e) { $argError(1, $ioMessage(e, name)); }
  return $lineIterator(f[$U], true);
}
function $popen(command, mode) {
  command = $argString(command, 1);
  $flushAll();
  if (mode === "w") return $file($stream($pipeOutKind, {command, text: ""}, null, false, true, $V_FULL));
  const text = $shell(command, ["inherit", "pipe", "inherit"]).stdout.toString("latin1");
  return $file($stream($pipeInKind, {text, at: 0}, null, true, false, $V_FULL));
}
function $tmpfile() {
  try {
    const {name, fd} = $mkstemp("wx+");
    $fs.unlinkSync(name);
    return $file($fdStream(fd, false, true, true));
  } catch (e) { return $ioFail(e); }
}
const $io = {__proto__: null,
  close: (f) => f === undefined ? $streamClose($defaultStream("output")) : $fileMethods.close(f),
  flush: () => $fileMethods.flush($ioDefault.output),
  input: (f) => $setDefault("input", "r", f),
  output: (f) => $setDefault("output", "w", f),
  lines: $ioLines,
  open: (name, mode) => {
    name = $argString(name, 1);
    try { return $openFile(name, mode === undefined ? "r" : $argString(mode, 2)); } catch (e) { return $ioFail(e, name); }
  },
  popen: $popen,
  read: (...fmts) => $streamRead($defaultStream("input"), fmts, 1),
  tmpfile: $tmpfile,
  type: (v) => $isFile(v) ? (v[$U].closed ? "closed file" : "file") : undefined,
  write: (...parts) => $streamWriteAll($defaultStream("output"), parts, 1),
  stdin: $stdin, stdout: $stdout, stderr: $stderr,
};
$G.io = $loaded.io = $io;
