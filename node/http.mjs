// llhttp's interface in JS: http_parser. Start, header, trailer and chunk-size lines are gathered to LF and parsed
// whole; bodies are sliced from the input. So input may be split at any byte. Callbacks and error codes follow
// src/node_http_parser.cc: kOnHeadersComplete returns 1 (skip body) or 2 (skip body and upgrade).
export default {
  http_parser: (N) => {
    const S = Symbol('state'), ALL = Symbol('all'), ACT = Symbol('active');
    const HPE_PAUSED = 21, REQ = 1, RES = 2, BEGIN = 0, HEADERS = 1, COMPLETE = 2, BODY = 3, MSG_END = 4, EXEC = 5, TIMEOUT = 6;
    const LENIENT = { headers: 1, chunkedLength: 2, keepAlive: 4, transferEncoding: 8, version: 16, dataAfterClose: 32, optionalLFAfterCR: 64, optionalCRLFAfterChunk: 128, optionalCRBeforeLF: 256, spacesAfterChunkSize: 512 };
    const LENIENT_ALL = Object.values(LENIENT).reduce((a, b) => a | b, 0);
    const TOK = new Uint8Array(256); // RFC 7230 token characters
    for (const c of "!#$%&'*+-.^_`|~0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ") TOK[c.charCodeAt(0)] = 1;
    const allMethods = N.K.allMethods, Bf = () => N.require('buffer').Buffer;
    // An error found while parsing: execute() turns it into an Error with code, reason and bytesParsed.
    // AT: how far behind the start of the line the parser stopped.
    class PErr { constructor(code, reason, at = 0) { this.code = code; this.reason = reason; this.at = at; } }
    const bad = (code, reason, at) => { throw new PErr(code, reason, at); };
    const lat = (u, a = 0, b = u.length) => Bf().from(u.buffer, u.byteOffset, u.byteLength).latin1Slice(a, b); // C++ takes each byte for a character
    const mk = (code, reason, n) => Object.assign(new Error('Parse Error'), { bytesParsed: n, code, reason });
    const cb = (p, k, ...a) => { const f = p[k]; return typeof f === 'function' ? f.apply(p, a) : undefined; };
    const touch = (p, s, on) => { if (s.list) { s.list[ALL].add(p); if (on) s.list[ACT].add(p); else s.list[ACT].delete(p); } };

    // Concatenates the pieces of the line being gathered.
    const take = (s) => { const out = new Uint8Array(s.lnLen); let o = 0; for (const c of s.ln) { out.set(c, o); o += c.length; } s.ln = []; s.lnLen = 0; return out; };
    // The start of a line tells already that this is no HTTP: a client that sent it may wait for an answer.
    const early = (s, u) => {
      const t = lat(u, 0, 24), a = t.indexOf(' '), m = a < 0 ? t.trimEnd() : t.slice(0, a), known = s.type === REQ ? allMethods : ['HTTP/'];
      if (/^[\r\n]/.test(t) || s.type === REQ && a > 0 && known.includes(m) || known.some((k) => s.type === REQ ? k.startsWith(m) && (a < 0 && t === m) : k.startsWith(m.slice(0, 5)))) return;
      let n = 0; while (n < m.length && known.some((k) => k.startsWith(m.slice(0, n + 1)))) n++;
      if (s.type === REQ) bad('HPE_INVALID_METHOD', 'Invalid method encountered', n); else bad('HPE_INVALID_CONSTANT', 'Expected HTTP/, RTSP/ or ICE/', n);
    };
    const acc = (s, u) => {
      if (s.st === 'start' && !s.lnLen) early(s, u);
      s.ln.push(new Uint8Array(u)); s.lnLen += u.length;
      if (s.st === 'size') { if (s.lnLen > 16448) bad('HPE_CHUNK_EXTENSIONS_OVERFLOW', 'Chunk extensions overflow'); }
      else if ((s.hn += u.length) >= s.max) bad('HPE_HEADER_OVERFLOW', 'Header overflow', u.length);
    };
    const version = (s, v) => { // HTTP/d.d, with llhttp's messages
      if (!v.startsWith('HTTP/')) bad('HPE_INVALID_CONSTANT', s.type === REQ ? 'Expected HTTP/' : 'Expected HTTP/, RTSP/ or ICE/');
      if (!/\d/.test(v[5] ?? '')) bad('HPE_INVALID_VERSION', 'Invalid major version');
      if (v[6] !== '.') bad('HPE_INVALID_VERSION', 'Expected dot');
      if (!/\d/.test(v[7] ?? '')) bad('HPE_INVALID_VERSION', 'Invalid minor version');
      if (v.length > 8) bad('HPE_INVALID_VERSION', 'Expected CRLF after version');
      s.major = +v[5]; s.minor = +v[7];
    };
    const begin = (p, s) => { // message begin: the connection list and the callback
      touch(p, s, true); s.lms = N.now(); s.hc = false; s.urlP = ''; s.all = []; s.flushed = false; s.hn = 0;
      cb(p, BEGIN);
    };
    const startLine = (s, L) => {
      if (s.type === REQ) {
        const a = L.indexOf(32), b = a < 0 ? -1 : L.indexOf(32, a + 1);
        s.method = a > 0 ? N.dec(L, 0, a) : ''; s.mi = allMethods.indexOf(s.method);
        if (s.mi < 0) bad('HPE_INVALID_METHOD', 'Invalid method encountered');
        if (b < 0) bad('HPE_INVALID_CONSTANT', 'Expected HTTP/');
        if (b === a + 1) bad('HPE_INVALID_URL', 'Invalid char in url path');
        for (let k = a + 1; k < b; k++) if (L[k] < 33 || L[k] === 127) bad('HPE_INVALID_URL', 'Invalid char in url path');
        s.url = s.urlP = lat(L, a + 1, b);
        let k = b + 1;
        while (L[k] === 32) k++; // llhttp accepts several spaces here
        version(s, N.dec(L, k)); if (s.method === 'PRI') bad('HPE_PAUSED_H2_UPGRADE', 'Pause on PRI/Upgrade');
      } else { // HTTP/x.y SP 3-digit code [SP reason]
        const a = L.indexOf(32);
        version(s, N.dec(L, 0, a < 0 ? L.length : a));
        if (a < 0 || !/^\d{3}$/.test(N.dec(L, a + 1, a + 4))) bad('HPE_INVALID_STATUS', 'Invalid status code');
        if (L.length > a + 4 && L[a + 4] !== 32) bad('HPE_INVALID_STATUS', 'Invalid response status');
        for (let k = a + 5; k < L.length; k++) if ((L[k] < 32 && L[k] !== 9) || L[k] === 127) bad('HPE_INVALID_STATUS', 'Invalid response status');
        s.status = +N.dec(L, a + 1, a + 4); s.reason = lat(L, a + 5);
      }
    };
    // A header or trailer line: `name: value`, value trimmed of OWS.
    const field = (p, s, L, out) => {
      if (L[0] === 32 || L[0] === 9) {
        if (!out.length || !(s.len & LENIENT.headers)) bad('HPE_INVALID_HEADER_TOKEN', out.length ? 'Unexpected whitespace after header value' : 'Unexpected space after start line');
        out[out.length - 1] += lat(L); if (out === s.h) s.all[s.all.length - 1] += lat(L); return; // the value goes on
      }
      const c = L.indexOf(58);
      if (c < 1) bad('HPE_INVALID_HEADER_TOKEN', 'Invalid header token');
      for (let k = 0; k < c; k++) if (!TOK[L[k]]) bad('HPE_INVALID_HEADER_TOKEN', 'Invalid header token');
      let a = c + 1, z = L.length;
      while (a < z && (L[a] === 32 || L[a] === 9)) a++;
      while (z > a && (L[z - 1] === 32 || L[z - 1] === 9)) z--;
      for (let k = a; k < z; k++) if (L[k] !== 9 && (L[k] < 32 || L[k] === 127) && !(s.len & LENIENT.headers)) if (L[k] === 13) bad('HPE_LF_EXPECTED', 'Missing expected LF after header value'); else bad('HPE_INVALID_HEADER_TOKEN', 'Invalid header value char');
      if (s.type === REQ) { s.pairs += 2; if (p.maxHeaderPairs > 0 && s.pairs > p.maxHeaderPairs) bad('HPE_HEADER_OVERFLOW', 'Header overflow'); }
      if (out.length === 62) { cb(p, HEADERS, out.splice(0), s.urlP); s.urlP = ''; s.flushed = s.flushed || out === s.h; } // 32 fields: C++ flushes 31
      const name = lat(L, 0, c), val = lat(L, a, z);
      if (out === s.h) s.all.push(name, val);
      out.push(name, val);
    };
    const body = (p, u) => { if (u.length) cb(p, BODY, Bf().from(u)); };
    // Message complete: the state after it depends on upgrade and keep-alive.
    const done = (p, s) => {
      s.pairs = 0; s.hn = 0; s.lms = 0; if (s.list) s.list[ACT].delete(p);
      s.st = s.up ? 'upgrade' : s.keep ? 'start' : 'closed'; // set first: a callback may feed the parser again
      cb(p, MSG_END);
    };
    const headersDone = (p, s) => {
      const H = s.all, isReq = s.type === REQ, isConnect = isReq && s.method === 'CONNECT';
      let cl = null, te = [], cc = 0, ka = 0, cu = 0, up = 0;
      for (let k = 0; k < H.length; k += 2) {
        const n = H[k].toLowerCase(), v = H[k + 1];
        if (n === 'content-length') {
          if (cl !== null) bad('HPE_UNEXPECTED_CONTENT_LENGTH', 'Duplicate Content-Length');
          if (!/^\d+$/.test(v)) bad('HPE_INVALID_CONTENT_LENGTH', 'Invalid character in Content-Length');
          cl = Number(v);
          if (!Number.isSafeInteger(cl)) bad('HPE_INVALID_CONTENT_LENGTH', 'Content-Length overflow');
        } else if (n === 'transfer-encoding') te.push(v);
        else if (n === 'connection') for (const t of v.toLowerCase().split(',')) { const x = t.trim(); if (x === 'close') cc = 1; else if (x === 'keep-alive') ka = 1; else if (x === 'upgrade') cu = 1; }
        else if (n === 'upgrade') up = 1;
      }
      const enc = te.join(',').toLowerCase().split(',').map((x) => x.trim()).filter(Boolean);
      const chunked = enc.length > 0 && enc[enc.length - 1] === 'chunked';
      if (te.length && cl !== null && !(s.len & (LENIENT.chunkedLength | LENIENT.transferEncoding))) bad('HPE_INVALID_TRANSFER_ENCODING', "Transfer-Encoding can't be present with Content-Length");
      const badTE = te.length && !chunked && isReq && !(s.len & LENIENT.transferEncoding); // llhttp reports it after the headers
      const upgrade = isConnect || !!(up && cu && (isReq || s.status === 101));
      const noBody = !isReq && (s.status < 200 || s.status === 204 || s.status === 304);
      const eof = !isReq && !chunked && cl === null && !noBody; // close-delimited response
      s.keep = !!((s.major > 0 && s.minor > 0 ? !cc : ka) && !eof);
      s.st = 'start'; // a callback may feed the next message to the parser (C++ re-enters Execute here)
      const fl = s.flushed; s.flushed = false; s.hc = true; s.hn = 0;
      if (fl) { cb(p, HEADERS, s.h.splice(0), s.urlP); s.urlP = ''; } // the rest of the headers, as C++ Flush()
      const r = cb(p, COMPLETE, s.major, s.minor, fl ? undefined : s.h, isReq ? s.mi : undefined, isReq ? (fl ? undefined : s.url) : undefined,
        isReq ? undefined : s.status, isReq ? undefined : s.reason, upgrade, s.keep);
      s.h = []; s.all = [];
      if (r === HPE_PAUSED) { s.paused = true; return; } // the server asks to stop (its socket is gone)
      if (badTE) bad('HPE_INVALID_TRANSFER_ENCODING', 'Request has invalid `Transfer-Encoding`');
      const skip = noBody || r === 1 || r === 2;
      s.up = upgrade || r === 2;
      const hasBody = chunked || (cl !== null && cl > 0);
      if (s.up && (isConnect || skip || !hasBody)) return done(p, s); // complete, then the rest is another protocol
      if (skip) return done(p, s);
      if (chunked) { s.st = 'size'; return; }
      if (cl !== null && cl > 0) { s.rem = cl; s.st = 'len'; return; }
      if (isReq || cl !== null) return done(p, s);
      s.st = 'eof';
    };
    // A chunk-size line: hex size, then optional extensions.
    const chunkSize = (s, L) => {
      let z = L.indexOf(59);
      if (z < 0) z = L.length;
      let sz = N.dec(L, 0, z);
      if (s.len & LENIENT.spacesAfterChunkSize) sz = sz.trim();
      if (!/^[0-9a-fA-F]+$/.test(sz)) bad('HPE_INVALID_CHUNK_SIZE', 'Invalid character in chunk size');
      const n = parseInt(sz, 16);
      if (!Number.isSafeInteger(n)) bad('HPE_INVALID_CHUNK_SIZE', 'Chunk size overflow');
      for (let k = z; k < L.length; k++) if ((L[k] < 32 && L[k] !== 9) || L[k] === 127) bad('HPE_INVALID_CHUNK_SIZE', 'Invalid character in chunk extensions');
      if (L.length - z > 16384) bad('HPE_CHUNK_EXTENSIONS_OVERFLOW', 'Chunk extensions overflow');
      s.hn = 0;
      if (n === 0) { s.st = 'trailer'; s.t = []; } else { s.rem = n; s.st = 'data'; }
    };
    // One complete line (CRLF removed) in the current state.
    const line = (p, s, L) => {
      let n = L.length - 1; // the LF
      if (n > 0 && L[n - 1] === 13) n--;
      else if (!(s.len & LENIENT.optionalCRBeforeLF)) {
        if (s.st === 'start') { begin(p, s); bad('HPE_INVALID_VERSION', 'Expected CRLF after version'); }
        bad('HPE_CR_EXPECTED', 'Missing expected CR after header value');
      }
      L = L.subarray(0, n);
      switch (s.st) {
        case 'start': if (!n) return; // empty lines before a message are skipped
          begin(p, s); startLine(s, L); s.h = []; s.st = 'head'; return;
        case 'head': return n ? field(p, s, L, s.h) : headersDone(p, s);
        case 'size': return chunkSize(s, L);
        case 'trailer': if (n) return field(p, s, L, s.t); if (s.t.length) cb(p, HEADERS, s.t, s.urlP); s.t = []; return done(p, s);
      }
    };
    // Runs the input b from 0; returns the index where it stopped (less than its length only for an upgrade).
    const run = (p, s, b) => {
      const e = b.length;
      for (let i = 0; ; ) {
        s.i = i;
        if (s.paused) bad('HPE_PAUSED', 'Paused');
        if (s.st === 'upgrade') return i;
        if (s.st === 'closed') { if (i < e && !(s.len & LENIENT.dataAfterClose)) bad('HPE_CLOSED_CONNECTION', 'Data after `Connection: close`'); return e; }
        if (i >= e) return e;
        switch (s.st) {
          case 'data': case 'len': {
            const n = Math.min(s.rem, e - i), st = s.st; i += n; s.rem -= n; // counters first: a callback may feed the parser
            body(p, b.subarray(i - n, i));
            if (s.rem === 0 && s.st === st) { if (st === 'len') done(p, s); else s.st = 'cr'; }
            break;
          }
          case 'eof': body(p, b.subarray(i, e)); return e;
          case 'cr': case 'lf': { // CRLF after chunk data
            const c = b[i++];
            if (c === 10 && (s.st === 'lf' || (s.len & LENIENT.optionalCRLFAfterChunk))) { s.st = 'size'; s.hn = 0; }
            else if (c === 13 && s.st === 'cr') s.st = 'lf';
            else bad('HPE_STRICT', 'Expected LF after chunk data');
            break;
          }
          default: { // line states
            const j = b.subarray(i, e).indexOf(10);
            if (j < 0) { acc(s, b.subarray(i, e)); return e; }
            acc(s, b.subarray(i, i + j + 1)); i += j + 1;
            line(p, s, take(s));
          }
        }
      }
    };
    class HTTPParser {
      initialize(type, res, max, lenient, list) {
        const s = this[S] = { type, max: max || 16384, len: lenient | 0, st: 'start', ln: [], lnLen: 0, hn: 0, pairs: 0, h: [], all: [], t: [], urlP: '', up: false, keep: false, hc: false, lms: 0, list: list || null, cur: null, err: null, paused: false, i: 0, mi: -1 };
        if (list) { s.lms = N.now(); list[ALL].add(this); list[ACT].add(this); }
      }
      execute(buf, off = 0, n) {
        const s = this[S], u = N.u8(buf);
        const b = u.subarray(off, n === undefined ? u.length : off + n);
        if (s.paused) return mk('HPE_PAUSED', 'Paused', 0);
        if (s.err) return mk(s.err.code, s.err.reason, 0);
        const prev = s.cur; s.cur = b; s.i = 0;
        try { return run(this, s, b); }
        catch (e) { if (!(e instanceof PErr)) throw e; if (e.code !== 'HPE_PAUSED') s.err = e; return mk(e.code, e.reason, e.code === 'HPE_PAUSED_H2_UPGRADE' ? 24 : s.i + e.at); }
        finally { s.cur = prev; }
      }
      finish() {
        const s = this[S];
        if (s.err) return undefined; // execute() has told it
        if (s.st === 'eof') return done(this, s);
        if ((s.st === 'start' && !s.lnLen) || s.st === 'closed' || s.st === 'upgrade') return undefined;
        return mk('HPE_INVALID_EOF_STATE', 'Invalid EOF state', 0);
      }
      // The socket's data goes to the parser (C++ pushes the parser as the stream listener).
      consume(h) {
        const p = this, s = this[S], St = N.binding('stream_wrap').streamBaseState;
        s.stream = h; s.prevRead = h.onread;
        h.onread = (ab) => {
          const n = St[0];
          if (n < 0) return s.prevRead?.call(h, ab);
          if (n === 0) return undefined;
          const data = new Uint8Array(ab, St[1], n), ret = p.execute(data);
          s.cur = data;
          try { cb(p, EXEC, ret); } finally { s.cur = null; }
        };
      }
      unconsume() { const s = this[S]; if (s.stream) { s.stream.onread = s.prevRead; s.stream = null; } }
      remove() { const s = this[S]; if (s.list) { s.list[ALL].delete(this); s.list[ACT].delete(this); } }
      pause() { this[S].paused = true; }
      resume() { this[S].paused = false; }
      getCurrentBuffer() { return Bf().from(this[S].cur || new Uint8Array(0)); }
      close() {}
      free() {}
    }
    class ConnectionsList {
      constructor() { this[ALL] = new Set(); this[ACT] = new Set(); }
      all() { return [...this[ALL]]; }
      idle() { return [...this[ALL]].filter((p) => !p[S].lms); }
      active() { return [...this[ACT]]; }
      // Parsers whose headers or whole request took longer than the timeouts (ms; 0 = none).
      expired(ht, rt) {
        if (!ht && !rt) return [];
        if (rt > 0 && ht > rt) [ht, rt] = [rt, ht];
        const now = N.now(), hd = ht > 0 && now > ht ? now - ht : 0, rd = rt > 0 && now > rt ? now - rt : 0;
        if (!hd && !rd) return [];
        const out = [];
        for (const p of [...this[ACT]]) {
          const s = p[S];
          if ((!s.hc && hd > 0 && s.lms < hd) || (rd > 0 && s.lms < rd)) { out.push(p); this[ACT].delete(p); }
        }
        return out;
      }
    }
    Object.assign(HTTPParser, { REQUEST: REQ, RESPONSE: RES, kOnMessageBegin: BEGIN, kOnHeaders: HEADERS, kOnHeadersComplete: COMPLETE, kOnBody: BODY, kOnMessageComplete: MSG_END, kOnExecute: EXEC, kOnTimeout: TIMEOUT, HPE_PAUSED, kLenientNone: 0, kLenientAll: LENIENT_ALL });
    for (const k in LENIENT) HTTPParser['kLenient' + k[0].toUpperCase() + k.slice(1)] = LENIENT[k];
    return { HTTPParser, ConnectionsList, methods: N.K.methods, allMethods };
  },
};
