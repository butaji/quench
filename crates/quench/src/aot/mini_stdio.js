// The mini host's stdio, in JavaScript over the host's pull-based input chunk
// (`process.stdin.read()`): a flowing input stream with `data`/`end` events, as
// `process.stdin` has for a piped descriptor. A listener attached in one turn sees
// every chunk, because the pump runs as a microtask once the turn's listeners exist.

process.stdin.isTTY = false;
process.stdin.readable = true;
process.stdin.dataListeners = [];
process.stdin.endListeners = [];

function stdinEmit(event, value) {
  const list = event === "data" ? process.stdin.dataListeners : process.stdin.endListeners;
  for (const listener of list) listener.call(process.stdin, value);
}

function stdinEnds() {
  process.stdin.readable = false;
  stdinEmit("end");
}

function stdinPump() {
  while (!process.stdin.ended) {
    const chunk = process.stdin.read();
    if (chunk === null) {
      process.stdin.ended = true;
      stdinEnds();
      return;
    }
    if (process.stdin.dataListeners.length > 0 || process.stdin.endListeners.length > 0) stdinEmit("data", chunk);
  }
}

function stdinFlow() {
  if (process.stdin.flowing) return;
  process.stdin.flowing = true;
  Promise.resolve().then(stdinPump);
}

process.stdin.on = process.stdin.addListener = function (event, listener) {
  if (event === "data") {
    process.stdin.dataListeners.push(listener);
    stdinFlow();
  } else if (event === "end") {
    process.stdin.endListeners.push(listener);
  }
  return process.stdin;
};
process.stdin.once = function (event, listener) {
  const once = function (value) {
    process.stdin.removeListener(event, once);
    listener.call(process.stdin, value);
  };
  return process.stdin.on(event, once);
};
process.stdin.removeListener = function (event, listener) {
  const list = event === "data" ? process.stdin.dataListeners : event === "end" ? process.stdin.endListeners : [];
  const at = list.indexOf(listener);
  if (at >= 0) list.splice(at, 1);
  return process.stdin;
};
process.stdin.off = process.stdin.removeListener;
process.stdin.resume = function () {
  stdinFlow();
  return process.stdin;
};
process.stdin.pause = function () {
  return process.stdin;
};
process.stdin.setEncoding = function () {
  return process.stdin;
};
