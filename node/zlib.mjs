// zlib: DEFLATE (LZ77 with hash chains, fixed-Huffman or stored blocks) and INFLATE (a resumable decoder).
// An inflate unit either completes or throws NEED (no input left) or FULL (no output room); its bit position is rolled back and it is retried on the next write.
// Brotli and zstd are not implemented: their init throws.
const NEED = { need: 1 }, FULL = { full: 1 };
const HEAD = 0, BLK = 1, STORED = 2, SYM = 3, MATCH = 4, TRAIL = 5, END = 6;
const FMT = { 1: 'zlib', 2: 'zlib', 3: 'gzip', 4: 'gzip', 5: 'raw', 6: 'raw', 7: 'auto' };
const ERRNO = { Z_DATA_ERROR: -3, Z_NEED_DICT: 2, Z_BUF_ERROR: -5 };
const fail = (msg, code = 'Z_DATA_ERROR') => { throw { msg, code, errno: ERRNO[code] }; };
const LB = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LE = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DB = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DE = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const ORD = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
const CHAIN = [0, 4, 8, 16, 32, 64, 128, 256, 1024, 4096];
const CRC = Int32Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? c >>> 1 ^ 0xedb88320 : c >>> 1; return c; });
const crc = (c, x) => CRC[(c ^ x) & 255] ^ (c >>> 8); // running value starts at -1, the checksum is ~value
const adler = (s, x) => { const a = ((s & 65535) + x) % 65521; return ((((s >>> 16) + a) % 65521) << 16 | a) >>> 0; }; // starts at 1
const csum = (f, s, b) => { for (let i = 0; i < b.length; i++) s = f(s, b[i]); return s; };
// Length and distance code of a match length or distance, and the bit-reversed fixed codes.
const LCODE = new Uint8Array(259), DCODE = new Uint8Array(32769);
for (let c = 0; c < 29; c++) for (let l = LB[c]; l < LB[c] + (1 << LE[c]) && l <= 258; l++) LCODE[l] = c;
for (let c = 0; c < 30; c++) for (let d = DB[c]; d < DB[c] + (1 << DE[c]) && d <= 32768; d++) DCODE[d] = c;
const rev = (c, n) => { let r = 0; for (let i = 0; i < n; i++) r = r << 1 | c >> i & 1; return r; };
const FLEN = [], FCODE = [], DR = [];
for (let s = 0; s < 288; s++) { const [c, n] = s < 144 ? [0x30 + s, 8] : s < 256 ? [0x190 + s - 144, 9] : s < 280 ? [s - 256, 7] : [0xc0 + s - 280, 8]; FCODE[s] = rev(c, n); FLEN[s] = n; }
for (let d = 0; d < 32; d++) DR[d] = rev(d, 5);
// Canonical Huffman table from code lengths (as in zlib's contrib/puff): code counts per length, and symbols in code order.
const huff = (len, what) => {
  const count = new Uint16Array(16), symbol = new Uint16Array(len.length), offs = new Uint16Array(16);
  for (const l of len) count[l]++;
  let left = 1; for (let l = 1; l < 16; l++) { left = left * 2 - count[l]; if (left < 0) fail(what); }
  for (let l = 1; l < 15; l++) offs[l + 1] = offs[l] + count[l];
  len.forEach((l, s) => { if (l) symbol[offs[l]++] = s; });
  return { count, symbol };
};
const FIXED = [huff(Array.from({ length: 288 }, (_, s) => s < 144 ? 8 : s < 256 ? 9 : s < 280 ? 7 : 8), 'invalid literal/lengths set'), huff(Array(30).fill(5), 'invalid distances set')];
// ---- inflate ----
const EMPTY = new Uint8Array(0);
// Reads n bits, least significant first. Throws NEED when the input ends.
const bits = (z, n) => { let v = 0; for (let i = 0; i < n; i++, z.p++) { const b = z.p >> 3; if (b >= z.ie) throw NEED; v |= (z.in[b] >> (z.p & 7) & 1) << i; } return v; };
// Reads one canonical Huffman symbol, one bit at a time, most significant bit of the code first.
const decode = (z, h, what) => { let code = 0, first = 0, index = 0; for (let l = 1; l < 16; l++) { code |= bits(z, 1); const c = h.count[l]; if (code - c < first) return h.symbol[index + code - first]; index += c; first = (first + c) << 1; code <<= 1; } return fail(what); };
// n bytes as a number, big-endian (be) or little-endian.
const num = (z, n, be) => { let v = 0; for (let i = 0; i < n; i++) { const b = bits(z, 8); v = be ? v * 256 + b : v + b * 2 ** (8 * i); } return v; };
const emit = (z, b) => { z.out[z.op++] = b; z.win[z.wp & 32767] = b; z.wp++; z.n++; if (z.sum) z.ck = z.sum(z.ck, b); };
const preset = (z, d) => { for (const x of d) { z.win[z.wp & 32767] = x; z.wp++; } };
const head = (z) => {
  if (z.done && z.p >> 3 < z.ie && !z.in[z.p >> 3]) { z.ph = END; return; } // zero bytes after a gzip member are padding
  if (z.fmt === 'auto') { if (z.ie - (z.p >> 3) < 2) throw NEED; z.fmt = z.in[z.p >> 3] === 31 && z.in[(z.p >> 3) + 1] === 139 ? 'gzip' : 'zlib'; }
  let sum = null, ck = 0;
  if (z.fmt === 'gzip') {
    const s = z.p >> 3;
    if (bits(z, 8) !== 31 || bits(z, 8) !== 139) fail('incorrect header check');
    if (bits(z, 8) !== 8) fail('unknown compression method');
    const flg = bits(z, 8);
    if (flg & 224) fail('unknown header flags set');
    for (let i = 0; i < 6; i++) bits(z, 8); // mtime, xfl, os
    if (flg & 4) for (let n = bits(z, 16); n > 0; n--) bits(z, 8);
    if (flg & 8) while (bits(z, 8));
    if (flg & 16) while (bits(z, 8));
    if (flg & 2) { let c = -1; for (let i = s; i < z.p >> 3; i++) c = crc(c, z.in[i]); if (bits(z, 16) !== (~c & 65535)) fail('header crc mismatch'); }
    sum = crc; ck = -1;
  } else if (z.fmt === 'zlib') {
    const cmf = bits(z, 8), flg = bits(z, 8);
    if ((cmf << 8 | flg) % 31) fail('incorrect header check');
    if ((cmf & 15) !== 8) fail('unknown compression method');
    if (cmf >> 4 > z.wbits - 8) fail('invalid window size');
    if (flg & 32) {
      let id = 0; for (let i = 0; i < 4; i++) id = id * 256 + bits(z, 8);
      if (!z.dict) fail('Missing dictionary', 'Z_NEED_DICT');
      if (csum(adler, 1, z.dict) !== id) fail('Bad dictionary', 'Z_NEED_DICT');
      preset(z, z.dict);
    }
    sum = adler; ck = 1;
  }
  z.sum = sum; z.ck = ck; z.n = 0; z.done = false; z.ph = BLK;
};
const block = (z) => {
  const fin = bits(z, 1), type = bits(z, 2);
  if (type === 0) {
    z.p = z.p + 7 & ~7;
    const len = bits(z, 16), nlen = bits(z, 16);
    if (len !== (~nlen & 65535)) fail('invalid stored block lengths');
    z.left = len; z.fin = fin; z.ph = len ? STORED : fin ? TRAIL : BLK;
    return;
  }
  if (type === 3) fail('invalid block type');
  [z.lit, z.dst] = type === 1 ? FIXED : dynamic(z);
  z.fin = fin; z.ph = SYM;
};
const dynamic = (z) => {
  const nl = bits(z, 5) + 257, nd = bits(z, 5) + 1, nc = bits(z, 4) + 4;
  if (nl > 286 || nd > 30) fail('too many length or distance symbols');
  const cl = new Uint8Array(19);
  for (let i = 0; i < nc; i++) cl[ORD[i]] = bits(z, 3);
  const ch = huff(cl, 'invalid code lengths set'), len = [];
  while (len.length < nl + nd) {
    const s = decode(z, ch, 'invalid code lengths set');
    if (s < 16) { len.push(s); continue; }
    if (s === 16 && !len.length) fail('invalid bit length repeat');
    const prev = s === 16 ? len[len.length - 1] : 0, r = s === 16 ? 3 + bits(z, 2) : s === 17 ? 3 + bits(z, 3) : 11 + bits(z, 7);
    for (let i = 0; i < r; i++) len.push(prev);
  }
  if (len.length > nl + nd) fail('invalid bit length repeat');
  if (!len[256]) fail('invalid code -- missing end-of-block');
  return [huff(len.slice(0, nl), 'invalid literal/lengths set'), huff(len.slice(nl), 'invalid distances set')];
};
const sym = (z) => {
  const s = decode(z, z.lit, 'invalid literal/length code');
  if (s < 256) { if (z.op >= z.oe) throw FULL; return emit(z, s); }
  if (s === 256) { z.ph = z.fin ? TRAIL : BLK; return; }
  if (s > 285) fail('invalid literal/length code');
  const l = LB[s - 257] + bits(z, LE[s - 257]), d = decode(z, z.dst, 'invalid distance code');
  if (d > 29) fail('invalid distance code');
  const dist = DB[d] + bits(z, DE[d]);
  if (dist > z.wp) fail('invalid distance too far back');
  z.mlen = l; z.mdist = dist; z.ph = MATCH;
};
const trailer = (z) => {
  z.p = z.p + 7 & ~7;
  if (z.fmt === 'zlib' && num(z, 4, 1) !== z.ck) fail('incorrect data check');
  if (z.fmt === 'gzip') {
    if (num(z, 4) !== ~z.ck >>> 0) fail('incorrect data check');
    if (num(z, 4) !== z.n) fail('incorrect length check');
  }
  z.done = true; z.ph = z.fmt === 'gzip' ? HEAD : END;
};
const step = (z) => {
  switch (z.ph) {
    case HEAD: return head(z);
    case BLK: return block(z);
    case STORED: if (z.op >= z.oe) throw FULL; if (z.p >> 3 >= z.ie) throw NEED; emit(z, z.in[z.p >> 3]); z.p += 8; if (!--z.left) z.ph = z.fin ? TRAIL : BLK; return;
    case SYM: return sym(z);
    case MATCH: if (z.op >= z.oe) throw FULL; emit(z, z.win[z.wp - z.mdist & 32767]); if (!--z.mlen) z.ph = SYM; return;
    case TRAIL: return trailer(z);
  }
};
// Runs units until the input or the output runs out. A unit that throws NEED or FULL leaves no trace: its bit position is restored.
const pump = (z) => {
  while (z.ph !== END) {
    const m = z.p;
    try { step(z); } catch (e) { if (e !== NEED && e !== FULL) throw e; z.p = m; return; }
  }
};
const inflate = (z, flush, src, off, n, out, oo, ol) => {
  if (z.ph === END) return { availOut: ol, availIn: n };
  // Keep the unread bits and append this write's input.
  const k = z.p >> 3, carry = z.in.subarray(k, z.ie), nb = new Uint8Array(carry.length + n);
  nb.set(carry); nb.set(src.subarray(off, off + n), carry.length);
  z.in = nb; z.ie = nb.length; z.p -= k * 8; z.out = out; z.op = oo; z.oe = oo + ol;
  try { pump(z); } catch (e) { if (!e.code) throw e; return { err: e }; }
  const availOut = z.oe - z.op;
  if (z.ph === END) { const availIn = Math.min(n, z.ie - (z.p + 7 >> 3)); z.in = EMPTY; z.ie = 0; z.p = 0; return { availOut, availIn }; }
  if (flush === 4 && !z.done && availOut) return { err: { msg: 'unexpected end of file', code: 'Z_BUF_ERROR', errno: -5 } };
  return { availOut, availIn: 0 };
};
// ---- deflate ----
const put = (z, v, n) => { z.bb |= v << z.bn; z.bn += n; while (z.bn >= 8) { z.pend.push(z.bb & 255); z.bb >>>= 8; z.bn -= 8; } };
const align = (z) => { if (z.bn) put(z, 0, 8 - z.bn); };
const hash = (z, p) => (z.buf[p - z.base] << 10 ^ z.buf[p - z.base + 1] << 5 ^ z.buf[p - z.base + 2]) & 32767;
// Adds a position to the hash chains.
const ins = (z, q) => { const h = hash(z, q); z.prv[q & 32767] = z.head[h]; z.head[h] = q; };
// Stored blocks of at most 65535 bytes covering [from, to); an empty range still makes one block.
const stored = (z, from, to, fin) => {
  let s = from;
  do {
    const n = Math.min(65535, to - s);
    put(z, fin && s + n === to ? 1 : 0, 1); put(z, 0, 2); align(z);
    z.pend.push(n & 255, n >> 8, ~n & 255, ~n >> 8 & 255);
    for (let i = 0; i < n; i++) z.pend.push(z.buf[s + i - z.base]);
    s += n;
  } while (s < to);
  z.from = to;
};
// One block over [from, to): LZ77 tokens (length, then distance or byte; length 0 is a literal), coded with fixed Huffman codes unless stored is smaller.
const dblock = (z, from, to, fin) => {
  if (!z.level) return stored(z, from, to, fin);
  const T = [], B = z.buf, o = z.base;
  let p = from;
  while (p < to) {
    let bl = 0, bd = 0;
    if (p + 3 <= to) {
      let c = z.head[hash(z, p)], k = z.chain;
      const max = Math.min(258, to - p);
      while (c >= 0 && p - c <= z.W && k-- > 0) {
        let l = 0; while (l < max && B[c + l - o] === B[p + l - o]) l++;
        if (l > bl) { bl = l; bd = p - c; if (l === max) break; }
        c = z.prv[c & 32767];
      }
    }
    const adv = bl >= 3 ? bl : 1;
    if (adv > 1) T.push(bl, bd); else T.push(0, B[p - o]);
    for (let q = p; q < p + adv; q++) if (q + 3 <= to) ins(z, q);
    p += adv;
  }
  let cost = 10;
  for (let i = 0; i < T.length; i += 2) cost += T[i] ? FLEN[257 + LCODE[T[i]]] + LE[LCODE[T[i]]] + 5 + DE[DCODE[T[i + 1]]] : FLEN[T[i + 1]];
  if (cost > 8 * (to - from) + 40) return stored(z, from, to, fin);
  put(z, fin, 1); put(z, 1, 2);
  for (let i = 0; i < T.length; i += 2) {
    if (!T[i]) { put(z, FCODE[T[i + 1]], FLEN[T[i + 1]]); continue; }
    const lc = LCODE[T[i]], dc = DCODE[T[i + 1]];
    put(z, FCODE[257 + lc], FLEN[257 + lc]); put(z, T[i] - LB[lc], LE[lc]); put(z, DR[dc], 5); put(z, T[i + 1] - DB[dc], DE[dc]);
  }
  put(z, FCODE[256], FLEN[256]);
  z.from = to;
};
const addInput = (z, src, off, n) => {
  const keep = Math.max(z.base, z.from - 32768);
  if (keep - z.base > 65536) { z.buf.copyWithin(0, keep - z.base, z.blen); z.blen -= keep - z.base; z.base = keep; }
  if (z.blen + n > z.buf.length) { const nb = new Uint8Array(Math.max(2 * z.buf.length, z.blen + n)); nb.set(z.buf.subarray(0, z.blen)); z.buf = nb; }
  z.buf.set(src.subarray(off, off + n), z.blen); z.blen += n;
  for (let i = off; i < off + n; i++) { z.n++; if (z.sum) z.ck = z.sum(z.ck, src[i]); }
};
const header = (z) => {
  if (z.fmt === 'zlib') {
    const cmf = (z.wbits - 8) << 4 | 8, lv = z.level < 2 ? 0 : z.level < 6 ? 1 : z.level === 6 ? 2 : 3;
    let flg = lv << 6 | (z.dict ? 32 : 0);
    flg += 31 - (cmf * 256 + flg) % 31;
    z.pend.push(cmf, flg);
    if (z.dict) { const id = csum(adler, 1, z.dict); for (let i = 3; i >= 0; i--) z.pend.push(id >>> 8 * i & 255); }
  } else if (z.fmt === 'gzip') z.pend.push(31, 139, 8, 0, 0, 0, 0, 0, z.level === 9 ? 2 : z.level < 2 ? 4 : 0, 3);
};
const dtrail = (z) => {
  align(z);
  if (z.fmt === 'zlib') for (let i = 3; i >= 0; i--) z.pend.push(z.ck >>> 8 * i & 255);
  if (z.fmt === 'gzip') { for (let i = 0; i < 4; i++) z.pend.push(~z.ck >>> 8 * i & 255); for (let i = 0; i < 4; i++) z.pend.push(z.n >>> 8 * i & 255); }
};
const drain = (z, out, oo, ol) => {
  let op = oo;
  const oe = oo + ol;
  while (z.pi < z.pend.length && op < oe) out[op++] = z.pend[z.pi++];
  if (z.pi === z.pend.length) { z.pend = []; z.pi = 0; }
  return op;
};
const deflate = (z, flush, src, off, n, out, oo, ol) => {
  if (!z.started) { z.started = 1; header(z); }
  if (n) { addInput(z, src, off, n); z.dirty = 1; }
  const end = z.base + z.blen;
  if (!z.finished) {
    if (!flush) { if (end - z.from >= 65536) dblock(z, z.from, end, 0); } // Z_NO_FLUSH: code once 64 KB waits
    else if (z.dirty || flush === 4) {
      if (flush === 4) { dblock(z, z.from, end, 1); align(z); dtrail(z); z.finished = 1; }
      else { if (end > z.from) dblock(z, z.from, end, 0); stored(z, end, end, 0); if (flush === 3) z.head.fill(-1); }
      z.dirty = 0;
    }
  }
  return { availOut: oo + ol - drain(z, out, oo, ol), availIn: 0 };
};
const newState = (zl) => {
  const m = zl.mode, z = { deflate: [1, 3, 5].includes(m), fmt: FMT[m], wbits: zl.wbits, W: 1 << zl.wbits, level: zl.lvl, chain: CHAIN[zl.lvl], dict: zl.dict };
  Object.assign(z, { in: EMPTY, ie: 0, p: 0, ph: HEAD, win: new Uint8Array(32768), wp: 0, n: 0, done: false, sum: null, ck: 0 });
  Object.assign(z, { head: new Int32Array(32768).fill(-1), prv: new Int32Array(32768), buf: new Uint8Array(0), blen: 0, base: 0, from: 0, pend: [], pi: 0, bb: 0, bn: 0, started: 0, finished: 0, dirty: 0 });
  if (z.deflate) {
    z.sum = z.fmt === 'zlib' ? adler : z.fmt === 'gzip' ? crc : null;
    z.ck = z.fmt === 'zlib' ? 1 : -1;
    if (z.dict) { z.buf = z.dict.slice(); z.blen = z.from = z.buf.length; for (let q = 0; q + 3 <= z.blen; q++) ins(z, q); }
  } else if (z.dict && z.fmt === 'raw') preset(z, z.dict);
  return z;
};
const unsupported = (name) => class { init() { throw new Error(`${name} is not supported by Quench's zlib binding; use DEFLATE, INFLATE, GZIP, GUNZIP, DEFLATERAW, INFLATERAW or UNZIP`); } };
export default {
  zlib(N) {
    class Zlib {
      constructor(mode) { this.mode = mode; }
      init(wbits, level, memLevel, strategy, st, cb, dict) {
        Object.assign(this, { wbits: wbits || 15, lvl: level < 0 ? 6 : level, st, wcb: cb, dict: dict ? N.u8(dict) : null }); // lib overwrites handle.cb per write
        this.reset();
      }
      run(flush, inb, inOff, inLen, out, outOff, outLen) {
        return (this.z.deflate ? deflate : inflate)(this.z, flush, inb, inOff, inLen, out, outOff, outLen);
      }
      // Sync: errors go to onerror at once, as the throw in lib/zlib.js expects.
      writeSync(flush, inb, inOff, inLen, out, outOff, outLen) {
        const r = this.run(flush, inb, inOff, inLen, out, outOff, outLen);
        if (r.err) return this.onerror(r.err.msg, r.err.errno, r.err.code);
        this.st[0] = r.availOut; this.st[1] = r.availIn;
      }
      // Async: the work is done now, and the callback runs in the next loop turn.
      write(flush, inb, inOff, inLen, out, outOff, outLen) {
        const r = this.run(flush, inb, inOff, inLen, out, outOff, outLen);
        if (r.err) return N.later(() => this.onerror(r.err.msg, r.err.errno, r.err.code));
        this.st[0] = r.availOut; this.st[1] = r.availIn;
        N.later(() => this.wcb.call(this));
      }
      params(level) { const l = level < 0 ? 6 : level; this.z.level = l; this.z.chain = CHAIN[l]; }
      reset() { this.z = newState(this); }
      close() {}
    }
    return {
      Zlib,
      BrotliEncoder: unsupported('Brotli'), BrotliDecoder: unsupported('Brotli'),
      ZstdCompress: unsupported('Zstd'), ZstdDecompress: unsupported('Zstd'),
      crc32: (d, v = 0) => { const b = typeof d === 'string' ? N.enc(d) : N.u8(d); return ~csum(crc, ~v, b) >>> 0; },
    };
  },
};
