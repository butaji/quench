// `node:readline` and `node:readline/promises` over the mini host's pull-based
// input stream: the non-terminal interface a line-oriented program uses. `question`
// writes its query and takes the next line; a line is dispatched to `line` listeners
// as soon as its chunk arrives, so lines that arrive before a listener exists are
// dropped, as Node's non-terminal interface drops them. `history` stays empty, as it
// does for Node's non-terminal input (only terminal keypresses add history).

const LINE_FEED = 10;
const CARRIAGE_RETURN = 13;

function emit(interface_, event, value) {
  const list = interface_._listeners.get(event);
  if (list) for (const listener of [...list]) listener.call(interface_, value);
}

class Interface {
  constructor(options) {
    this.input = options.input;
    this.output = options.output;
    this.completer = options.completer;
    this.terminal = false;
    this.history = [];
    this._prompt = "> ";
    this._buffer = "";
    this._eof = false;
    this._closed = false;
    this._question = null;
    this._pumping = false;
    this._listeners = new Map();
  }
  on(event, listener) {
    if (!this._listeners.has(event)) this._listeners.set(event, []);
    this._listeners.get(event).push(listener);
    if (event === "line") Promise.resolve().then(() => this._pump());
    return this;
  }
  addListener(event, listener) { return this.on(event, listener); }
  once(event, listener) {
    const interface_ = this;
    const wrapper = function (value) {
      interface_.removeListener(event, wrapper);
      listener.call(interface_, value);
    };
    return this.on(event, wrapper);
  }
  removeListener(event, listener) {
    const list = this._listeners.get(event);
    if (list) {
      const at = list.indexOf(listener);
      if (at >= 0) list.splice(at, 1);
    }
    return this;
  }
  off(event, listener) { return this.removeListener(event, listener); }
  setPrompt(prompt) { this._prompt = prompt; }
  getPrompt() { return this._prompt; }
  prompt() { if (!this._closed) this.output.write(this._prompt); }
  close() {
    if (this._closed) return;
    this._closed = true;
    this._emit("close");
  }
  question(query, callback) {
    const asked = this._ask(query);
    if (typeof callback === "function") {
      asked.then(callback);
      return undefined;
    }
    return asked;
  }
  _ask(query) {
    return new Promise((resolve) => {
      this.output.write(query);
      if (this._closed) {
        resolve(null);
        return;
      }
      this._question = resolve;
      while (this._question !== null && !this._closed && !this._eof) this._step();
      if (this._question !== null) {
        const answer = this._question;
        this._question = null;
        answer(null);
      }
    });
  }
  _pump() {
    if (this._pumping || this._closed) return;
    this._pumping = true;
    try {
      while (!this._closed && !this._eof && this._question === null) this._step();
    } finally {
      this._pumping = false;
    }
  }
  _step() {
    const chunk = this.input.read();
    if (chunk === null) {
      this._eof = true;
      if (this._buffer.length > 0) {
        const rest = this._buffer;
        this._buffer = "";
        this._line(rest);
      }
      this._finish();
      return;
    }
    this._buffer += chunk;
    let start = 0;
    for (let at = 0; at < this._buffer.length; at++) {
      if (this._buffer.charCodeAt(at) !== LINE_FEED) continue;
      let line = this._buffer.slice(start, at);
      if (line.length > 0 && line.charCodeAt(line.length - 1) === CARRIAGE_RETURN) line = line.slice(0, -1);
      start = at + 1;
      if (!this._line(line)) return;
    }
    this._buffer = this._buffer.slice(start);
  }
  _line(line) {
    if (this._question !== null) {
      const answer = this._question;
      this._question = null;
      answer(line);
      return !this._closed;
    }
    this._emit("line", line);
    return !this._closed;
  }
  _finish() {
    if (this._closed) return;
    this._closed = true;
    this._emit("close");
  }
  _emit(event, value) { emit(this, event, value); }
}

export function createInterface(options) { return new Interface(options); }
export default { createInterface };
