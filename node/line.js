// Node's line editor (lib/readline.js, lib/internal/readline) on the small runtime, for a program at a terminal.
// What qc/kernel/js-lib-readline.qc gives as `tty` is all of the machine it needs; it answers the interface that createInterface makes.
(tty, options) => {
  'use strict';
  const { size } = tty, lower = (s) => s[0].toLowerCase() + s.slice(1), known = {};
  const own = {
    MathMaxApply: (xs) => Math.max(...xs), SafeStringIterator: function(s) { return s[Symbol.iterator](); }, SymbolDispose: Symbol.dispose ?? Symbol('dispose'),
  };
  const primordials = new Proxy(own, {
    get(_, name) {
      if (name in own) return own[name];
      const [, of, proto, rest] = /^(Array|Date|Function|Math|Number|Object|Promise|RegExp|String|Symbol)(Prototype)?(.*)$/.exec(name), from = globalThis[of];
      if (rest === '') return own[name] = from;
      if (!proto) { const v = from[lower(rest)]; return own[name] = typeof v === 'function' ? v.bind(from) : v; }
      const f = from.prototype[lower(rest)];
      return own[name] = (self, ...args) => f.apply(self, args);
    },
  });
  function EventEmitter() {}
  Object.assign(EventEmitter.prototype, {
    on(name, f) { this.emit('newListener', name, f); ((this._heard ??= {})[name] ??= []).push(f); return this; },
    once(name, f) { const g = (...a) => { this.off(name, g); f.apply(this, a); }; g.listener = f; return this.on(name, g); },
    off(name, f) { const fs = this._heard?.[name] ?? [], i = fs.findLastIndex((g) => g === f || g.listener === f); if (i >= 0) this._heard[name] = fs.toSpliced(i, 1); return this; },
    emit(name, ...a) { const fs = this._heard?.[name] ?? []; if (!fs.length && name === 'error') throw a[0]; for (const f of [...fs]) f.apply(this, a); return fs.length > 0; },
    listeners(name) { return (this._heard?.[name] ?? []).map((f) => f.listener ?? f); }, listenerCount(name) { return this._heard?.[name]?.length ?? 0; },
    removeAllListeners(name) { if (name === undefined) this._heard = {}; else if (this._heard) delete this._heard[name]; return this; },
  });
  EventEmitter.prototype.addListener = EventEmitter.prototype.on;
  EventEmitter.prototype.removeListener = EventEmitter.prototype.off;
  const coded = (Base, code, say) => class extends Base { constructor(...a) { super(say(...a)); this.code = code; } };
  const codes = {
    ERR_INVALID_ARG_VALUE: coded(TypeError, 'ERR_INVALID_ARG_VALUE', (name, v) => `The ${name.includes('.') ? 'property' : 'argument'} '${name}' is invalid. Received ${String(v)}`),
    ERR_USE_AFTER_CLOSE: coded(Error, 'ERR_USE_AFTER_CLOSE', (name) => `${name} was closed`),
    ERR_INVALID_CURSOR_POS: coded(TypeError, 'ERR_INVALID_CURSOR_POS', () => 'Cannot set cursor row without setting its column'),
  };
  const none = /[\p{Mn}\p{Me}\p{Cf}]/u, wide = /[\u1100-\u115f\u2329\u232a\u2e80-\u303e\u3041-\ua4cf\ua960-\ua97f\uac00-\ud7a3\uf900-\ufaff\ufe10-\ufe19\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6\u{1f300}-\u{1f64f}\u{1f900}-\u{1f9ff}\u{20000}-\u{3fffd}]|\p{Emoji_Presentation}/u;
  const strip = (s) => s.replace(/[\u001B\u009B][[\]()#;?]*(?:(?:(?:(?:;[-a-zA-Z\d\/\#&.:=?%@~_]+)*|[a-zA-Z\d]+(?:;[-a-zA-Z\d\/\#&.:=?%@~_]*)*)?(?:\u0007|\u001B\u005C|\u009C))|(?:(?:\d{1,4}(?:;\d{0,4})*)?[\dA-PR-TZcf-nq-uy=><~]))/g, '');
  const proc = new EventEmitter();
  Object.assign(proc, { env: process.env, pid: 0, platform: process.platform, nextTick: queueMicrotask, kill(_, name) { tty.kill(name === 'SIGTSTP' ? 20 : 2); } });
  const kEmptyObject = Object.freeze({ __proto__: null }), nothing = () => {};
  const stubs = {
    'events': EventEmitter, 'timers': { setTimeout, clearTimeout }, 'readline/promises': {},
    'internal/errors': { AbortError: coded(Error, 'ABORT_ERR', () => 'The operation was aborted'), codes },
    'internal/validators': { validateAbortSignal: nothing, validateArray: nothing, validateNumber: nothing, validateString: nothing, validateUint32: nothing, validateFunction: nothing },
    'internal/util': { assignFunctionName: (name, f) => f, kEmptyObject, SymbolDispose: own.SymbolDispose, promisify: { custom: Symbol.for('nodejs.util.promisify.custom') } },
    'internal/util/inspect': {
      inspect: (e) => typeof e === 'string' ? `'${e}'` : e?.stack ?? String(e), stripVTControlCharacters: strip,
      getStringWidth(s) { let w = 0; for (const c of strip(s).normalize('NFC')) w += none.test(c) ? 0 : wide.test(c) ? 2 : 1; return w; },
    },
    'internal/events/abort_listener': {}, 'string_decoder': { StringDecoder: function() { this.write = (s) => s; } }, 'internal/events/symbols': {},
  };
  const load = (id) => {
    if (id in stubs) return stubs[id];
    if (id in known) return known[id].exports;
    const m = known[id] = { exports: {} };
    (0, eval)(`(function (exports, require, module, primordials, process) {${tty.text(`tests/node/lib/${id}.js`)}\n})`)(m.exports, load, m, primordials, proc);
    return m.exports;
  };
  const input = new EventEmitter(), output = new EventEmitter();
  const flow = tty.input((s) => input.emit(...s === undefined ? ['end'] : ['data', s]));
  Object.assign(input, { fd: 0, isTTY: tty.tty(0), isRaw: false, pause() { flow(false); return this; }, resume() { flow(true); return this; } });
  if (input.isTTY) input.setRawMode = (on) => { tty.raw(on); input.isRaw = on; return input; };
  Object.assign(output, { fd: 1, isTTY: tty.tty(1), write: (s, done) => { tty.write(s); if (typeof done === 'function') queueMicrotask(done); return true; } });
  const measure = () => { const [cols, rows] = size() ?? []; if (cols === output.columns && rows === output.rows) return false; output.columns = cols; output.rows = rows; return true; };
  if (output.isTTY) { measure(); tty.signal(28, () => { if (measure()) output.emit('resize'); }); }
  if (input.isTTY) tty.signal(18, () => proc.emit('SIGCONT'));
  return load('readline').createInterface({ ...options, input, output: options.output && output });
}
