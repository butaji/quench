// WebAssembly for engines without one. A module is decoded and every function
// body is checked and translated to JS source when the module is built (over
// LAZY bytes of code, on the function's first call); the
// source is compiled with Function on the function's first call.
// Values: i32 = int32 number, i64 = BigInt, f32/f64 = number, funcref = wasm
// function object or null, externref = any JS value.
const LAZY = 1 << 18, PAGE = 65536, OOB = 'memory access out of bounds', TOOB = 'table index is out of bounds';
const SIGM = 'null function or function signature mismatch';
const VT = { 0x7f: 'i', 0x7e: 'l', 0x7d: 'f', 0x7c: 'd', 0x70: 'F', 0x6f: 'X', 0x7b: 'v' };
const NAME = { i: 'i32', l: 'i64', f: 'f32', d: 'f64', F: 'funcref', X: 'externref', v: 'v128' };
const ZERO = { i: '0', l: '0n', f: '0', d: '0', F: 'null', X: 'null', v: 'H.v0' };
const ORDER = [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 10, 11];
const KIND = ['function', 'table', 'memory', 'global'];
const SIG = new WeakMap(), MOD = new WeakMap(), EX = new WeakMap();   // SIG: wasm function -> type key

const mkErr = name => {
  const E = class extends Error {};
  Object.defineProperty(E, 'name', { value: name });
  Object.defineProperty(E.prototype, 'name', { value: name, writable: true, configurable: true });
  return E;
};
const CompileError = mkErr('CompileError'), LinkError = mkErr('LinkError'), RuntimeError = mkErr('RuntimeError');
const bad = m => { throw new CompileError(m) };

// Shared numeric helpers used by generated code as H.name.
const BUF = new ArrayBuffer(8), F32 = new Float32Array(BUF), I32 = new Int32Array(BUF), F64 = new Float64Array(BUF), I64 = new BigInt64Array(BUF);
const H = {
  tr: m => { throw new RuntimeError(m) },
  U: x => BigInt.asUintN(64, x), I: x => BigInt.asIntN(64, x),
  ctz: x => x ? 31 - Math.clz32(x & -x) : 32,
  pop: x => { x >>>= 0; x = x - ((x >>> 1) & 0x55555555); x = (x & 0x33333333) + ((x >>> 2) & 0x33333333); return Math.imul((x + (x >>> 4)) & 0x0f0f0f0f, 0x01010101) >>> 24 },
  rotl: (x, n) => { n &= 31; return (x << n) | (x >>> (32 - n)) },
  rotr: (x, n) => { n &= 31; return (x >>> n) | (x << (32 - n)) },
  ds: (a, b) => { if (b === 0) H.tr('divide by zero'); if (a === -2147483648 && b === -1) H.tr('divide result unrepresentable'); return (a - a % b) / b | 0 },
  du: (a, b) => { a >>>= 0; b >>>= 0; if (b === 0) H.tr('divide by zero'); return (a - a % b) / b | 0 },
  rs: (a, b) => { if (b === 0) H.tr('remainder by zero'); return a % b | 0 },
  ru: (a, b) => { a >>>= 0; b >>>= 0; if (b === 0) H.tr('remainder by zero'); return a % b | 0 },
  clz64: x => BigInt(H.U(x) ? 64 - H.U(x).toString(2).length : 64),
  ctz64: x => { x = H.U(x); if (!x) return 64n; let n = 0n; while (!(x & 1n)) { x >>= 1n; n++ } return n },
  pop64: x => BigInt([...H.U(x).toString(2)].filter(c => c === '1').length),
  ds64: (a, b) => { if (b === 0n) H.tr('divide by zero'); if (a === -(2n ** 63n) && b === -1n) H.tr('divide result unrepresentable'); return a / b },
  du64: (a, b) => { if (b === 0n) H.tr('divide by zero'); return H.I(H.U(a) / H.U(b)) },
  rs64: (a, b) => { if (b === 0n) H.tr('remainder by zero'); return a % b },
  ru64: (a, b) => { if (b === 0n) H.tr('remainder by zero'); return H.I(H.U(a) % H.U(b)) },
  shl64: (a, b) => H.I(a << BigInt.asUintN(6, b)),
  shr64s: (a, b) => a >> BigInt.asUintN(6, b),
  shr64u: (a, b) => H.I(H.U(a) >> BigInt.asUintN(6, b)),
  rotl64: (a, b) => { const n = BigInt.asUintN(6, b), x = H.U(a); return H.I((x << n) | (x >> ((64n - n) & 63n))) },
  rotr64: (a, b) => { const n = BigInt.asUintN(6, b), x = H.U(a); return H.I((x >> n) | (x << ((64n - n) & 63n))) },
  l2f: x => Math.fround(Number(x)), ul2f: x => Math.fround(Number(H.U(x))),
  f2i: x => { F32[0] = x; return I32[0] }, i2f: x => { I32[0] = x; return F32[0] },
  d2l: x => { F64[0] = x; return I64[0] }, l2d: x => { I64[0] = x; return F64[0] },
  cps: (a, b) => { F64[0] = b; const s = I32[1] & 0x80000000; F64[0] = a; I32[1] = (I32[1] & 0x7fffffff) | s; return F64[0] },
  near: x => { if (Math.abs(x % 1) === 0.5) return 2 * Math.round(x / 2); const r = Math.round(x); return r === 0 && x < 0 ? -0 : r },
  min: Math.min, max: Math.max,
  v0: new Uint8Array(16), v: (f, a, b = a) => { const r = new Uint8Array(16); for (let i = 0; i < 16; i++) r[i] = f(a[i], b[i]); return r }, // v128: 16 bytes, never written in place
  mask: a => { let m = 0; for (let i = 0; i < 16; i++) m |= a[i] >> 7 << i; return m }, shuf: (a, b, ix) => Uint8Array.from(ix, i => i < 16 ? a[i] : b[i - 16]),
  ts32: x => { if (!(x > -2147483649 && x < 2147483648)) H.tr('float unrepresentable in integer range'); return Math.trunc(x) | 0 },
  tu32: x => { if (!(x > -1 && x < 4294967296)) H.tr('float unrepresentable in integer range'); return Math.trunc(x) | 0 },
  ts64: x => { if (!(x >= -(2 ** 63) && x < 2 ** 63)) H.tr('float unrepresentable in integer range'); return BigInt(Math.trunc(x)) },
  tu64: x => { if (!(x > -1 && x < 2 ** 64)) H.tr('float unrepresentable in integer range'); return H.I(BigInt(Math.trunc(x))) },
  ss32: x => x !== x ? 0 : x <= -2147483648 ? -2147483648 : x >= 2147483647 ? 2147483647 : Math.trunc(x) | 0,
  su32: x => x !== x || x <= 0 ? 0 : x >= 4294967295 ? -1 : Math.trunc(x) | 0,
  ss64: x => x !== x ? 0n : x <= -(2 ** 63) ? -(2n ** 63n) : x >= 2 ** 63 ? 2n ** 63n - 1n : BigInt(Math.trunc(x)),
  su64: x => x !== x || x <= 0 ? 0n : x >= 2 ** 64 ? -1n : H.I(BigInt(Math.trunc(x))),
};

// Conversions applied at the JS boundary (exports, imports, JS API).
const CV = {
  i: v => v | 0, l: v => BigInt.asIntN(64, v), f: v => Math.fround(v), d: v => +v, X: v => v,
  F: v => { if (v !== null && !SIG.has(v)) throw new TypeError('function-typed object must be null (if nullable) or a Wasm function object'); return v },
};
const DEF = { i: 0, l: 0n, f: 0, d: 0, F: null, X: undefined };

// ---- binary reader. Reader is { b: bytes, p: position, e: end }.
const rd = (b, p, e) => ({ b, p, e });
const u8 = r => { if (r.p >= r.e) bad('unexpected end of section or function'); return r.b[r.p++] };
const u32 = r => { let v = 0, m = 1, x; do { x = u8(r); v += (x & 127) * m; m *= 128 } while (x & 128); if (v > 4294967295) bad('integer too large'); return v };
const idx = (v, n) => v >= 0 && v < n ? v : bad('index out of bounds');
const sleb = r => { let v = 0n, s = 0n, x; do { x = BigInt(u8(r)); v |= (x & 127n) << s; s += 7n; if (s > 70n) bad('integer representation too long') } while (x & 128n); if (x & 64n) v -= 1n << s; return v };
const vt = r => VT[u8(r)] || bad('invalid value type');
const reftype = r => { const x = u8(r); if (x !== 0x70 && x !== 0x6f) bad('invalid reference type'); return VT[x] };
const nm = r => { const n = u32(r); if (r.p + n > r.e) bad('unexpected end'); const s = new TextDecoder().decode(r.b.subarray(r.p, r.p + n)); r.p += n; return s };
const bytesOf = r => { const n = u32(r); if (r.p + n > r.e) bad('unexpected end'); const v = r.b.slice(r.p, r.p + n); r.p += n; return v };
const fbytes = (r, n) => { if (r.p + n > r.e) bad('unexpected end'); const v = new DataView(r.b.buffer, r.b.byteOffset + r.p, n); r.p += n; return v };
const vec = (r, f) => { const n = u32(r); if (n > r.e - r.p) bad('length exceeds section'); return Array.from({ length: n }, () => f(r)) };
const lim = (r, page) => {
  const f = u8(r); if (f > 1) bad('shared or 64-bit memories and tables are not supported');
  const min = u32(r), max = f ? u32(r) : undefined;
  if (min > (page ? 65536 : 4294967295) || (max !== undefined && max < min)) bad('invalid size limits');
  return { min, max };
};
const tbl = r => { const et = reftype(r); return { et, ...lim(r, false) } };
const gtype = r => { const t = vt(r), m = u8(r); if (m > 1) bad('invalid mutability'); return { t, mut: !!m } };
const numLit = v => Object.is(v, -0) ? '(-0)' : String(v);

// Constant expression: one instruction and end. Returns { op, a, t }.
const cexpr = (r, M, want) => {
  const op = u8(r); let c;
  switch (op) {
    case 0x41: c = { op, a: Number(BigInt.asIntN(32, sleb(r))), t: 'i' }; break;
    case 0x42: c = { op, a: BigInt.asIntN(64, sleb(r)), t: 'l' }; break;
    case 0x43: c = { op, a: fbytes(r, 4).getFloat32(0, true), t: 'f' }; break;
    case 0x44: c = { op, a: fbytes(r, 8).getFloat64(0, true), t: 'd' }; break;
    case 0x23: { const g = idx(u32(r), M.glob.length); c = { op, a: g, t: M.glob[g].t }; break }
    case 0xd0: c = { op, t: reftype(r) }; break;
    case 0xd2: c = { op, a: idx(u32(r), M.fn.length), t: 'F' }; break;
    default: bad('unsupported constant expression');
  }
  if (u8(r) !== 0x0b) bad('constant expression must end');
  if (want && c.t !== want) bad('type mismatch in constant expression');
  return c;
};
const cval = (c, R) => c.op === 0x23 ? R.g[c.a].v : c.op === 0xd0 ? null : c.op === 0xd2 ? R.x[c.a] : c.a;

const elemSeg = (r, M) => {
  const f = u32(r), fi = () => vec(r, r => ({ op: 0xd2, a: idx(u32(r), M.fn.length), t: 'F' }));
  const ei = want => vec(r, r => { const c = cexpr(r, M); if (want && c.t !== want) bad('type mismatch in element'); return c });
  const kind = () => { if (u8(r) !== 0) bad('invalid element kind') }, off = () => cexpr(r, M, 'i');
  switch (f) {
    case 0: { const o = off(); return { mode: 'a', tbl: 0, off: o, items: fi(), t: 'F' } }
    case 1: kind(); return { mode: 'p', items: fi(), t: 'F' };
    case 2: { const t = idx(u32(r), M.tbl.length), o = off(); kind(); return { mode: 'a', tbl: t, off: o, items: fi(), t: 'F' } }
    case 3: kind(); return { mode: 'd', items: fi(), t: 'F' };
    case 4: { const o = off(); return { mode: 'a', tbl: 0, off: o, items: ei('F'), t: 'F' } }
    case 5: { const t = reftype(r); return { mode: 'p', items: ei(t), t } }
    case 6: { const t0 = idx(u32(r), M.tbl.length), o = off(), t = reftype(r); return { mode: 'a', tbl: t0, off: o, items: ei(t), t } }
    case 7: { const t = reftype(r); return { mode: 'd', items: ei(t), t } }
    default: bad('invalid element segment flags');
  }
};
const dataSeg = (r, M) => {
  const f = u32(r);
  if (f === 1) return { mode: 'p', bytes: bytesOf(r) };
  if (f !== 0 && f !== 2) bad('invalid data segment flags');
  if (!M.mem.length) bad('data segment without memory');
  const mem = f === 2 ? idx(u32(r), M.mem.length) : 0, o = cexpr(r, M, 'i');
  return { mode: 'a', mem, off: o, bytes: bytesOf(r) };
};

// Decodes a module and translates each defined function body to JS source.
function parse(b) {
  const r = rd(b, 0, b.length);
  if (b.length < 8 || b[0] || b[1] !== 0x61 || b[2] !== 0x73 || b[3] !== 0x6d) bad('expected magic word 00 61 73 6d');
  if (b[4] !== 1 || b[5] || b[6] || b[7]) bad('expected version 01 00 00 00');
  r.p = 8;
  const M = { types: [], imp: [], fn: [], nimpF: 0, tbl: [], tdef: [], mem: [], mdef: [], glob: [], gdef: [], exp: [], start: -1, elem: [], data: [], dcount: -1, src: [], cust: [] };
  let last = -1;
  while (r.p < r.e) {
    const id = u8(r), size = u32(r), end = r.p + size;
    if (end > r.e) bad('section extends past end of module');
    const s = rd(b, r.p, end);
    if (id) { const k = ORDER.indexOf(id); if (k < 0) bad(`unknown section code #0x${id.toString(16)}`); if (k <= last) bad('unexpected section order'); last = k }
    switch (id) {
      case 0: M.cust.push({ n: nm(s), b: b.slice(s.p, end) }); s.p = end; break;
      case 1: vec(s, s => {
        if (u8(s) !== 0x60) bad('invalid function type form');
        const p = vec(s, vt), q = vec(s, vt);
        M.types.push({ p, r: q, k: p.join('') + '>' + q.join('') });
      }); break;
      case 2: vec(s, s => {
        const m = nm(s), n = nm(s), k = u8(s);
        if (k === 0) { const t = idx(u32(s), M.types.length); M.fn.push(t); M.nimpF++; M.imp.push({ m, n, k, t: M.types[t] }) }
        else if (k === 1) { const t = tbl(s); M.tbl.push(t); M.imp.push({ m, n, k, t }) }
        else if (k === 2) { const t = lim(s, true); M.mem.push(t); M.imp.push({ m, n, k, t }) }
        else if (k === 3) { const t = gtype(s); M.glob.push(t); M.imp.push({ m, n, k, t }) }
        else bad('invalid import kind');
        if (M.mem.length > 1) bad('multiple memories');
      }); break;
      case 3: vec(s, s => M.fn.push(idx(u32(s), M.types.length))); break;
      case 4: vec(s, s => { const t = tbl(s); M.tbl.push(t); M.tdef.push(t) }); break;
      case 5: vec(s, s => { const t = lim(s, true); M.mem.push(t); M.mdef.push(t) }); if (M.mem.length > 1) bad('multiple memories'); break;
      case 6: vec(s, s => { const g = gtype(s); M.gdef.push({ ...g, c: cexpr(s, M, g.t) }); M.glob.push(g) }); break;
      case 7: vec(s, s => {
        const n = nm(s), k = u8(s), i = u32(s), n2 = [M.fn.length, M.tbl.length, M.mem.length, M.glob.length][k];
        if (n2 === undefined || i >= n2) bad('invalid export index');
        if (M.exp.some(e => e.n === n)) bad(`duplicate export name '${n}'`);
        M.exp.push({ n, k, i });
      }); break;
      case 8: M.start = idx(u32(s), M.fn.length); if (M.types[M.fn[M.start]].p.length || M.types[M.fn[M.start]].r.length) bad('invalid start function'); break;
      case 9: vec(s, s => {
        const e = elemSeg(s, M);
        if (e.mode === 'a' && (!M.tbl[e.tbl] || M.tbl[e.tbl].et !== e.t)) bad('element segment type does not match table');
        M.elem.push(e);
      }); break;
      case 12: M.dcount = u32(s); break;
      case 10: {
        const n = u32(s);
        if (n !== M.fn.length - M.nimpF) bad('function and code section have inconsistent lengths');
        for (let k = 0; k < n; k++) {
          const size = u32(s), e = s.p + size;
          if (e > s.e) bad('function body extends past end of section');
          const br = rd(b, s.p, e), locs = [];
          vec(br, br => { const c = u32(br), t = vt(br); if (locs.length + c > 50000) bad('too many locals'); for (let j = 0; j < c; j++) locs.push(t) });
          const abs = M.nimpF + k;
          const made = () => translate(M, abs, M.types[M.fn[abs]], locs, br); M.src.push(end - r.p > LAZY ? made : made());
          s.p = e;
        }
        break;
      }
      case 11: vec(s, s => M.data.push(dataSeg(s, M))); if (M.dcount >= 0 && M.data.length !== M.dcount) bad('data count and data section have inconsistent lengths'); break;
      default: bad(`unknown section code #0x${id.toString(16)}`);
    }
    if (s.p !== end) bad('section was shorter than expected size');
    r.p = end;
  }
  if (M.src.length !== M.fn.length - M.nimpF) bad('function and code section have inconsistent lengths');
  if (M.dcount >= 0 && M.data.length !== M.dcount) bad('data count and data section have inconsistent lengths');
  return M;
}

// ---- translation of one function body.
// Operand stack entries are { t, e, lz }: e is a JS expression, lz means it is
// pure and not yet stored. Eager results go to slot s<depth>. Before any
// statement that overwrites a slot, or a local, every lazy entry is stored.
const TRAP = new Set([0x6d, 0x6e, 0x6f, 0x70, 0x7f, 0x80, 0x81, 0x82, 0xa8, 0xa9, 0xaa, 0xab, 0xae, 0xaf, 0xb0, 0xb1]);
const NUM = {
  0x45: ['i>i', '$0?0:1'], 0x46: ['ii>i', '$0===$1?1:0'], 0x47: ['ii>i', '$0!==$1?1:0'], 0x48: ['ii>i', '$0<$1?1:0'],
  0x49: ['ii>i', '($0>>>0)<($1>>>0)?1:0'], 0x4a: ['ii>i', '$0>$1?1:0'], 0x4b: ['ii>i', '($0>>>0)>($1>>>0)?1:0'],
  0x4c: ['ii>i', '$0<=$1?1:0'], 0x4d: ['ii>i', '($0>>>0)<=($1>>>0)?1:0'], 0x4e: ['ii>i', '$0>=$1?1:0'], 0x4f: ['ii>i', '($0>>>0)>=($1>>>0)?1:0'],
  0x50: ['l>i', '$0===0n?1:0'], 0x51: ['ll>i', '$0===$1?1:0'], 0x52: ['ll>i', '$0!==$1?1:0'], 0x53: ['ll>i', '$0<$1?1:0'],
  0x54: ['ll>i', 'H.U($0)<H.U($1)?1:0'], 0x55: ['ll>i', '$0>$1?1:0'], 0x56: ['ll>i', 'H.U($0)>H.U($1)?1:0'],
  0x57: ['ll>i', '$0<=$1?1:0'], 0x58: ['ll>i', 'H.U($0)<=H.U($1)?1:0'], 0x59: ['ll>i', '$0>=$1?1:0'], 0x5a: ['ll>i', 'H.U($0)>=H.U($1)?1:0'],
  0x5b: ['ff>i', '$0===$1?1:0'], 0x5c: ['ff>i', '$0!==$1?1:0'], 0x5d: ['ff>i', '$0<$1?1:0'], 0x5e: ['ff>i', '$0>$1?1:0'], 0x5f: ['ff>i', '$0<=$1?1:0'], 0x60: ['ff>i', '$0>=$1?1:0'],
  0x61: ['dd>i', '$0===$1?1:0'], 0x62: ['dd>i', '$0!==$1?1:0'], 0x63: ['dd>i', '$0<$1?1:0'], 0x64: ['dd>i', '$0>$1?1:0'], 0x65: ['dd>i', '$0<=$1?1:0'], 0x66: ['dd>i', '$0>=$1?1:0'],
  0x67: ['i>i', 'Math.clz32($0)'], 0x68: ['i>i', 'H.ctz($0)'], 0x69: ['i>i', 'H.pop($0)'],
  0x6a: ['ii>i', '(($0+$1)|0)'], 0x6b: ['ii>i', '(($0-$1)|0)'], 0x6c: ['ii>i', 'Math.imul($0,$1)'],
  0x6d: ['ii>i', 'H.ds($0,$1)'], 0x6e: ['ii>i', 'H.du($0,$1)'], 0x6f: ['ii>i', 'H.rs($0,$1)'], 0x70: ['ii>i', 'H.ru($0,$1)'],
  0x71: ['ii>i', '($0&$1)'], 0x72: ['ii>i', '($0|$1)'], 0x73: ['ii>i', '($0^$1)'], 0x74: ['ii>i', '($0<<$1)'], 0x75: ['ii>i', '($0>>$1)'],
  0x76: ['ii>i', '(($0>>>$1)|0)'], 0x77: ['ii>i', 'H.rotl($0,$1)'], 0x78: ['ii>i', 'H.rotr($0,$1)'],
  0x79: ['l>l', 'H.clz64($0)'], 0x7a: ['l>l', 'H.ctz64($0)'], 0x7b: ['l>l', 'H.pop64($0)'],
  0x7c: ['ll>l', 'H.I($0+$1)'], 0x7d: ['ll>l', 'H.I($0-$1)'], 0x7e: ['ll>l', 'H.I($0*$1)'],
  0x7f: ['ll>l', 'H.ds64($0,$1)'], 0x80: ['ll>l', 'H.du64($0,$1)'], 0x81: ['ll>l', 'H.rs64($0,$1)'], 0x82: ['ll>l', 'H.ru64($0,$1)'],
  0x83: ['ll>l', '($0&$1)'], 0x84: ['ll>l', '($0|$1)'], 0x85: ['ll>l', '($0^$1)'],
  0x86: ['ll>l', 'H.shl64($0,$1)'], 0x87: ['ll>l', 'H.shr64s($0,$1)'], 0x88: ['ll>l', 'H.shr64u($0,$1)'], 0x89: ['ll>l', 'H.rotl64($0,$1)'], 0x8a: ['ll>l', 'H.rotr64($0,$1)'],
  0x8b: ['f>f', 'Math.abs($0)'], 0x8c: ['f>f', '(-$0)'], 0x8d: ['f>f', 'Math.ceil($0)'], 0x8e: ['f>f', 'Math.floor($0)'], 0x8f: ['f>f', 'Math.trunc($0)'],
  0x90: ['f>f', 'H.near($0)'], 0x91: ['f>f', 'Math.fround(Math.sqrt($0))'],
  0x92: ['ff>f', 'Math.fround($0+$1)'], 0x93: ['ff>f', 'Math.fround($0-$1)'], 0x94: ['ff>f', 'Math.fround($0*$1)'], 0x95: ['ff>f', 'Math.fround($0/$1)'],
  0x96: ['ff>f', 'H.min($0,$1)'], 0x97: ['ff>f', 'H.max($0,$1)'], 0x98: ['ff>f', 'H.cps($0,$1)'],
  0x99: ['d>d', 'Math.abs($0)'], 0x9a: ['d>d', '(-$0)'], 0x9b: ['d>d', 'Math.ceil($0)'], 0x9c: ['d>d', 'Math.floor($0)'], 0x9d: ['d>d', 'Math.trunc($0)'],
  0x9e: ['d>d', 'H.near($0)'], 0x9f: ['d>d', 'Math.sqrt($0)'],
  0xa0: ['dd>d', '($0+$1)'], 0xa1: ['dd>d', '($0-$1)'], 0xa2: ['dd>d', '($0*$1)'], 0xa3: ['dd>d', '($0/$1)'],
  0xa4: ['dd>d', 'H.min($0,$1)'], 0xa5: ['dd>d', 'H.max($0,$1)'], 0xa6: ['dd>d', 'H.cps($0,$1)'],
  0xa7: ['l>i', 'Number(BigInt.asIntN(32,$0))'], 0xa8: ['f>i', 'H.ts32($0)'], 0xa9: ['f>i', 'H.tu32($0)'], 0xaa: ['d>i', 'H.ts32($0)'], 0xab: ['d>i', 'H.tu32($0)'],
  0xac: ['i>l', 'BigInt($0)'], 0xad: ['i>l', 'BigInt($0>>>0)'], 0xae: ['f>l', 'H.ts64($0)'], 0xaf: ['f>l', 'H.tu64($0)'], 0xb0: ['d>l', 'H.ts64($0)'], 0xb1: ['d>l', 'H.tu64($0)'],
  0xb2: ['i>f', 'Math.fround($0)'], 0xb3: ['i>f', 'Math.fround($0>>>0)'], 0xb4: ['l>f', 'H.l2f($0)'], 0xb5: ['l>f', 'H.ul2f($0)'], 0xb6: ['d>f', 'Math.fround($0)'],
  0xb7: ['i>d', '$0'], 0xb8: ['i>d', '($0>>>0)'], 0xb9: ['l>d', 'Number($0)'], 0xba: ['l>d', 'Number(H.U($0))'], 0xbb: ['f>d', '$0'],
  0xbc: ['f>i', 'H.f2i($0)'], 0xbd: ['d>l', 'H.d2l($0)'], 0xbe: ['i>f', 'H.i2f($0)'], 0xbf: ['l>d', 'H.l2d($0)'],
  0xc0: ['i>i', '($0<<24>>24)'], 0xc1: ['i>i', '($0<<16>>16)'], 0xc2: ['l>l', 'BigInt.asIntN(8,$0)'], 0xc3: ['l>l', 'BigInt.asIntN(16,$0)'], 0xc4: ['l>l', 'BigInt.asIntN(32,$0)'],
};
const SAT = [['f>i', 'H.ss32($0)'], ['f>i', 'H.su32($0)'], ['d>i', 'H.ss32($0)'], ['d>i', 'H.su32($0)'], ['f>l', 'H.ss64($0)'], ['f>l', 'H.su64($0)'], ['d>l', 'H.ss64($0)'], ['d>l', 'H.su64($0)']];
// SIMD: the instructions on whole vectors and on byte lanes.
const V = { 14: ['vv>v', 'H.v((i)=>$0[i]??0,$1)'], 15: ['i>v', 'new Uint8Array(16).fill($0)'], 77: ['v>v', 'H.v(x=>~x,$0)'], 82: ['vvv>v', 'H.v((x,y)=>x|y,H.v((x,y)=>x&y,$0,$2),H.v((x,y)=>x&~y,$1,$2))'],
  83: ['v>i', '($0.some(x=>x)|0)'], 99: ['v>i', '($0.every(x=>x)|0)'], 100: ['v>i', 'H.mask($0)'], 107: ['vi>v', 'H.v(x=>x<<($1&7),$0)'], 108: ['vi>v', 'H.v(x=>x<<24>>24>>($1&7),$0)'], 109: ['vi>v', 'H.v(x=>x>>($1&7),$0)'] };
for (const [n, e] of [[78, 'x&y'], [79, 'x&~y'], [80, 'x|y'], [81, 'x^y'], [110, 'x+y'], [113, 'x-y'], [35, '-(x===y)'], [36, '-(x!==y)'], ...['<', '>', '<=', '>='].flatMap((o, i) => [[37 + 2 * i, `-(x<<24${o}y<<24)`], [38 + 2 * i, `-(x${o}y)`]])]) V[n] = ['vv>v', `H.v((x,y)=>${e},$0,$1)`];
// [result type, size, template]; $E is the checked address. Aligned words go through typed arrays, which are faster than a DataView.
const LD = {
  0x28: ['i', 4, '$E&3?DV.getInt32($E,true):I32[$E>>>2]'], 0x29: ['l', 8, 'DV.getBigInt64($E,true)'], 0x2a: ['f', 4, '$E&3?DV.getFloat32($E,true):F32[$E>>>2]'], 0x2b: ['d', 8, '$E&7?DV.getFloat64($E,true):F64[$E>>>3]'],
  0x2c: ['i', 1, '(U8[$E]<<24>>24)'], 0x2d: ['i', 1, 'U8[$E]'], 0x2e: ['i', 2, 'DV.getInt16($E,true)'], 0x2f: ['i', 2, 'DV.getUint16($E,true)'],
  0x30: ['l', 1, 'BigInt(U8[$E]<<24>>24)'], 0x31: ['l', 1, 'BigInt(U8[$E])'], 0x32: ['l', 2, 'BigInt(DV.getInt16($E,true))'], 0x33: ['l', 2, 'BigInt(DV.getUint16($E,true))'],
  0x34: ['l', 4, 'BigInt(DV.getInt32($E,true))'], 0x35: ['l', 4, 'BigInt(DV.getUint32($E,true))'], 0xfd00: ['v', 16, 'U8.slice($E,$E+16)'],
};
// [value type, size, statement]; the address is the first operand, the value the second.
const ST = {
  0x36: ['i', 4, '$E&3?DV.setInt32($E,$1,true):I32[$E>>>2]=$1'], 0x37: ['l', 8, 'DV.setBigInt64($E,$1,true)'], 0x38: ['f', 4, '$E&3?DV.setFloat32($E,$1,true):F32[$E>>>2]=$1'], 0x39: ['d', 8, '$E&7?DV.setFloat64($E,$1,true):F64[$E>>>3]=$1'],
  0x3a: ['i', 1, 'U8[$E]=$1'], 0x3b: ['i', 2, 'DV.setInt16($E,$1,true)'],
  0x3c: ['l', 1, 'U8[$E]=Number(BigInt.asUintN(8,$1))'], 0x3d: ['l', 2, 'DV.setInt16($E,Number(BigInt.asIntN(16,$1)),true)'], 0x3e: ['l', 4, 'DV.setInt32($E,Number(BigInt.asIntN(32,$1)),true)'], 0xfd0b: ['v', 16, 'U8.set($1,$E)'],
};
/** The loads and stores of a memory, each a function m<opcode>(address, offset, value), and set(), which takes the buffer that it has now. */
const access = new Function('H', 'OOB', `return m=>{let U8,DV,I32,F32,F64,n;return {set(){const b=m.b;U8=m.u8;DV=m.dv;I32=new Int32Array(b);F32=new Float32Array(b);F64=new Float64Array(b);n=m.n},${[LD, ST].flatMap(T => Object.entries(T).map(([op, [, size, tpl]]) => `m${op}(a,o,v){const e=(a>>>0)+o;if(e+${size}>n)H.tr(OOB);${T === LD ? 'return ' : ''}${tpl.replaceAll('$E', 'e').replaceAll('$1', 'v')}}`))}}}`)(H, OOB);

function translate(M, fi, ft, locs, br) {
  const LT = ft.p.concat(locs), out = [], st = [];
  const fs = [{ k: 'func', n: -1, b: 0, pt: [], rt: ft.r, u: false, pu: false, live: true, in: 0 }];
  const load = op => { const [t, size] = LD[op]; eager(t, ['i'], `m${op}($0,${memArg(size)})`) };
  const store = op => { const [t, size] = ST[op]; stmt(['i', t], `m${op}($0,${memArg(size)},$1)`) };
  let maxh = 0, lbl = 0, done = false;
  const top = () => fs[fs.length - 1];
  const E = s => { if (!top().u) out.push(s) };
  const push = (t, e, lz) => { st.push({ t, e, lz }); if (st.length > maxh) maxh = st.length };
  const pop = t => {
    const f = top();
    if (st.length <= f.b) { if (f.u) return { t: 'any', e: '0' }; bad('not enough operands on the stack') }
    const x = st.pop();
    if (t && x.t !== t && x.t !== 'any') bad(`type mismatch: expected ${NAME[t]}`);
    return x;
  };
  const pops = ts => ts.map((_, i) => pop(ts[ts.length - 1 - i])).reverse().map(x => x.e);
  const flush = () => st.forEach((x, i) => { if (x.lz) { E(`s${i}=${x.e};`); x.e = 's' + i; x.lz = false } });
  const P = x => /^\w+$/.test(x) ? x : `(${x})`;
  /** X, a value that is only tested, without the 1 and 0 that a comparison is made of. */
  const test = x => x.endsWith('?1:0') ? x.slice(0, -4) : !x.endsWith('?0:1') ? P(x) : '!' + P(test(x[0] === '(' ? x.slice(1, -5) : x.slice(0, -4)));
  const sub = (tpl, a) => tpl.replace(/\$(\d)/g, (_, i) => P(a[i]));
  const pure = (t, ts, tpl) => push(t, sub(tpl, pops(ts)), true);
  const eager = (t, ts, tpl) => { const a = pops(ts); flush(); const m = st.length; E(`s${m}=${sub(tpl, a)};`); push(t, 's' + m, false) };
  const stmt = (ts, tpl) => { const a = pops(ts); flush(); E(sub(tpl, a) + ';') };
  const checkTop = ts => {
    const f = top(); if (f.u) return;
    const n = ts.length;
    if (st.length - n < f.b) bad('not enough operands for branch');
    ts.forEach((t, i) => { if (st[st.length - n + i].t !== t) bad(`type mismatch in branch: expected ${NAME[t]}`) });
  };
  const lblTypes = d => { const F = fs[fs.length - 1 - d]; return F.k === 'loop' ? F.pt : F.rt };
  const depth = () => { const d = u32(br); if (d >= fs.length) bad('unknown label'); return d };
  const moves = (F, n) => {   // copies the top n (flushed) entries to the result slots of F
    if (top().u) return '';
    let s = '';
    for (let i = 0; i < n; i++) { const x = st[st.length - n + i]; if (x.e !== 's' + (F.b + i)) s += `s${F.b + i}=${x.e};` }
    return s;
  };
  const retv = n => top().u || n === 0 ? '' : n === 1 ? st[st.length - 1].e : `[${st.slice(st.length - n).map(x => x.e)}]`;
  const brStr = d => {
    const F = fs[fs.length - 1 - d], n = lblTypes(d).length;
    if (F.k === 'func') return `return ${retv(n)};`;
    return moves(F, n) + (F.k === 'loop' ? 'continue' : 'break') + ` B${F.n};`;
  };
  const markDead = () => { top().u = true; st.length = top().b };
  const finish = () => {   // reachable end of the top frame: results to its slots
    const f = top(), n = f.rt.length;
    if (f.u) return;
    if (st.length !== f.b + n) bad('type mismatch: wrong number of values at end of block');
    checkTop(f.rt); flush(); E(moves(f, n));
  };
  const open = (k, bk) => {
    const f = top(), pu = f.u, inn = bk.p.length, n = lbl++;
    let b = st.length;
    if (!pu) {
      if (st.length - inn < f.b) bad('not enough operands for block parameters');
      bk.p.forEach((t, i) => { if (st[st.length - inn + i].t !== t) bad('type mismatch in block parameters') });
      flush(); b = st.length - inn;
    }
    const fr = { k, n, b, pt: bk.p, rt: bk.r, u: pu, pu, live: !pu, in: inn, els: false };
    fs.push(fr);
    return fr;
  };
  const endFrame = () => {
    const f = top();
    if (f.k === 'if' && !f.els && f.pt.join() !== f.rt.join()) bad('type mismatch in if without else');
    finish();
    fs.pop();
    if (f.live) out.push(f.k === 'loop' ? `break B${f.n};}` : '}');
    st.length = f.b;
    f.rt.forEach((t, i) => push(t, 's' + (f.b + i), false));
  };
  const callE = (callee, t2) => {
    const a = pops(t2.p), m = st.length;
    flush();
    const n = t2.r.length, rhs = `${callee}(${a})`;
    const lhs = n === 0 ? '' : n === 1 ? `s${m}=` : `[${t2.r.map((_, i) => 's' + (m + i))}]=`;
    E(lhs + rhs + ';');
    t2.r.forEach((t, i) => push(t, 's' + (m + i), false));
  };
  const bt = () => {
    const x = br.b[br.p];
    if (x === 0x40) { br.p++; return { p: [], r: [] } }
    if (VT[x]) { br.p++; return { p: [], r: [VT[x]] } }
    const k = Number(sleb(br));
    return M.types[idx(k, M.types.length)];
  };
  const needMem = () => { if (!M.mem.length) bad('memory instruction without memory') };
  const memArg = size => { needMem(); const al = u32(br), off = u32(br); if (2 ** al > size) bad('alignment must not be larger than natural'); return off };
  const lidx = () => idx(u32(br), LT.length), gidx = () => idx(u32(br), M.glob.length), tidx = () => idx(u32(br), M.tbl.length);

  while (!done) {
    if (br.p >= br.e) bad('function body must end with "end" opcode');
    const op = u8(br);
    if (NUM[op]) {
      const [sig, tpl] = NUM[op], [ins, res] = sig.split('>');
      (TRAP.has(op) ? eager : pure)(res, [...ins], tpl);
      continue;
    }
    if (LD[op]) { load(op); continue }
    if (ST[op]) { store(op); continue }
    switch (op) {
      case 0x00: E('H.tr("unreachable");'); markDead(); break;
      case 0x01: break;
      case 0x02: open('block', bt()).live && out.push(`B${top().n}:{`); break;
      case 0x03: open('loop', bt()).live && out.push(`B${top().n}:for(;;){`); break;
      case 0x04: {
        const bk = bt(), c = pop('i').e, fr = open('if', bk);
        if (fr.live) { fr.pt.forEach((_, i) => out.push(`var q${fr.n}_${i}=s${fr.b + i};`)); out.push(`B${fr.n}:if(${test(c)}){`) }
        break;
      }
      case 0x05: {
        const f = top();
        if (f.k !== 'if' || f.els) bad('else without matching if');
        finish();
        if (f.live) out.push('}else{');
        f.els = true; f.u = f.pu; st.length = f.b;
        f.pt.forEach((t, i) => { push(t, 's' + (f.b + i), false); E(`s${f.b + i}=q${f.n}_${i};`) });
        break;
      }
      case 0x0b:
        if (fs.length === 1) {
          const f = top(), n = f.rt.length;
          if (!f.u) { if (st.length !== n) bad('type mismatch in function result'); checkTop(f.rt); flush(); if (n) E(`return ${retv(n)};`) }
          done = true;
        } else endFrame();
        break;
      case 0x0c: { const d = depth(); checkTop(lblTypes(d)); flush(); E(brStr(d)); markDead(); break }
      case 0x0d: { const d = depth(), c = pop('i').e; checkTop(lblTypes(d)); flush(); E(`if(${test(c)}){${brStr(d)}}`); break }
      case 0x0e: {
        const n = u32(br);
        if (n > br.e - br.p) bad('br_table vector exceeds body');
        const ls = Array.from({ length: n }, depth), dd = depth(), c = pop('i').e, ar = lblTypes(dd).length;
        ls.concat([dd]).forEach(d => { if (lblTypes(d).length !== ar) bad('arity mismatch in br_table'); checkTop(lblTypes(d)) });
        flush();
        E(`switch(${P(c)}>>>0){${ls.map((d, i) => `case ${i}:{${brStr(d)}}`).join('')}default:{${brStr(dd)}}}`);
        markDead();
        break;
      }
      case 0x0f: checkTop(fs[0].rt); E(`return ${retv(fs[0].rt.length)};`); markDead(); break;
      case 0x10: { const f = idx(u32(br), M.fn.length); callE(`R.f[${f}]`, M.types[M.fn[f]]); break }
      case 0x11: {
        const ti = idx(u32(br), M.types.length), tb = tidx(), t2 = M.types[ti];
        if (M.tbl[tb].et !== 'F') bad('call_indirect needs a funcref table');
        const ix = pop('i').e;
        callE(`R.ci(R.tb[${tb}],${P(ix)},"${t2.k}")`, t2);
        break;
      }
      case 0x1a: pop(); break;
      case 0x1b: case 0x1c: {
        if (op === 0x1c) { if (u32(br) !== 1) bad('invalid select arity'); vt(br) }
        const c = pop('i'), v2 = pop(), v1 = pop();
        if (v1.t !== v2.t && v1.t !== 'any' && v2.t !== 'any') bad('type mismatch in select');
        push(v1.t === 'any' ? v2.t : v1.t, `(${test(c.e)}?${P(v1.e)}:${P(v2.e)})`, true);
        break;
      }
      case 0x20: { const i = lidx(); push(LT[i], 'l' + i, true); break }
      case 0x21: { const i = lidx(), x = pop(LT[i]); flush(); E(`l${i}=${x.e};`); break }
      case 0x22: { const i = lidx(), x = pop(LT[i]); flush(); E(`l${i}=${x.e};`); push(LT[i], 'l' + i, true); break }
      case 0x23: { const g = gidx(); eager(M.glob[g].t, [], `R.g[${g}].v`); break }
      case 0x24: { const g = gidx(); if (!M.glob[g].mut) bad('global is immutable'); stmt([M.glob[g].t], `R.g[${g}].v=$0`); break }
      case 0x25: { const x = tidx(); eager(M.tbl[x].et, ['i'], `R.tg(${x},$0)`); break }
      case 0x26: { const x = tidx(); stmt(['i', M.tbl[x].et], `R.ts(${x},$0,$1)`); break }
      case 0x3f: { needMem(); if (u8(br)) bad('zero byte expected'); eager('i', [], 'R.m.n/65536'); break }
      case 0x40: { needMem(); if (u8(br)) bad('zero byte expected'); eager('i', ['i'], 'R.mg($0)'); break }
      case 0x41: push('i', String(Number(BigInt.asIntN(32, sleb(br)))), true); break;
      case 0x42: push('l', `${BigInt.asIntN(64, sleb(br))}n`, true); break;
      case 0x43: push('f', numLit(fbytes(br, 4).getFloat32(0, true)), true); break;
      case 0x44: push('d', numLit(fbytes(br, 8).getFloat64(0, true)), true); break;
      case 0xd0: push(reftype(br), 'null', true); break;
      case 0xd1: {
        const x = pop();
        if (x.t !== 'any' && x.t !== 'F' && x.t !== 'X') bad('ref.is_null needs a reference');
        push('i', `${P(x.e)}===null?1:0`, true);
        break;
      }
      case 0xd2: { const f = idx(u32(br), M.fn.length); push('F', `R.x[${f}]`, true); break }
      case 0xfc: {
        const s = u32(br);
        if (s < 8) { const [sig, tpl] = SAT[s], [ins, res] = sig.split('>'); pure(res, [...ins], tpl); break }
        const dsidx = () => { if (M.dcount < 0) bad('data count section required'); return idx(u32(br), M.dcount) };
        switch (s) {
          case 8: { const d = dsidx(); needMem(); if (u8(br)) bad('zero byte expected'); stmt(['i', 'i', 'i'], `R.mi(${d},$0,$1,$2)`); break }
          case 9: { const d = dsidx(); E(`R.dd[${d}]=new Uint8Array(0);`); break }
          case 10: { needMem(); if (u8(br) || u8(br)) bad('zero byte expected'); stmt(['i', 'i', 'i'], 'R.mc($0,$1,$2)'); break }
          case 11: { needMem(); if (u8(br)) bad('zero byte expected'); stmt(['i', 'i', 'i'], 'R.mf($0,$1,$2)'); break }
          case 12: { const e = idx(u32(br), M.elem.length), t = tidx(); stmt(['i', 'i', 'i'], `R.ti(${t},${e},$0,$1,$2)`); break }
          case 13: { const e = idx(u32(br), M.elem.length); E(`R.ed[${e}]=[];`); break }
          case 14: { const d = tidx(), sr = tidx(); stmt(['i', 'i', 'i'], `R.tc(${d},${sr},$0,$1,$2)`); break }
          case 15: { const x = tidx(); eager('i', [M.tbl[x].et, 'i'], `R.tgr(${x},$0,$1)`); break }
          case 16: { const x = tidx(); eager('i', [], `R.tb[${x}].a.length`); break }
          case 17: { const x = tidx(); stmt(['i', M.tbl[x].et, 'i'], `R.tf(${x},$0,$1,$2)`); break }
          default: bad('unsupported 0xFC instruction');
        }
        break;
      }
      case 0xfd: {
        const n = u32(br), bs = () => { const v = fbytes(br, 16); return `[${new Uint8Array(v.buffer, v.byteOffset, 16)}]` };
        if (n === 0) load(0xfd00);
        else if (n === 11) store(0xfd0b);
        else if (n === 12) push('v', `new Uint8Array(${bs()})`, true);
        else if (n === 13) pure('v', ['v', 'v'], `H.shuf($0,$1,${bs()})`);
        else if (n === 21 || n === 22) { const l = idx(u8(br), 16); pure('i', ['v'], n === 21 ? `($0[${l}]<<24>>24)` : `$0[${l}]`) }
        else if (V[n]) { const [ins, res] = V[n][0].split('>'); pure(res, [...ins], V[n][1]) }
        else bad(`SIMD instruction ${n} is not supported`);
        break;
      }
      default:
        bad(op === 0xfe ? 'threads instructions are not supported'
          : op === 0x06 || op === 0x07 || op === 0x08 || op === 0x09 || op === 0x18 || op === 0x19 ? 'exception handling is not supported'
          : `invalid opcode 0x${op.toString(16)}`);
    }
  }
  if (br.p !== br.e) bad('operators remaining after end of function');
  const slots = Array.from({ length: maxh + 1 }, (_, i) => 's' + i);
  let src = `let ${slots};`;
  if (locs.length) src += `let ${locs.map((t, i) => `l${ft.p.length + i}=${ZERO[t]}`)};`;
  return src + out.join('');
}

// Compiles a translated body (lazily, on the first call).
const build = (src, np, R) => new Function('R', 'H', `${R.m ? `const {${[...new Set(src.match(/\bm\d+\b/g))]}}=R.m.io;` : ''}return function(${Array.from({ length: np }, (_, i) => 'l' + i)}){${src}}`)(R, H);

// ---- memory and table objects.
function memSet(m, b) { m.b = b; m.u8 = new Uint8Array(b); m.dv = new DataView(b); m.n = b.byteLength; (m.io ??= access(m)).set() }
function memGrow(m, d) {
  const old = m.n / PAGE, nw = old + d;
  if (nw > (m.max ?? 65536)) return -1;
  memSet(m, m.b.transfer(nw * PAGE));
  return old;
}
function tabGrow(t, d, v) {
  const old = t.a.length;
  if (old + d > (t.max ?? 4294967295)) return -1;
  for (let i = 0; i < d; i++) t.a.push(v);
  return old;
}

class Memory {
  constructor(d) {
    if (!d || typeof d !== 'object') throw new TypeError('WebAssembly.Memory(): Argument 0 must be a memory descriptor');
    const min = Number(d.initial), max = d.maximum === undefined ? undefined : Number(d.maximum);
    if (!(min >= 0 && min <= 65536) || (max !== undefined && (max < min || max > 65536))) throw new RangeError('WebAssembly.Memory(): Property \'initial\': value is above the upper bound');
    const m = Object.create(Memory.prototype);
    m.max = max;
    memSet(m, new ArrayBuffer(min * PAGE));
    return m;
  }
  get buffer() { return this.b }
  grow(d) {
    const r = memGrow(this, Number(d) >>> 0);
    if (r < 0) throw new RangeError('WebAssembly.Memory.grow(): Maximum memory size exceeded');
    return r;
  }
}
class Table {
  constructor(d, v) {
    if (!d || typeof d !== 'object') throw new TypeError('WebAssembly.Table(): Argument 0 must be a table descriptor');
    const et = d.element === 'anyfunc' || d.element === 'funcref' ? 'F' : d.element === 'externref' ? 'X' : bad('invalid element type');
    const min = Number(d.initial), max = d.maximum === undefined ? undefined : Number(d.maximum);
    const t = Object.create(Table.prototype);
    t.et = et; t.max = max;
    t.a = Array.from({ length: min }, () => v === undefined ? (et === 'X' ? undefined : null) : CV[et](v));
    return t;
  }
  get length() { return this.a.length }
  get(i) {
    if (!(i >>> 0 < this.a.length)) throw new RangeError('WebAssembly.Table.get(): invalid address ' + i + ' in ' + (this.et === 'F' ? 'funcref' : 'externref') + ' table of size ' + this.a.length);
    return this.a[i >>> 0];
  }
  set(i, v) {
    if (!(i >>> 0 < this.a.length)) throw new RangeError('WebAssembly.Table.set(): invalid address ' + i + ' in ' + (this.et === 'F' ? 'funcref' : 'externref') + ' table of size ' + this.a.length);
    this.a[i >>> 0] = CV[this.et](v);
  }
  grow(d, v) {
    const r = tabGrow(this, Number(d) >>> 0, v === undefined ? (this.et === 'X' ? undefined : null) : CV[this.et](v));
    if (r < 0) throw new RangeError('WebAssembly.Table.grow(): failed to grow table by ' + d);
    return r;
  }
}
const newGlobal = (t, mut, v) => { const g = Object.create(Global.prototype); g.t = t; g.mut = mut; g.v = v === undefined ? DEF[t] : CV[t](v); return g };
class Global {
  constructor(d, v) {
    if (!d || typeof d !== 'object') throw new TypeError('WebAssembly.Global(): Argument 0 must be a global descriptor');
    const t = { i32: 'i', i64: 'l', f32: 'f', f64: 'd', anyfunc: 'F', funcref: 'F', externref: 'X' }[d.value];
    if (!t) throw new TypeError('WebAssembly.Global(): Descriptor property \'value\' must be a WebAssembly type');
    return newGlobal(t, !!d.mutable, v);
  }
  get value() { return this.v }
  set value(v) {
    if (!this.mut) throw new TypeError('set WebAssembly.Global.value: Can\'t set the value of an immutable global.');
    this.v = CV[this.t](v);
  }
  valueOf() { return this.v }
}

// ---- instantiation: build the runtime object R for one instance.
const hostFn = (fn, ft) => {
  const RC = { i: v => v | 0, l: v => BigInt.asIntN(64, v), f: v => Math.fround(v), d: v => +v, F: v => v, X: v => v };
  return (...a) => {
    const r = fn(...a), n = ft.r.length;
    if (n === 0) return;
    if (n === 1) return RC[ft.r[0]](r);
    const arr = [...r];
    if (arr.length !== n) throw new TypeError('multi-return length mismatch');
    return arr.map((v, i) => RC[ft.r[i]](v));
  };
};
const exportFn = (R, j, ft) => {
  const x = (...a) => R.f[j](...ft.p.map((t, i) => CV[t](a[i])));
  SIG.set(x, ft.k);
  return Object.defineProperties(x, { length: { value: ft.p.length, configurable: true }, name: { value: String(j), configurable: true } });
};
function link(M, imp) {
  const R = { f: [], x: [], g: [], tb: [], m: null, dd: M.data.map(d => d.bytes), ed: [] };
  if (M.imp.length && (imp === null || (typeof imp !== 'object' && typeof imp !== 'function'))) throw new TypeError('WebAssembly.Instance(): Imports argument must be present and must be an object');
  R.mg = d => memGrow(R.m, d >>> 0);
  R.mi = (k, d, s, n) => { d >>>= 0; s >>>= 0; n >>>= 0; const seg = R.dd[k]; if (s + n > seg.length || d + n > R.m.n) H.tr(OOB); R.m.u8.set(seg.subarray(s, s + n), d) };
  R.mc = (d, s, n) => { d >>>= 0; s >>>= 0; n >>>= 0; if (s + n > R.m.n || d + n > R.m.n) H.tr(OOB); R.m.u8.copyWithin(d, s, s + n) };
  R.mf = (d, v, n) => { d >>>= 0; n >>>= 0; if (d + n > R.m.n) H.tr(OOB); R.m.u8.fill(v, d, d + n) };
  const tchk = (t, i, n) => { if (i + n > t.a.length) H.tr(TOOB) };
  R.ti = (t, k, d, s, n) => { d >>>= 0; s >>>= 0; n >>>= 0; const tb = R.tb[t], seg = R.ed[k]; if (s + n > seg.length) H.tr('element segment out of bounds'); tchk(tb, d, n); for (let i = 0; i < n; i++) tb.a[d + i] = seg[s + i] };
  R.tc = (dst, src, d, s, n) => { d >>>= 0; s >>>= 0; n >>>= 0; const A = R.tb[dst], B = R.tb[src]; tchk(A, d, n); tchk(B, s, n); B.a.slice(s, s + n).forEach((v, i) => { A.a[d + i] = v }) };
  R.tf = (t, i, v, n) => { i >>>= 0; n >>>= 0; const tb = R.tb[t]; tchk(tb, i, n); for (let j = 0; j < n; j++) tb.a[i + j] = v };
  R.tg = (t, i) => { i >>>= 0; const tb = R.tb[t]; tchk(tb, i, 1); return tb.a[i] };
  R.ts = (t, i, v) => { i >>>= 0; const tb = R.tb[t]; tchk(tb, i, 1); tb.a[i] = v };
  R.tgr = (t, v, n) => tabGrow(R.tb[t], n >>> 0, v);
  R.ci = (t, i, k) => { i >>>= 0; if (i >= t.a.length) H.tr(TOOB); const f = t.a[i]; if (f === null || SIG.get(f) !== k) H.tr(SIGM); return f };
  M.imp.forEach((im, i) => {
    const mo = imp[im.m];
    if (mo === null || (typeof mo !== 'object' && typeof mo !== 'function')) throw new TypeError(`WebAssembly.Instance(): Import #${i} "${im.m}": module is not an object or function`);
    const v = mo[im.n], w = `WebAssembly.Instance(): Import #${i} "${im.m}" "${im.n}": `;
    if (im.k === 0) {
      if (typeof v !== 'function') throw new LinkError(w + 'function import requires a callable');
      if (SIG.has(v) && SIG.get(v) !== im.t.k) throw new LinkError(w + 'imported function does not match the expected type');
      const h = hostFn(v, im.t); R.f.push(h); R.x.push(SIG.has(v) ? v : (SIG.set(h, im.t.k), h)); // the type belongs to the import: one JS function may be imported at several
    } else if (im.k === 1) {
      if (!(v instanceof Table) || v.et !== im.t.et) throw new LinkError(w + 'table import requires a WebAssembly.Table');
      R.tb.push(v);
    } else if (im.k === 2) {
      if (!(v instanceof Memory)) throw new LinkError(w + 'memory import must be a WebAssembly.Memory object');
      if (v.n / PAGE < im.t.min) throw new LinkError(w + 'memory import has no sufficient size');
      R.m = v;
    } else {
      let g = v;
      if (!(v instanceof Global)) {
        if (im.t.mut || typeof v !== (im.t.t === 'l' ? 'bigint' : 'number')) throw new LinkError(w + 'global import must be a number, valid Wasm reference, or WebAssembly.Global object');
        g = newGlobal(im.t.t, false, v);
      } else if (v.t !== im.t.t || v.mut !== im.t.mut) throw new LinkError(w + 'imported global does not match the expected type');
      R.g.push(g);
    }
  });
  M.src.forEach((src, k) => {
    const j = M.nimpF + k, ft = M.types[M.fn[j]];
    R.x.push(exportFn(R, j, ft));
    R.f.push((...a) => (R.f[j] = build(typeof src === 'function' ? src() : src, ft.p.length, R))(...a));
  });
  M.tdef.forEach(t => R.tb.push(newTable(t)));
  M.mdef.forEach(l => { R.m = Object.create(Memory.prototype); R.m.max = l.max; memSet(R.m, new ArrayBuffer(l.min * PAGE)) });
  M.gdef.forEach(g => R.g.push(newGlobal(g.t, g.mut, cval(g.c, R))));
  R.ed = M.elem.map(e => e.items.map(c => cval(c, R)));
  M.elem.forEach((e, k) => {
    if (e.mode === 'a') {
      const o = cval(e.off, R) >>> 0, tb = R.tb[e.tbl];
      if (o + e.items.length > tb.a.length) H.tr('WebAssembly.Instance(): ' + TOOB);
      R.ed[k].forEach((v, i) => { tb.a[o + i] = v });
    }
    if (e.mode !== 'p') R.ed[k] = [];
  });
  M.data.forEach((d, k) => {
    if (d.mode === 'a') {
      const o = cval(d.off, R) >>> 0;
      if (o + d.bytes.length > R.m.n) H.tr(`WebAssembly.Instance(): data segment ${k} is out of bounds (offset ${o}, length ${d.bytes.length}, memory size ${R.m.n})`);
      R.m.u8.set(d.bytes, o);
      R.dd[k] = new Uint8Array(0);
    }
  });
  const ex = Object.create(null);
  M.exp.forEach(e => { ex[e.n] = e.k === 2 ? R.m : [R.x, R.tb, null, R.g][e.k][e.i] });
  if (M.start >= 0) R.f[M.start]();
  return Object.freeze(ex);
}
const newTable = t => { const o = Object.create(Table.prototype); o.et = t.et; o.max = t.max; o.a = Array.from({ length: t.min }, () => null); return o };

// Bytes of a BufferSource.
const toBytes = b => {
  if (b instanceof ArrayBuffer) return new Uint8Array(b);
  if (ArrayBuffer.isView(b)) return new Uint8Array(b.buffer, b.byteOffset, b.byteLength);
  throw new TypeError('WebAssembly.Module(): Argument 0 must be a buffer source');
};
class Module {
  constructor(bytes) { const b = toBytes(bytes); MOD.set(this, parse(b.length > LAZY ? b.slice() : b)) }
  static exports(m) { return modOf(m).exp.map(e => ({ name: e.n, kind: KIND[e.k] })) }
  static imports(m) { return modOf(m).imp.map(e => ({ module: e.m, name: e.n, kind: KIND[e.k] })) }
  static customSections(m, name) {
    if (name === undefined) throw new TypeError('WebAssembly.Module.customSections(): Argument 1 is required');
    return modOf(m).cust.filter(c => c.n === name).map(c => c.b.buffer);
  }
}
const modOf = m => MOD.get(m) || (() => { throw new TypeError('WebAssembly.Module: Argument 0 must be a WebAssembly.Module') })();
class Instance {
  constructor(m, imports) {
    if (!(m instanceof Module)) throw new TypeError('WebAssembly.Instance(): Argument 0 must be a WebAssembly.Module');
    EX.set(this, link(modOf(m), imports));
  }
  get exports() { return EX.get(this) }
}

const WA = {
  Module, Instance, Memory, Table, Global, CompileError, LinkError, RuntimeError,
  validate: b => { try { parse(toBytes(b)); return true } catch (e) { if (e instanceof CompileError) return false; throw e } },
  compile: async b => new Module(b),
  instantiate: async (s, imp) => {
    if (s instanceof Module) return new Instance(s, imp);
    const module = new Module(s);
    return { module, instance: new Instance(module, imp) };
  },
};
for (const [C, tag] of [[Module, 'Module'], [Instance, 'Instance'], [Memory, 'Memory'], [Table, 'Table'], [Global, 'Global']]) Object.defineProperty(C.prototype, Symbol.toStringTag, { value: 'WebAssembly.' + tag, configurable: true });
Object.defineProperty(WA, Symbol.toStringTag, { value: 'WebAssembly', configurable: true });
for (const k of ['Module', 'Instance', 'Memory', 'Table', 'Global', 'CompileError', 'LinkError', 'RuntimeError']) Object.defineProperty(WA, k, { enumerable: false });

export default WA;
