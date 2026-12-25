// Messaging and serialization: V8's wire format (version 15), one walk shared by v8.serialize, structuredClone and MessagePort, and MessagePort and BroadcastChannel within one thread. Across processes, a link over a socketpair carries the ports of worker threads (worker_threads.Worker is a child process of this binary).
const F = new DataView(new ArrayBuffer(8)), nop = () => {};
const NUM = /^(0|[1-9]\d*)$/, WIDE = /[^\0-\xff]/;
const FLAGS = { g: 1, i: 2, m: 4, y: 8, u: 16, s: 32, l: 64, d: 128, v: 256 };
const VIEW = { Int8Array: 'b', Uint8Array: 'B', Uint8ClampedArray: 'C', Int16Array: 'w', Uint16Array: 'W', Int32Array: 'd', Uint32Array: 'D', Float16Array: 'h', Float32Array: 'f', Float64Array: 'F', BigInt64Array: 'q', BigUint64Array: 'Q', DataView: '?' };
const VIEW_OF = Object.fromEntries(Object.entries(VIEW).map(([n, c]) => [c, n]));
const ERR = { EvalError: 'E', RangeError: 'R', ReferenceError: 'F', SyntaxError: 'S', TypeError: 'T', URIError: 'U' };
const ERR_OF = Object.fromEntries(Object.entries(ERR).map(([n, c]) => [c, n]));
const ERR_KEY = { m: 'message', s: 'stack', c: 'cause' };
const vlen = (x) => x < 128 ? 1 : x < 16384 ? 2 : x < 2097152 ? 3 : 4;
const def = (o, k, v, enumerable) => Object.defineProperty(o, k, { value: v, writable: true, enumerable, configurable: true });

let C;
const REMOTE = Symbol('remote'); // a port's move to another process: its id on the link
// One set of classes per process: the serdes binding exposes the writer and reader, the messaging binding adds ports on top.
const core = (N) => C ??= make(N);

const make = (N) => {
  const SYM = N.isolateSymbols, MODE = N.privateSymbols.transfer_mode_private_symbol;
  const CLONE = SYM.messaging_clone_symbol, TRANSFER = SYM.messaging_transfer_symbol, DESERIALIZE = SYM.messaging_deserialize_symbol, LIST = SYM.messaging_transfer_list_symbol;
  const dce = (m) => new N.ex.DOMException(m, 'DataCloneError');
  const { sys } = N, { mapped, shared, woken } = N.shared;
  let create = null; // from js_transferable: deserializeInfo 'module:Ctor' -> new object

  // The writer. Subclasses override _writeHostObject and _getDataCloneError.
  class Ser {
    constructor() { this.b = new Uint8Array(64); this.n = 0; this.ids = new Map(); this.xfer = new Map(); this.views = false; }
    room(n) { if (this.n + n > this.b.length) { const c = new Uint8Array(2 * (this.n + n)); c.set(this.b); this.b = c; } }
    byte(x) { this.room(1); this.b[this.n++] = x; }
    tag(c) { this.byte(c.charCodeAt(0)); }
    varint(x) { do { const r = x % 128; x = Math.floor(x / 128); this.byte(x ? r | 128 : r); } while (x); }
    zig(x) { this.varint(((x << 1) ^ (x >> 31)) >>> 0); }
    dbl(x) { if (x !== x) { F.setUint32(0, 0, true); F.setUint32(4, 0x7ff80000, true); } else F.setFloat64(0, x, true); for (let i = 0; i < 8; i++) this.byte(F.getUint8(i)); } // V8 writes NaN canonically
    raw(u) { this.room(u.length); this.b.set(u, this.n); this.n += u.length; }
    num(x) { if ((x | 0) === x && (x !== 0 || 1 / x > 0)) { this.tag('I'); this.zig(x); } else { this.tag('N'); this.dbl(x); } }
    str(s) {
      if (WIDE.test(s)) { // two-byte strings are padded to an even offset
        if ((this.n + 1 + vlen(2 * s.length)) & 1) this.byte(0);
        this.tag('c'); this.varint(2 * s.length); this.raw(N.bytes(s, 3));
      } else { this.tag('"'); this.varint(s.length); this.raw(N.bytes(s, 4)); }
    }
    big(x) { const neg = x < 0n; let a = neg ? -x : x; const d = []; while (a > 0n) { d.push(Number(a & 255n)); a >>= 8n; } while (d.length % 8) d.push(0); this.varint(d.length * 2 + (neg ? 1 : 0)); for (const y of d) this.byte(y); }
    key(k) { NUM.test(k) && +k < 2 ** 32 - 1 ? this.num(+k) : this.str(k); }
    host(v) { return (this.views && ArrayBuffer.isView(v)) || v[MODE] !== undefined; }
    shared(v) { this.fail(v); }
    fail(v) { throw new this._getDataCloneError(`${typeof v === 'object' ? `#<${v.constructor?.name ?? 'Object'}>` : String(v)} could not be cloned.`); }
    _writeHostObject(v) { this.fail(v); }
    value(v) {
      switch (typeof v) {
        case 'undefined': return this.tag('_');
        case 'boolean': return this.tag(v ? 'T' : 'F');
        case 'number': return this.num(v);
        case 'string': return this.str(v);
        case 'bigint': this.tag('Z'); return this.big(v);
        case 'object': if (v === null) return this.tag('0'); break;
        default: return this.fail(v);
      }
      if (this.ids.has(v)) { this.tag('^'); return this.varint(this.ids.get(v)); }
      if (this.host(v)) { this.ids.set(v, this.ids.size); this.tag('\\'); return this._writeHostObject(v); }
      const kind = v === N.process.env ? 'object' : N.H.kind(v); // the class the engine gave it; process.env is our proxy
      if (kind === 'typed' || kind === 'dataview') { // the buffer comes first, then the view takes the next id
        this.value(v.buffer); this.ids.set(v, this.ids.size);
        this.tag('V'); this.byte(VIEW[v[Symbol.toStringTag]].charCodeAt(0)); this.varint(v.byteOffset); this.varint(v.byteLength); return this.varint(0);
      }
      this.ids.set(v, this.ids.size);
      switch (kind) {
        case 'arraybuffer': if (this.xfer.has(v)) { this.tag('t'); return this.varint(this.xfer.get(v)); } this.tag('B'); this.varint(v.byteLength); return this.raw(new Uint8Array(v));
        case 'sharedarraybuffer': return this.shared(v);
        case 'date': this.tag('D'); return this.dbl(v.getTime());
        case 'regexp': { this.tag('R'); this.str(v.source); let f = 0; for (const c of v.flags) f |= FLAGS[c]; return this.varint(f); }
        case 'map': this.tag(';'); for (const [k, x] of Map.prototype.entries.call(v)) { this.value(k); this.value(x); } this.tag(':'); return this.varint(2 * v.size);
        case 'set': this.tag("'"); for (const x of Set.prototype.values.call(v)) this.value(x); this.tag(','); return this.varint(v.size);
        case 'boolean': return this.tag(Boolean.prototype.valueOf.call(v) ? 'y' : 'x');
        case 'number': this.tag('n'); return this.dbl(Number.prototype.valueOf.call(v));
        case 'string': this.tag('s'); return this.str(String.prototype.valueOf.call(v));
        case 'bigint': this.tag('z'); return this.big(BigInt.prototype.valueOf.call(v));
        case 'error': {
            this.tag('r'); const sub = Object.hasOwn(ERR, v.name) && ERR[v.name]; if (sub) this.tag(sub);
            if (Object.hasOwn(v, 'message') && typeof v.message === 'string') { this.tag('m'); this.str(v.message); }
            if (typeof v.stack === 'string') { this.tag('s'); this.str(v.stack); }
            if (Object.hasOwn(v, 'cause')) { this.tag('c'); this.value(v.cause); }
            return this.tag('.');
        }
        case 'object': case 'array': case 'arguments': case 'margs': break;
        default: return this.fail(v);
      }
      const ks = Object.keys(v);
      if (Array.isArray(v)) {
        const n = v.length, rest = ks.filter((k) => !NUM.test(k));
        if (ks.length - rest.length === n) { // dense: every index is present
          this.tag('A'); this.varint(n); for (let i = 0; i < n; i++) this.value(v[i]);
          for (const k of rest) { this.key(k); this.value(v[k]); }
          this.tag('$'); this.varint(rest.length); return this.varint(n);
        }
        this.tag('a'); this.varint(n); for (const k of ks) { this.key(k); this.value(v[k]); }
        this.tag('@'); this.varint(ks.length); return this.varint(n);
      }
      this.tag('o'); for (const k of ks) { this.key(k); this.value(v[k]); }
      this.tag('{'); return this.varint(ks.length);
    }
    // The public API of v8.Serializer.
    writeHeader() { this.byte(0xff); this.varint(15); }
    writeValue(v) { this.value(v); return true; }
    releaseBuffer() { const out = this.b.slice(0, this.n); this.b = new Uint8Array(64); this.n = 0; return N.require('buffer').Buffer.from(out.buffer); }
    transferArrayBuffer(id, ab) { this.xfer.set(ab, id); }
    writeUint32(x) { this.varint(x >>> 0); }
    writeUint64(hi, lo) { this.varint(hi * 2 ** 32 + lo); }
    writeDouble(x) { this.dbl(x); }
    writeRawBytes(view) { this.raw(N.u8(view)); }
    _setTreatArrayBufferViewsAsHostObjects(on) { this.views = !!on; }
  }
  Ser.prototype._getDataCloneError = Error;

  // The reader. Object ids are reserved before their contents, as the writer assigns them.
  class De {
    constructor(view) {
      if (!ArrayBuffer.isView(view)) throw new TypeError('buffer must be a TypedArray or a DataView');
      this.buffer = view; this.b = N.u8(view);
      this.p = 0; this.ids = []; this.xfer = new Map(); this.ver = 0;
    }
    bad() { throw new Error('Unable to deserialize cloned data.'); }
    byte() { if (this.p >= this.b.length) this.bad(); return this.b[this.p++]; }
    peekc() { while (this.b[this.p] === 0) this.p++; return String.fromCharCode(this.b[this.p] ?? 0); }
    slot(x) { this.ids.push(x); return x; }
    vint() { let x = 0, m = 1, c; do { c = this.byte(); x += (c & 127) * m; m *= 128; } while (c & 128); return x; }
    zag() { const x = this.vint(); return x % 2 ? -(x + 1) / 2 : x / 2; }
    dbl() { for (let i = 0; i < 8; i++) F.setUint8(i, this.byte()); return F.getFloat64(0, true); }
    bytes(n) { if (this.p + n > this.b.length) this.bad(); const s = this.b.subarray(this.p, this.p + n); this.p += n; return s; }
    bigBody() { const x = this.vint(), neg = x % 2, d = this.bytes((x - neg) / 2); let v = 0n; for (let i = d.length - 1; i >= 0; i--) v = (v << 8n) | BigInt(d[i]); return neg ? -v : v; }
    follow(x) { if ((x instanceof ArrayBuffer || x instanceof SharedArrayBuffer) && this.peekc() === 'V') { this.p++; return this.view(x); } return x; }
    view(ab) {
      const name = VIEW_OF[String.fromCharCode(this.byte())], off = this.vint(), len = this.vint(); this.vint();
      if (!name) this.bad();
      const V = globalThis[name];
      return this.slot(name === 'DataView' ? new DataView(ab, off, len) : new V(ab, off, len / V.BYTES_PER_ELEMENT));
    }
    _readHostObject() { this.bad(); }
    value() {
      let t; do t = this.byte(); while (t === 0);
      switch (String.fromCharCode(t)) {
        case '_': return undefined;
        case '0': return null;
        case 'T': return true;
        case 'F': return false;
        case 'I': return this.zag();
        case 'U': return this.vint();
        case 'N': return this.dbl();
        case 'Z': return this.bigBody();
        case '"': return N.text(this.bytes(this.vint()), 4);
        case 'c': return N.text(this.bytes(this.vint()), 3);
        case '^': { const x = this.ids[this.vint()]; if (x === undefined) this.bad(); return this.follow(x); }
        case 'o': { const o = this.slot({}); while (this.peekc() !== '{') { const k = this.value(); def(o, String(k), this.value(), true); } this.p++; this.vint(); return o; }
        case 'A': {
          const n = this.vint(), a = this.slot([]);
          for (let i = 0; i < n; i++) { if (this.peekc() === '-') this.p++; else a[i] = this.value(); }
          a.length = n; return this.props(a, '$');
        }
        case 'a': { const n = this.vint(), a = this.slot([]); a.length = n; return this.props(a, '@'); }
        case 'D': return this.slot(new Date(this.dbl()));
        case 'R': { const src = this.value(), f = this.vint(); return this.slot(new RegExp(src, Object.keys(FLAGS).filter((k) => f & FLAGS[k]).join(''))); }
        case ';': { const m = this.slot(new Map()); while (this.peekc() !== ':') m.set(this.value(), this.value()); this.p++; this.vint(); return m; }
        case "'": { const s = this.slot(new Set()); while (this.peekc() !== ',') s.add(this.value()); this.p++; this.vint(); return s; }
        case 'y': return this.slot(Object(true));
        case 'x': return this.slot(Object(false));
        case 'n': return this.slot(Object(this.dbl()));
        case 'z': return this.slot(Object(this.bigBody()));
        case 's': return this.slot(Object(this.value()));
        case 'B': { const n = this.vint(), ab = this.slot(new ArrayBuffer(n)); new Uint8Array(ab).set(this.bytes(n)); return this.follow(ab); }
        case 'u': { const ab = this.slot(new SharedArrayBuffer(this.vint())); mapped(ab, sys('open', this.value(), N.C.O_RDWR | N.C.O_CLOEXEC, 0), this.value()); return this.follow(ab); }
        case 't': { const ab = this.xfer.get(this.vint()); if (ab === undefined) this.bad(); return this.follow(this.slot(ab)); }
        case 'r': {
          const sub = this.peekc(), name = ERR_OF[sub]; let E = Error;
          if (name) { this.p++; E = globalThis[name]; }
          const e = this.slot(new E());
          for (let s; (s = String.fromCharCode(this.byte())) !== '.';) { if (!ERR_KEY[s]) this.bad(); def(e, ERR_KEY[s], this.value(), false); }
          return e;
        }
        case '\\': { const id = this.ids.push(undefined) - 1, o = this._readHostObject(); this.ids[id] = o; return o; }
        default: return this.bad();
      }
    }
    // Object properties up to the end tag, then the count and length that close it.
    props(o, end) { while (this.peekc() !== end) { const k = this.value(); def(o, String(k), this.value(), true); } this.p++; this.vint(); this.vint(); return o; }
    // The public API of v8.Deserializer.
    readHeader() { if (this.b[0] === 0xff) { this.p = 1; this.ver = this.vint(); if (this.ver > 15) throw new Error('Unable to deserialize cloned data due to invalid or unsupported version.'); } return true; }
    readValue() { return this.value(); }
    readUint32() { return this.vint(); }
    readUint64() { const x = this.vint(); return [Math.floor(x / 2 ** 32), x % 2 ** 32]; }
    readDouble() { return this.dbl(); }
    _readRawBytes(n) { const o = this.p; this.bytes(n); return o; }
    getWireFormatVersion() { return this.ver; }
    transferArrayBuffer(id, ab) { this.xfer.set(id, ab); }
  }

  // A message: the writer with the transfer list, and host objects (JS objects marked by markTransferMode) as their own records.
  class MsgSer extends Ser {
    constructor(list, src, link) {
      super(); this.link = link; this.hosts = []; this.first = Infinity; this.abs = [];
      for (const x of list) {
        if (typeof x !== 'object' || x === null) throw dce('Found invalid value in transferList.');
        if (x[N.privateSymbols.untransferable_object_private_symbol]) throw dce('Cannot transfer object of unsupported type.');
        if (x instanceof ArrayBuffer) {
          if (x.detached) throw dce('Cannot transfer object of unsupported type.');
          if (this.abs.includes(x)) throw dce('Transfer list contains duplicate ArrayBuffer');
          this.abs.push(x); if (!this.link) this.xfer.set(x, this.abs.length - 1); // across processes the bytes are copied
        } else if (x === src) {
          throw dce('Transfer list contains source port');
        } else if (x[MODE] & 1) {
          const pst = ports.get(x);
          if (pst ? pst.closed : x instanceof MessagePort) throw dce('MessagePort in transfer list is already detached');
          if (this.hosts.includes(x)) throw dce(`Transfer list contains duplicate ${x.constructor.name}`);
          this.hosts.push(x);
        } else throw dce('Found invalid value in transferList.');
      }
      for (let i = 0; i < this.hosts.length; i++) for (const o of this.hosts[i][LIST]?.() ?? []) if (o?.[MODE] !== undefined && !this.hosts.includes(o)) this.hosts.push(o);
    }
    _writeHostObject(v) {
      const m = v[MODE];
      if (!m) throw dce('Cannot clone object of unsupported type.');
      if (m & 1) {
        const i = this.hosts.indexOf(v);
        if (i < 0) throw dce('Object that needs transfer was found in message but not listed in transferList');
        return this.varint(i);
      }
      if (this.first === Infinity) this.first = this.hosts.length;
      this.varint(this.hosts.length); this.hosts.push(v);
    }
    shared(v) { // within the process the same buffer goes along; to another one, the name of its memory file
      if (!this.link) { this.tag('t'); return this.varint(this.abs.push(v) - 1); }
      this.tag('u'); this.varint(v.byteLength); { const { fd, id } = shared(v); this.value(`/proc/${N.process.pid}/fd/${fd}`); this.value(id); }
    }
    // Node's Message::Serialize: host data follows the value; deserializeInfo travels beside the bytes. Transferred buffers are detached last.
    finish() {
      const each = (f) => { const all = []; for (let i = 0; i < this.hosts.length; i++) all.push(f(this.hosts[i], i)); return all; }; // an object's data may add more objects
      if (this.link) { // across processes: ports travel as link ids, other objects as their class and data; buffers are copied, then detached
        const infos = each((h) => { if (h[REMOTE]) { this.value(undefined); return h[REMOTE](this.link); } const r = h[CLONE]?.() ?? nope(); this.value(r.data); return typeof r.deserializeInfo === 'string' ? r.deserializeInfo : nope(); });
        return { bytes: this.b.slice(0, this.n), infos, abs: this.abs.map((ab) => ab.transfer?.() ?? ab) };
      }
      const infos = each((h, i) => { const r = i < this.first ? h[TRANSFER]() : h[CLONE](); this.value(r.data); return r.deserializeInfo; });
      return { bytes: this.b.slice(0, this.n), infos, abs: this.abs.map((ab) => ab.transfer?.() ?? ab) };
    }
  }
  MsgSer.prototype._getDataCloneError = function (m) { return dce(m); };

  class MsgDe extends De {
    constructor(msg) {
      super(msg.bytes);
      this.objs = msg.infos.map((f) => typeof f === 'function' ? f() : f in NATIVE ? NATIVE[f]() : create(f));
      msg.abs.forEach((ab, i) => this.xfer.set(i, ab));
    }
    _readHostObject() { const o = this.objs[this.vint()]; if (o === undefined) this.bad(); return o; }
  }

  const native = (type) => () => N.require('internal/crypto/x509') && N.revive(type), NATIVE = { 'native:0': native(0), 'native:1': native(1), 'native:2': native(2), 'native:x509': native('x509') }; // node:crypto's own classes: a key by its type, a certificate
  const nope = () => { throw dce('Cannot send this object to another process'); };
  const serialize = (value, list, src, link) => { const s = new MsgSer(list, src, link); s.writeHeader(); s.value(value); return s.finish(); };
  const receive = (msg, d = new MsgDe(msg)) => { d.readHeader(); const v = d.value(); for (const o of d.objs) { const data = d.value(); o[DESERIALIZE]?.(data); } return v; };

  // Ports. A port's state is the handle that the loop watches: its refed flag decides whether the loop stays alive (see N.watch in main.mjs).
  const ports = new WeakMap(), groups = new Map(), CLOSE = {}, NOMSG = SYM.no_message_symbol;
  let keys = -1; // watch keys are negative fds, which poll(2) ignores
  const st = (p) => { const s = ports.get(p); if (!s) throw new TypeError('Illegal invocation'); return s; };
  const sched = (x) => { if (x.scheduled || !x.started || x.closed || !x.q.length) return; x.scheduled = true; N.later(() => { x.scheduled = false; pump(x); }); };
  const deliver = (x, msg) => { if (x.pass) return x.pass(msg); x.q.push(msg); sched(x); };
  /** Sends a message that came for a port of this process on to where the port went: over LINK, as its port ID. */
  const forward = (link, id, m) => {
    if (m === CLOSE) return link.send(id, m);
    const d = new MsgDe(m), v = receive(m, d); link.send(id, serialize(v, [...d.objs.filter((o) => ports.has(o)), ...m.abs.filter((b) => b instanceof ArrayBuffer)], null, link));
  };
  const emit = (x, m) => {
    let v;
    try { v = receive(m); } catch (e) { return N.ex.emitMessage.call(x.port, e, [], 'messageerror'); }
    N.ex.emitMessage.call(x.port, v, [], 'message');
  };
  const pump = (x) => {
    while (x.started && !x.closed && x.q.length) {
      const m = x.q.shift();
      if (m === CLOSE) { gone(x); N.enter(() => x.port[SYM.handle_onclose]()); } else N.enter(() => emit(x, m));
    }
  };
  const gone = (x) => { x.closed = true; N.watch(x.key, 0); x.group?.delete(x); x.remote?.ports.delete(x.rid); };
  const closePort = (x) => {
    if (x.closed) return;
    const link = x.remote, rid = x.rid;
    gone(x);
    N.later(() => x.port[SYM.handle_onclose]()); // this port's 'close' comes before the peer's, as in node
    const p = x.peer; if (p && !p.closed) deliver(p, CLOSE);
    link?.send(rid, CLOSE);
  };
  const attach = (x) => { // a JS object for the state x; io.js sets up its event target and unref
    const port = Object.create(MessagePort.prototype);
    x.port = port; ports.set(port, x); Object.defineProperty(port, MODE, { value: 1 });
    port[SYM.oninit]?.();
    return port;
  };
  const mk = (extra) => {
    const x = { port: null, peer: null, q: [], started: false, refed: false, closed: false, scheduled: false, key: keys--, group: null, ...extra };
    N.watch(x.key, 1, nop, x);
    return attach(x);
  };

  class PortMethods {
    postMessage(value, transfer) {
      const x = st(this);
      if (x.remote && ArrayBuffer.isView(value?.cwdCounter)) value = { ...value, cwdCounter: new Uint32Array(1) }; // node's cwd counter is shared memory within a process; across processes it is a copy
      const msg = serialize(value, Array.isArray(transfer) ? transfer : transfer?.transfer ?? [], this, x.remote); // errors even when closed, as node
      if (x.closed) return;
      if (x.remote) x.remote.send(x.rid, msg);
      else if (x.group) { for (const o of x.group) if (o !== x && !o.closed) deliver(o, msg); N.cast(x.group.name, value); } else if (x.peer && !x.peer.closed) deliver(x.peer, msg);
      return true; // BroadcastChannel throws when this is undefined
    }
    start() { const x = st(this); x.started = true; sched(x); }
    close() { closePort(st(this)); }
    ref() { const x = st(this); if (!x.closed) x.refed = true; }
    unref() { st(this).refed = false; }
    hasRef() { const x = st(this); return x.closed ? undefined : x.refed; } // undefined: no handle, as in node
    // Across processes: the peer of this port becomes a link port with a new id, and this port travels as that id. With the peer in another process already, this one passes the messages on, both ways. What waits in the port follows it.
    [REMOTE](link) {
      const x = st(this), p = x.peer, id = link.id(), q = x.q.splice(0), on = (m) => forward(link, id, m);
      ports.delete(this); N.watch(x.key, 0);
      if (x.remote) { x.pass = on; link.ports.set(id, { pass: (m) => forward(x.remote, x.rid, m) }); } else { x.closed = true; p.peer = null; p.remote = link; p.rid = id; link.ports.set(id, p); }
      link.after.push(() => q.forEach(on));
      return id;
    }
    // Transfer detaches this object; the receiving side attaches a new one to the same state.
    [TRANSFER]() { const x = st(this); ports.delete(this); return { data: undefined, deserializeInfo: () => attach(x) }; }
  }

  // Node's classes refuse a call without new, with a code; a plain function can say so.
  function MessagePort() { throw N.fault('ERR_CONSTRUCT_CALL_INVALID', 'Constructor cannot be invoked'); }
  MessagePort.prototype = PortMethods.prototype;
  Object.defineProperty(PortMethods.prototype, 'constructor', { value: MessagePort, writable: true, configurable: true });
  function MessageChannel() {
    if (!new.target) throw N.fault('ERR_CONSTRUCT_CALL_REQUIRED', "Class constructor MessageChannel cannot be invoked without 'new'");
    const a = mk(), b = mk();
    ports.get(a).peer = ports.get(b); ports.get(b).peer = ports.get(a);
    this.port1 = a; this.port2 = b;
  }

  // A link: a socket to another process, carrying messages between ports on either side. A frame is u32 length, u32 port id, u8 kind (m message, c close, b broadcast), u32 length of a JSON list, that list (for each object in the message, its port id or its class), the bytes.
  const EAGAIN = -N.C.EAGAIN, EINTR = -N.C.EINTR;
  const mkRemote = (link, rid) => { const port = mk({ remote: null, rid }); const x = ports.get(port); x.remote = link; link.ports.set(rid, x); return port; };
  // A broadcast goes to every process: each one gives it to its own channels of that name and sends it on over its other links, which form a tree.
  const links = new Set(), cast = (m, from) => { for (const l of links) if (l !== from) l.send(0, m, 98); };
  N.cast = (name, value) => { if (links.size) cast({ bytes: serialize([name, value], [], null, [...links][0]).bytes }); };
  class Link {
    constructor(fd, next, refed, child) { Object.assign(this, { fd, next, refed, child, ports: new Map(), out: [], after: [], inb: new Uint8Array(65536), len: 0, open: true }); links.add(this); this.watch(); }
    id() { const k = this.next; this.next += 2; return k; } // this side's ids: the parent's are even, the child's odd
    watch() { if (this.open) N.watch(this.fd, 1 | (this.out.length ? 4 : 0), (r) => this.event(r), this); }
    event(r) { if (r & 4) this.flush(); if (r & 57) this.read(); }
    send(rid, m, kind = m === CLOSE ? 99 : 109) {
      if (!this.open) return;
      const ids = N.enc(JSON.stringify(m.infos ?? [])), b = m.bytes ?? new Uint8Array(0);
      const n = 9 + ids.length + b.length, f = new Uint8Array(4 + n), v = new DataView(f.buffer);
      v.setUint32(0, n, true); v.setUint32(4, rid, true); f[8] = kind; v.setUint32(9, ids.length, true);
      f.set(ids, 13); f.set(b, 13 + ids.length);
      this.out.push(f); this.flush(); for (const g of this.after.splice(0)) g();
    }
    flush() {
      while (this.open && this.out.length) {
        const f = this.out[0]; f.o ??= 0;
        const r = sys('write', this.fd, f.subarray(f.o), f.length - f.o);
        if (r === EAGAIN) break;
        if (r === EINTR) continue;
        if (r < 0) { this.out = []; return this.read(); } // the other side is gone, but what it said before is still to read
        if ((f.o += r) === f.length) this.out.shift();
      }
      this.watch();
    }
    read() {
      while (this.open) {
        if (this.len + 65536 > this.inb.length) { const c = new Uint8Array(2 * this.inb.length); c.set(this.inb.subarray(0, this.len)); this.inb = c; }
        const n = sys('read', this.fd, this.inb.subarray(this.len), 65536);
        if (n === EAGAIN) break;
        if (n === EINTR) continue;
        if (n <= 0) { this.parse(); return this.eof(); }
        this.len += n;
      }
      this.parse();
    }
    parse() {
      const b = this.inb, v = new DataView(b.buffer, b.byteOffset, b.byteLength); let o = 0;
      while (this.open && this.len - o >= 4 && this.len - o - 4 >= v.getUint32(o, true)) { const n = v.getUint32(o, true); this.frame(b.subarray(o + 4, o + 4 + n)); o += 4 + n; }
      b.copyWithin(0, o, this.len); this.len -= o;
    }
    frame(body) {
      const v = new DataView(body.buffer, body.byteOffset, body.byteLength), rid = v.getUint32(0, true), close = body[4] === 99, k = close ? 0 : v.getUint32(5, true);
      const infos = close ? [] : JSON.parse(N.dec(body.subarray(9, 9 + k))).map((x) => typeof x === 'number' ? ((o) => () => o)(mkRemote(this, x)) : x), p = this.ports.get(rid);
      if (body[4] === 98) { const m = { bytes: body.slice(9 + k), infos: [], abs: [] }; cast(m, this); const [name, v] = receive(m); if (name === 0) woken(v); for (const o of groups.get(name) ?? []) if (!o.closed) deliver(o, serialize(v, [])); return; }
      if (p && !p.closed) deliver(p, close ? CLOSE : { bytes: body.slice(9 + k), infos, abs: [] });
    }
    eof() { // the other side is gone: every port on the link closes
      if (!this.open) return;
      this.open = false; links.delete(this); N.watch(this.fd, 0); sys('close', this.fd); this.out = [];
      for (const p of this.ports.values()) if (!p.closed) deliver(p, CLOSE);
      if (this.child) N.exit(1); // the parent is gone: a Worker ends with it, as node's threads do
    }
  }

  // Worker threads: a child process of this binary that runs Node's worker_thread main (main.mjs starts it when N.worker is set). Its MessagePort is link port 0.
  let threads = 1, envPort = null;
  class Worker {
    constructor(url, env, execArgv, limits, track, isInternal, name) {
      const sv = N.pair(); N.nonblock(sv[0]);
      this.link = new Link(sv[0], 2, false, false); this.childFd = sv[1]; // not kept alive until startThread (a constructor may throw)
      this.threadId = this.id = (N.worker?.id ?? 0) * 1000 + threads++; this.threadName = name; this.env = env; this.limits = limits; this.args = execArgv ?? N.execArgv; N.hooks ||= isInternal;
      this.invalidExecArgv = execArgv && N.wrong(execArgv); this.invalidNodeOptions = env?.NODE_OPTIONS && env.NODE_OPTIONS !== N.env.NODE_OPTIONS ? N.wrong(env.NODE_OPTIONS) : undefined; this.killed = this.done = false;
      this.messagePort = mkRemote(this.link, 0);
      this.proc = new (N.binding('process_wrap').Process)();
      this.proc.onexit = (code, sig) => this.exited(sig ? 1 : code);
    }
    startThread() {
      this.link.refed = this.keep !== false;
      const env = Object.entries(typeof this.env === 'object' && this.env || N.env).map(([k, v]) => `${k}=${v}`);
      env.push('QUENCH_WORKER_FD=3', `QUENCH_WORKER_ID=${this.id}`, `QUENCH_WORKER_NAME=${this.threadName}`);
      const r = this.proc.spawn({ file: N.execPath, args: [N.execPath, ...this.args], envPairs: env, stdio: [{ type: 'ignore' }, { type: 'inherit', fd: 1 }, { type: 'inherit', fd: 2 }, { type: 'fd', fd: this.childFd }] });
      sys('close', this.childFd);
      if (r < 0) { this.done = true; this.link.eof(); N.later(() => this.onexit?.(1, 'ERR_WORKER_INIT_FAILED', `Worker failed to start: ${N.uv[r]?.[0]}`)); }
    }
    exited(code) { // messages the worker sent before it exited come before 'exit'
      if (this.done) return; this.done = true;
      this.link.read(); for (const x of [...this.link.ports.values()]) if (x.started) pump(x);
      this.link.eof(); this.onexit?.(this.killed ? 1 : code ?? 1);
    }
    stopThread() { if (!this.done && this.proc.pid !== undefined) { this.killed = true; this.proc.kill(9); } }
    ref() { this.keep = true; this.link.refed = true; this.proc.ref(); }
    unref() { this.keep = false; this.link.refed = false; this.proc.unref(); }
    getResourceLimits() { return this.limits ?? new Float64Array(4); }
    loopIdleTime() { return 0; }
    loopStartTime() { return -1; }
  }
  const worker = {
    get isMainThread() { return !N.worker; }, isInternalThread: false, ownsProcessState: true, get threadId() { return N.worker?.id ?? 0; }, get threadName() { return N.worker?.name ?? ''; },
    resourceLimits: new Float64Array(4), ...N.K.pick(['kMaxYoungGenerationSizeMb', 'kMaxOldGenerationSizeMb', 'kCodeRangeSizeMb', 'kStackSizeMb', 'kTotalResourceLimitCount']), Worker,
    getEnvMessagePort() { // in a worker process: the link to the parent, as port 0; one port, as in node
      if (!envPort) envPort = mkRemote(new Link(N.nonblock(N.worker.fd), 1, false, true), 0);
      return envPort;
    },
  };

  const msg = {
    DOMException: N.ex.DOMException,
    setDeserializerCreateObjectFunction(f) { create = f; },
    structuredClone: (v, opts) => receive(serialize(v, opts?.transfer ?? [])),
    MessageChannel, MessagePort,
    JSTransferable: class JSTransferable {},
    broadcastChannel(name) { let g = groups.get(name); if (!g) groups.set(name, g = Object.assign(new Set(), { name })); const port = mk({ group: g }); g.add(ports.get(port)); return port; },
    stopMessagePort(p) { st(p).started = false; },
    drainMessagePort(p) { const x = st(p), was = x.started; x.started = true; pump(x); x.started = was; },
    checkMessagePort: (v) => ports.has(v),
    moveMessagePortToContext(p) { if (st(p).closed) throw N.fault('ERR_CLOSED_MESSAGE_PORT'); return p; },
    receiveMessageOnPort(p) { const x = ports.get(p); if (!x) throw N.fault('ERR_INVALID_ARG_TYPE', 'The "port" argument must be a MessagePort instance'); x.remote?.read(); if (!x.q.length || x.q[0] === CLOSE) return NOMSG; return receive(x.q.shift()); },
    exposeLazyDOMExceptionProperty(t) { Object.defineProperty(t, 'DOMException', { value: N.ex.DOMException, writable: true, configurable: true }); },
    setupMessaging: nop,
  };
  return { Ser, De, msg, worker };
};

export default {
  messaging: (N) => core(N).msg,
  worker: (N) => core(N).worker,
  serdes: (N) => ({ Serializer: core(N).Ser, Deserializer: core(N).De }),
};
