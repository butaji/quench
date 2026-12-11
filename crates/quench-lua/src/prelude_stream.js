// ---- streams: liolib.c's FILE* over the host's synchronous fs -------------------------------
// A stream buffers bytes (latin1 strings) between Lua and a device. A device kind moves bytes
// at a position: seekable devices take the stream's explicit offset `pos`, the others read
// and write at their own point (`pos` null).
const $BUFSIZ = 8192; // glibc's BUFSIZ: the default stream buffer and read-ahead chunk
const $V_NO = 0, $V_LINE = 1, $V_FULL = 2;
const $vbufModes = {__proto__: null, no: $V_NO, line: $V_LINE, full: $V_FULL};
// strerror texts the host's error messages do not spell as C does.
const $strerror = {__proto__: null,
  EBADF: "Bad file descriptor", EEXIST: "File exists", EINVAL: "Invalid argument",
  EISDIR: "Is a directory", ESPIPE: "Illegal seek",
};
// An error the C library would report itself, in the shape of the host's system errors.
function $sysError(code) { return {code}; }
function $errnoText(e) {
  const known = $strerror[e.code];
  if (known !== undefined) return known;
  const text = String(e.message).replace(/^[A-Z]+: /, "").replace(/, \w+ .*$/, "");
  return text.charAt(0).toUpperCase() + text.slice(1);
}
// The message of host error `e` as liolib words it, prefixed with `name` if given; anything
// that is not a system error is rethrown.
function $ioMessage(e, name) {
  if (typeof e !== "object" || e === null || e.code === undefined) throw e;
  const text = $errnoText(e);
  return name === undefined ? text : name + ": " + text;
}
// `nil, message, errno`: liolib's `pushresult` failure.
function $ioFail(e, name) {
  const message = $ioMessage(e, name);
  return $results([undefined, message, require("os").constants.errno[e.code]]);
}

function $readBytes(fd, n, pos) {
  const b = Buffer.allocUnsafe(n);
  let got;
  try { got = $fs.readSync(fd, b, 0, n, pos); } catch (e) { if (e.code === "EOF") return ""; throw e; }
  return b.toString("latin1", 0, got);
}
const $fdKind = {
  read: (d, n, pos) => $readBytes(d.fd, n, pos),
  write: (d, s, pos) => { $fs.writeSync(d.fd, Buffer.from(s, "latin1"), 0, s.length, d.append ? null : pos); },
  size: (d) => $fs.fstatSync(d.fd).size,
  sync: () => {},
  close: (d) => { $fs.closeSync(d.fd); },
};
// stdin and stderr: descriptors the program does not own, so `close` refuses them.
const $stdKind = {...$fdKind, close: null};
// stdout shares the base library's output buffer with `print`.
const $stdoutKind = {...$stdKind, write: (d, s) => $write(s), sync: () => $flush()};
// `io.popen(cmd, "r")`: the command's whole output, captured when it is opened.
const $pipeInKind = {
  read: (d, n) => { const s = d.text.substr(d.at, n); d.at += s.length; return s; },
  sync: () => {},
  close: () => {},
};
// `io.popen(cmd, "w")`: the command runs on close with everything written as its input.
const $pipeOutKind = {
  write: (d, s) => { d.text += s; },
  sync: () => {},
  close: (d) => { $flushAll(); $shell(d.command, ["pipe", "inherit", "inherit"], d.text); },
};
// `system`: run `command` under the shell, its input `input` when stdin is a pipe.
function $shell(command, stdio, input) {
  const options = {stdio, input: input === undefined ? undefined : Buffer.from(input, "latin1")};
  return require("child_process").spawnSync("/bin/sh", ["-c", command], options);
}

// Streams with buffered output not yet given to their device; flushed at exit as C's `exit` does.
const $dirty = new Set();
function $stream(kind, dev, pos, readable, writable, vmode) {
  return {kind, dev, pos, readable, writable, vmode, vsize: $BUFSIZ, rbuf: "", rat: 0, wbuf: "", closed: false};
}
function $flushAll() {
  for (const s of $dirty) $streamFlush(s);
  $flush();
}
function $deviceWrite(s, text) {
  s.kind.write(s.dev, text, s.pos);
  if (s.pos !== null) s.pos = s.dev.append ? s.kind.size(s.dev) : s.pos + text.length;
}
function $streamFlush(s) {
  if (s.wbuf.length === 0) return;
  const text = s.wbuf;
  s.wbuf = "";
  $dirty.delete(s);
  $deviceWrite(s, text);
}
// The offset Lua sees: the device position less what is read ahead, plus what is buffered.
function $streamTell(s) { return s.pos - (s.rbuf.length - s.rat) + s.wbuf.length; }
function $streamUnread(s) {
  if (s.pos !== null) s.pos -= s.rbuf.length - s.rat;
  s.rbuf = ""; s.rat = 0;
}
function $streamWrite(s, text) {
  if (s.rat < s.rbuf.length) $streamUnread(s);
  if (s.vmode === $V_NO) { $deviceWrite(s, text); return; }
  s.wbuf += text;
  if (s.wbuf.length >= s.vsize || (s.vmode === $V_LINE && text.indexOf("\n") >= 0)) $streamFlush(s);
  else $dirty.add(s);
}
// Read at least `want` more bytes from the device into the read-ahead; false at end of file.
function $streamFill(s, want) {
  $streamFlush(s);
  if (s.kind === $stdKind && s.dev.fd === 0) $flush();
  const chunk = s.kind.read(s.dev, Math.max(want, $BUFSIZ), s.pos);
  if (chunk.length === 0) return false;
  if (s.pos !== null) s.pos += chunk.length;
  s.rbuf = s.rbuf.slice(s.rat) + chunk;
  s.rat = 0;
  return true;
}
function $streamTake(s, n) {
  const text = s.rbuf.substr(s.rat, n);
  s.rat += text.length;
  return text;
}
function $streamSeek(s, whence, offset) {
  $streamFlush(s);
  const base = whence === "set" ? 0 : whence === "end" ? s.kind.size(s.dev) : $streamTell(s);
  s.rbuf = ""; s.rat = 0;
  s.pos = base + offset;
  return s.pos;
}
function $streamClose(s) {
  if (s.kind.close === null) return $results([undefined, "cannot close standard file"]);
  try {
    $streamFlush(s);
    s.closed = true;
    s.kind.close(s.dev);
  } catch (e) { return $ioFail(e); }
  return true;
}

// ---- read and write formats ------------------------------------------------------------------
function $buffered(s) { return s.rbuf.length - s.rat; }
function $readCount(s, n) {
  while ($buffered(s) < n && $streamFill(s, n - $buffered(s)));
  if (n === 0) return $buffered(s) > 0 || $streamFill(s, 0) ? "" : undefined;
  return $buffered(s) > 0 ? $streamTake(s, n) : undefined;
}
function $readLine(s, keep) {
  let at;
  while ((at = s.rbuf.indexOf("\n", s.rat)) < 0) {
    if (!$streamFill(s, 0)) return $buffered(s) > 0 ? $streamTake(s, $buffered(s)) : undefined;
  }
  const line = s.rbuf.slice(s.rat, keep ? at + 1 : at);
  s.rat = at + 1;
  return line;
}
function $readAll(s) {
  for (let want = $BUFSIZ; $streamFill(s, want); want *= 2);
  return $streamTake(s, $buffered(s));
}
// A numeral as C's `fscanf("%lf")` reads it, after skipping white space.
const $numeralPrefix = /[-+]?(?:0[xX][0-9a-fA-F]+|(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)/y;
const $space = /\s*/y, $numeralRun = /[0-9a-zA-Z.+-]*/y;
// Advance past what `sticky` matches at the read point, reading on while it reaches the end.
function $scan(s, sticky) {
  let end;
  do { sticky.lastIndex = s.rat; sticky.exec(s.rbuf); end = sticky.lastIndex; }
  while (end === s.rbuf.length && $streamFill(s, 0));
  return end;
}
function $readNumber(s) {
  s.rat = $scan(s, $space);
  $scan(s, $numeralRun);
  $numeralPrefix.lastIndex = s.rat;
  const m = $numeralPrefix.exec(s.rbuf);
  if (m === null) return undefined;
  s.rat += m[0].length;
  return $tonum(m[0]);
}
function $readFormat(s, fmt, n) {
  if (typeof fmt === "number") return $readCount(s, fmt);
  const f = typeof fmt === "string" ? fmt.replace(/^\*/, "") : "";
  switch (f[0]) {
    case "n": return $readNumber(s);
    case "l": return $readLine(s, false);
    case "L": return $readLine(s, true);
    case "a": return $readAll(s);
    default: return $argError(n, "invalid format");
  }
}
// liolib's `g_read`: one result per format, stopping at the first that fails; the formats
// are arguments `first`, `first + 1`, ...
function $streamRead(s, fmts, first) {
  if (!s.readable) return $ioFail($sysError("EBADF"));
  const list = [];
  try {
    if (fmts.length === 0) return $readLine(s, false);
    for (let i = 0; i < fmts.length; i++) {
      const v = $readFormat(s, fmts[i], first + i);
      list.push(v);
      if (v === undefined) break;
    }
  } catch (e) { return $ioFail(e); }
  return $results(list);
}
function $streamWriteAll(s, parts, first) {
  if (!s.writable) return $ioFail($sysError("EBADF"));
  try {
    for (let i = 0; i < parts.length; i++) $streamWrite(s, $argString(parts[i], first + i));
  } catch (e) { return $ioFail(e); }
  return true;
}
