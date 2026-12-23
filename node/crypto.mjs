// node:crypto: hashes, HMAC, KDFs, random, secret keys and AES over JS and getrandom. Asymmetric keys and TLS throw ERR_FEATURE_UNAVAILABLE_ON_PLATFORM.
const M32 = 0xffffffffn, M64 = (1n << 64n) - 1n;
// Constants are computed from primes: K is the fractional part of cube roots, the IVs of square roots.
const PR = []; for (let n = 2; PR.length < 80; n++) if (!PR.some((p) => n % p === 0)) PR.push(n);
const isqrt = (n) => { let x = 1n << BigInt((n.toString(2).length >> 1) + 1); for (;;) { const y = (x + n / x) >> 1n; if (y >= x) return x; x = y; } };
const icbrt = (n) => { let x = 1n << BigInt((n.toString(2).length / 3 | 0) + 1); for (;;) { const y = (2n * x + n / (x * x)) / 3n; if (y >= x) return x; x = y; } };
const K32 = PR.slice(0, 64).map((p) => Number(icbrt(BigInt(p) << 96n) & M32));
const K64 = PR.slice(0, 80).map((p) => icbrt(BigInt(p) << 192n) & M64);
const MD5K = Array.from({ length: 64 }, (_, i) => Math.floor(Math.abs(Math.sin(i + 1)) * 2 ** 32));
const MD5S = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
const SHA1K = [0x5a827999, 0x6ed9eba1, 0x8f1bbcdc, 0xca62c1d6];
const rotl = (x, n) => x << n | x >>> 32 - n;
// Block functions: s is the state (changed in place), v a DataView over the block bytes.
const md5 = (s, v) => {
  const W = Array.from({ length: 16 }, (_, i) => v.getUint32(4 * i, true));
  let [a, b, c, d] = s;
  for (let i = 0; i < 64; i++) {
    const f = i < 16 ? (b & c) | (~b & d) : i < 32 ? (d & b) | (~d & c) : i < 48 ? b ^ c ^ d : c ^ (b | ~d);
    const g = i < 16 ? i : i < 32 ? (5 * i + 1) & 15 : i < 48 ? (3 * i + 5) & 15 : (7 * i) & 15;
    const F = (f + a + MD5K[i] + W[g]) | 0;
    a = d; d = c; c = b; b = (b + rotl(F, MD5S[(i >> 4 << 2) + (i & 3)])) | 0;
  }
  [a, b, c, d].forEach((x, i) => { s[i] = (s[i] + x) | 0; });
};
const sha1 = (s, v) => {
  const W = Array.from({ length: 80 }, (_, t) => t < 16 ? v.getUint32(4 * t) : 0);
  for (let t = 16; t < 80; t++) W[t] = rotl(W[t - 3] ^ W[t - 8] ^ W[t - 14] ^ W[t - 16], 1);
  let [a, b, c, d, e] = s;
  for (let t = 0; t < 80; t++) {
    const f = t < 20 ? (b & c) | (~b & d) : t < 40 ? b ^ c ^ d : t < 60 ? (b & c) | (b & d) | (c & d) : b ^ c ^ d;
    const T = (rotl(a, 5) + f + e + SHA1K[t / 20 | 0] + W[t]) | 0;
    e = d; d = c; c = rotl(b, 30); b = a; a = T;
  }
  [a, b, c, d, e].forEach((x, i) => { s[i] = (s[i] + x) | 0; });
};
const W256 = new Array(64);
const sha256 = (s, v) => {
  const W = W256;
  for (let t = 0; t < 16; t++) W[t] = v.getUint32(4 * t);
  for (let t = 16; t < 64; t++) { const x = W[t - 15], y = W[t - 2]; W[t] = (W[t - 16] + ((x >>> 7 | x << 25) ^ (x >>> 18 | x << 14) ^ x >>> 3) + W[t - 7] + ((y >>> 17 | y << 15) ^ (y >>> 19 | y << 13) ^ y >>> 10)) | 0; }
  let [a, b, c, d, e, f, g, h] = s;
  for (let t = 0; t < 64; t++) {
    const T1 = (h + ((e >>> 6 | e << 26) ^ (e >>> 11 | e << 21) ^ (e >>> 25 | e << 7)) + ((e & f) ^ (~e & g)) + K32[t] + W[t]) | 0;
    const T2 = (((a >>> 2 | a << 30) ^ (a >>> 13 | a << 19) ^ (a >>> 22 | a << 10)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
    h = g; g = f; f = e; e = (d + T1) | 0; d = c; c = b; b = a; a = (T1 + T2) | 0;
  }
  s[0] = (s[0] + a) | 0; s[1] = (s[1] + b) | 0; s[2] = (s[2] + c) | 0; s[3] = (s[3] + d) | 0;
  s[4] = (s[4] + e) | 0; s[5] = (s[5] + f) | 0; s[6] = (s[6] + g) | 0; s[7] = (s[7] + h) | 0;
};
// SHA-512 on 32-bit halves (hi, lo) inside a block; the state is kept as BigInts between blocks.
const KH = K64.map((x) => Number(x >> 32n)), KL = K64.map((x) => Number(x & M32));
const WH = new Array(80), WL = new Array(80);
const sha512 = (s, v) => {
  for (let t = 0; t < 16; t++) { WH[t] = v.getUint32(8 * t); WL[t] = v.getUint32(8 * t + 4); }
  for (let t = 16; t < 80; t++) {
    const ah = WH[t - 15], al = WL[t - 15], bh = WH[t - 2], bl = WL[t - 2];
    const s0h = (ah >>> 1 | al << 31) ^ (ah >>> 8 | al << 24) ^ ah >>> 7, s0l = (al >>> 1 | ah << 31) ^ (al >>> 8 | ah << 24) ^ (al >>> 7 | ah << 25);
    const s1h = (bh >>> 19 | bl << 13) ^ (bl >>> 29 | bh << 3) ^ bh >>> 6, s1l = (bl >>> 19 | bh << 13) ^ (bh >>> 29 | bl << 3) ^ (bl >>> 6 | bh << 26);
    const lo = WL[t - 16] + (s0l >>> 0) + WL[t - 7] + (s1l >>> 0);
    WH[t] = (WH[t - 16] + (s0h >>> 0) + WH[t - 7] + (s1h >>> 0) + Math.floor(lo / 4294967296)) >>> 0; WL[t] = lo >>> 0;
  }
  const H = s.map((x) => Number(x >> 32n)), L = s.map((x) => Number(x & M32));
  let [ah, bh, ch, dh, eh, fh, gh, hh] = H, [al, bl, cl, dl, el, fl, gl, hl] = L;
  for (let t = 0; t < 80; t++) {
    const S1h = (eh >>> 14 | el << 18) ^ (eh >>> 18 | el << 14) ^ (el >>> 9 | eh << 23), S1l = (el >>> 14 | eh << 18) ^ (el >>> 18 | eh << 14) ^ (eh >>> 9 | el << 23);
    const chh = (eh & fh) ^ (~eh & gh), chl = (el & fl) ^ (~el & gl);
    const t1 = hl + (S1l >>> 0) + (chl >>> 0) + KL[t] + WL[t];
    const T1h = hh + (S1h >>> 0) + (chh >>> 0) + KH[t] + WH[t] + Math.floor(t1 / 4294967296), T1l = t1 >>> 0;
    const S0h = (ah >>> 28 | al << 4) ^ (al >>> 2 | ah << 30) ^ (al >>> 7 | ah << 25), S0l = (al >>> 28 | ah << 4) ^ (ah >>> 2 | al << 30) ^ (ah >>> 7 | al << 25);
    const mjh = (ah & bh) ^ (ah & ch) ^ (bh & ch), mjl = (al & bl) ^ (al & cl) ^ (bl & cl);
    const t2 = (S0l >>> 0) + (mjl >>> 0), T2h = (S0h >>> 0) + (mjh >>> 0) + Math.floor(t2 / 4294967296), T2l = t2 >>> 0;
    const el2 = dl + T1l, eh2 = (dh + T1h + Math.floor(el2 / 4294967296)) >>> 0;
    const al2 = T1l + T2l, ah2 = (T1h + T2h + Math.floor(al2 / 4294967296)) >>> 0;
    hh = gh; hl = gl; gh = fh; gl = fl; fh = eh; fl = el; el = el2 >>> 0; eh = eh2; dh = ch; dl = cl; ch = bh; cl = bl; bh = ah; bl = al; al = al2 >>> 0; ah = ah2;
  }
  const R = [[ah, al], [bh, bl], [ch, cl], [dh, dl], [eh, el], [fh, fl], [gh, gl], [hh, hl]];
  R.forEach(([x, y], i) => { s[i] = (s[i] + (BigInt(x >>> 0) << 32n | BigInt(y >>> 0))) & M64; });
};
// Name, block bytes, length-field bytes, little-endian words (le), word bits, digest bytes, initial state, block function.
const ALG = {
  md5: { bs: 64, lb: 8, le: true, w: 32, len: 16, iv: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476], blk: md5 },
  sha1: { bs: 64, lb: 8, w: 32, len: 20, iv: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0], blk: sha1 },
  sha224: { bs: 64, lb: 8, w: 32, len: 28, iv: PR.slice(8, 16).map((p) => Number(isqrt(BigInt(p) << 128n) & M32)), blk: sha256 },
  sha256: { bs: 64, lb: 8, w: 32, len: 32, iv: PR.slice(0, 8).map((p) => Number(isqrt(BigInt(p) << 64n) & M32)), blk: sha256 },
  sha384: { bs: 128, lb: 16, w: 64, len: 48, iv: PR.slice(8, 16).map((p) => isqrt(BigInt(p) << 128n) & M64), blk: sha512 },
  sha512: { bs: 128, lb: 16, w: 64, len: 64, iv: PR.slice(0, 8).map((p) => isqrt(BigInt(p) << 128n) & M64), blk: sha512 },
};
// Streaming state: { a: algorithm, s: state, b: pending block, v: DataView of b, n: pending bytes, t: total bytes }.
const hs = (a) => { const b = new Uint8Array(a.bs); return { a, s: a.iv.slice(), b, v: new DataView(b.buffer), n: 0, t: 0 }; };
const clone = (h) => { const c = { ...h, s: h.s.slice(), b: h.b.slice() }; c.v = new DataView(c.b.buffer); return c; };
const feed = (h, d) => { for (let i = 0; i < d.length;) { const k = Math.min(d.length - i, h.a.bs - h.n); h.b.set(d.subarray(i, i + k), h.n); h.n += k; i += k; if (h.n === h.a.bs) { h.a.blk(h.s, h.v); h.n = 0; } } };
const upd = (h, d) => { h.t += d.length; feed(h, d); };
const fin = (h) => {
  const a = h.a, k = (a.bs - (h.n + 1 + a.lb) % a.bs) % a.bs, tail = new Uint8Array(1 + k + a.lb), bits = BigInt(h.t) * 8n;
  tail[0] = 0x80;
  for (let i = 0; i < a.lb; i++) tail[a.le ? 1 + k + i : tail.length - 1 - i] = Number(bits >> BigInt(8 * i) & 255n);
  feed(h, tail);
  const u = new Uint8Array(h.s.length * a.w / 8), v = new DataView(u.buffer);
  h.s.forEach((x, i) => a.w === 64 ? v.setBigUint64(8 * i, x) : v.setUint32(4 * i, x, !!a.le));
  return u.slice(0, a.len);
};
const digest = (a, ...ds) => { const h = hs(a); for (const d of ds) upd(h, d); return fin(h); };
// HMAC keeps the states after the ipad and opad blocks, so each PRF call only clones them.
const hmacKey = (a, key) => {
  if (key.length > a.bs) key = digest(a, key);
  const p = new Uint8Array(a.bs); p.set(key);
  const i = hs(a), o = hs(a); upd(i, p.map((x) => x ^ 0x36)); upd(o, p.map((x) => x ^ 0x5c));
  return { i, o };
};
const prf = (k, ...ds) => { const h = clone(k.i); for (const d of ds) upd(h, d); const g = clone(k.o); upd(g, fin(h)); return fin(g); };
const pbkdf2 = (a, pw, salt, iter, len) => {
  const k = hmacKey(a, pw), out = new Uint8Array(len);
  for (let b = 1, off = 0; off < len; b++, off += a.len) {
    let u = prf(k, salt, Uint8Array.of(b >>> 24, b >> 16 & 255, b >> 8 & 255, b & 255)); const t = u.slice();
    for (let j = 1; j < iter; j++) { u = prf(k, u); for (let x = 0; x < t.length; x++) t[x] ^= u[x]; }
    out.set(t.subarray(0, Math.min(a.len, len - off)), off);
  }
  return out;
};
const hkdf = (a, ikm, salt, info, len) => {
  const prk = prf(hmacKey(a, salt.length ? salt : new Uint8Array(a.len)), ikm), out = new Uint8Array(len);
  let t = new Uint8Array(0);
  for (let i = 1, off = 0; off < len; i++, off += a.len) { t = prf(hmacKey(a, prk), t, info, Uint8Array.of(i)); out.set(t.subarray(0, Math.min(a.len, len - off)), off); }
  return out;
};
// scrypt (RFC 7914): Salsa20/8 core, BlockMix and ROMix over 32-bit words.
const SZ = new Uint32Array(16), ST = new Uint32Array(16), R = (a, n) => a << n | a >>> 32 - n;
// Salsa20/8 core: X := X + Salsa(X ^ B[o..o+16]), in place.
const salsa8 = (X, B, o) => {
  const x = SZ;
  for (let i = 0; i < 16; i++) ST[i] = x[i] = X[i] ^ B[o + i];
  for (let i = 0; i < 8; i += 2) {
    x[4] ^= R(x[0] + x[12], 7); x[8] ^= R(x[4] + x[0], 9); x[12] ^= R(x[8] + x[4], 13); x[0] ^= R(x[12] + x[8], 18);
    x[9] ^= R(x[5] + x[1], 7); x[13] ^= R(x[9] + x[5], 9); x[1] ^= R(x[13] + x[9], 13); x[5] ^= R(x[1] + x[13], 18);
    x[14] ^= R(x[10] + x[6], 7); x[2] ^= R(x[14] + x[10], 9); x[6] ^= R(x[2] + x[14], 13); x[10] ^= R(x[6] + x[2], 18);
    x[3] ^= R(x[15] + x[11], 7); x[7] ^= R(x[3] + x[15], 9); x[11] ^= R(x[7] + x[3], 13); x[15] ^= R(x[11] + x[7], 18);
    x[1] ^= R(x[0] + x[3], 7); x[2] ^= R(x[1] + x[0], 9); x[3] ^= R(x[2] + x[1], 13); x[0] ^= R(x[3] + x[2], 18);
    x[6] ^= R(x[5] + x[4], 7); x[7] ^= R(x[6] + x[5], 9); x[4] ^= R(x[7] + x[6], 13); x[5] ^= R(x[4] + x[7], 18);
    x[11] ^= R(x[10] + x[9], 7); x[8] ^= R(x[11] + x[10], 9); x[9] ^= R(x[8] + x[11], 13); x[10] ^= R(x[9] + x[8], 18);
    x[12] ^= R(x[15] + x[14], 7); x[13] ^= R(x[12] + x[15], 9); x[14] ^= R(x[13] + x[12], 13); x[15] ^= R(x[14] + x[13], 18);
  }
  for (let i = 0; i < 16; i++) X[i] = ST[i] + x[i];
};
const blockMix = (B, r) => {
  const X = B.slice((2 * r - 1) * 16, 2 * r * 16), Y = new Uint32Array(B.length);
  for (let i = 0; i < 2 * r; i++) { salsa8(X, B, i * 16); Y.set(X, ((i & 1) * r + (i >> 1)) * 16); }
  return Y;
};
const roMix = (B, N, r) => {
  let X = B.slice(); const V = [];
  for (let i = 0; i < N; i++) { V.push(X); X = blockMix(X, r); }
  for (let i = 0; i < N; i++) { const Vj = V[X[(2 * r - 1) * 16] & (N - 1)]; for (let k = 0; k < X.length; k++) X[k] ^= Vj[k]; X = blockMix(X, r); }
  return X;
};
const scrypt = (pw, salt, N, r, p, len) => {
  const B = pbkdf2(ALG.sha256, pw, salt, 1, p * 128 * r), dv = new DataView(B.buffer);
  for (let i = 0; i < p; i++) {
    const W = Uint32Array.from({ length: 32 * r }, (_, k) => dv.getUint32(i * 128 * r + 4 * k, true)), X = roMix(W, N, r);
    X.forEach((x, k) => dv.setUint32(i * 128 * r + 4 * k, x, true));
  }
  return pbkdf2(ALG.sha256, pw, B, 1, len);
};

// AES (FIPS 197): tables from GF(2^8) with generator 3, the key schedule, and the block cipher on a 16-byte state (column-major).
const EXP = [], LOG = [];
for (let i = 0, x = 1; i < 256; i++) { EXP[i] = x; LOG[x] = i; let y = x << 1; if (y & 0x100) y ^= 0x11b; x ^= y; }
const gf = (a, b) => a && b ? EXP[(LOG[a] + LOG[b]) % 255] : 0;
const rot8 = (b, n) => (b << n | b >> 8 - n) & 255;
const SB = [], IS = [];
for (let x = 0; x < 256; x++) { const b = x ? EXP[255 - LOG[x]] : 0, s = b ^ rot8(b, 1) ^ rot8(b, 2) ^ rot8(b, 3) ^ rot8(b, 4) ^ 0x63; SB[x] = s; IS[s] = x; }
const expand = (key) => {
  const Nk = key.length / 4, Nr = Nk + 6, w = Array.from(key);
  for (let i = Nk, rc = 1; i < 4 * (Nr + 1); i++) {
    let t = w.slice(4 * i - 4, 4 * i);
    if (i % Nk === 0) { t = [SB[t[1]] ^ rc, SB[t[2]], SB[t[3]], SB[t[0]]]; rc = (rc << 1 ^ (rc & 0x80 ? 0x1b : 0)) & 255; }
    else if (Nk > 6 && i % Nk === 4) t = t.map((b) => SB[b]);
    for (let k = 0; k < 4; k++) w[4 * i + k] = w[4 * (i - Nk) + k] ^ t[k];
  }
  return { w, Nr };
};
const addKey = (s, w, r) => { for (let i = 0; i < 16; i++) s[i] ^= w[16 * r + i]; };
const mixCols = (s, C) => { for (let c = 0; c < 16; c += 4) { const a = s.slice(c, c + 4); for (let r = 0; r < 4; r++) { let v = 0; for (let j = 0; j < 4; j++) v ^= gf(a[j], C[(j - r + 4) & 3]); s[c + r] = v; } } };
const shiftRows = (s, d) => { const t = s.slice(); for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) s[r + 4 * c] = t[r + 4 * ((c + d * r + 4) & 3)]; };
const encBlock = ({ w, Nr }, inp) => {
  const s = Array.from(inp); addKey(s, w, 0);
  for (let r = 1; r <= Nr; r++) { for (let i = 0; i < 16; i++) s[i] = SB[s[i]]; shiftRows(s, 1); if (r < Nr) mixCols(s, [2, 3, 1, 1]); addKey(s, w, r); }
  return s;
};
const decBlock = ({ w, Nr }, inp) => {
  const s = Array.from(inp); addKey(s, w, Nr);
  for (let r = Nr - 1; r >= 0; r--) { shiftRows(s, -1); for (let i = 0; i < 16; i++) s[i] = IS[s[i]]; addKey(s, w, r); if (r) mixCols(s, [14, 11, 13, 9]); }
  return s;
};
// GCM: multiplication in GF(2^128) on BigInts (bit 127 is the first bit of the block), and GHASH over AAD and ciphertext.
const GR = 0xe1n << 120n;
const gmul = (x, y) => { let z = 0n; for (let i = 127n; i >= 0n; i--) { if (x >> i & 1n) z ^= y; y = y & 1n ? y >> 1n ^ GR : y >> 1n; } return z; };
const toInt = (u) => { let x = 0n; for (let i = 0; i < 16; i++) x = x << 8n | BigInt(u[i] ?? 0); return x; };
const ghash = (H, aad, ct) => {
  let y = 0n;
  for (const d of [aad, ct]) for (let i = 0; i < d.length; i += 16) y = gmul(y ^ toInt(d.subarray(i, i + 16)), H);
  return gmul(y ^ (BigInt(aad.length) * 8n << 64n | BigInt(ct.length) * 8n), H);
};
const toBytes = (x) => { const u = new Uint8Array(16); for (let i = 15; i >= 0; i--) { u[i] = Number(x & 255n); x >>= 8n; } return u; };
const incr = (b, n) => { for (let i = 15; i >= 16 - n; i--) { b[i] = b[i] + 1 & 255; if (b[i]) break; } };
const aesName = (name) => { const m = /^aes-?(128|192|256)(?:-?(cbc|ctr|ecb|gcm))?$/i.exec(String(name)); return m && { bits: +m[1], mode: (m[2] ?? 'cbc').toLowerCase() }; };
const AES_NAMES = [128, 192, 256].flatMap((b) => ['cbc', 'ctr', 'ecb', 'gcm'].map((m) => `aes-${b}-${m}`));

const HASH_NAME = (n) => String(n).toLowerCase().replace(/^(sha)-?(2-)?/, '$1');
const getAlg = (n, code = 'ERR_CRYPTO_INVALID_DIGEST') => {
  const a = ALG[HASH_NAME(n)];
  if (!a) throw Object.assign(new TypeError(`Invalid digest: ${n}`), { code });
  return a;
};
const err = (msg, code) => Object.assign(new Error(msg), { code });
const throwErr = (msg) => { throw err(msg); };
const unavail = (what) => err(`${what} is not available in this Node build (Quench implements hashes, HMAC, KDFs, random, secret keys and AES)`, 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM');
// A class that exists, so the lib loads, and throws ERR_FEATURE_UNAVAILABLE_ON_PLATFORM when it is used.
const none = (name) => ({ [name]: class { constructor() { throw unavail(name); } } })[name];
const ab = (u) => u.byteLength === u.buffer.byteLength ? u.buffer : u.slice().buffer;
const eq = (a, b) => { let d = a.length ^ b.length; for (let i = 0; i < a.length; i++) d |= a[i] ^ b[i]; return d === 0; };
const NOT_CIPHER = ['privateDecrypt', 'privateEncrypt', 'publicDecrypt', 'publicEncrypt', 'DiffieHellman', 'DiffieHellmanGroup', 'statelessDH', 'DhKeyPairGenJob', 'DHKeyExportJob', 'DHBitsJob', 'DsaKeyPairGenJob', 'ECDH', 'ECDHConvertKey', 'ECDHBitsJob', 'EcKeyPairGenJob', 'ECKeyExportJob', 'NidKeyPairGenJob', 'RsaKeyPairGenJob', 'RSAKeyExportJob', 'RSACipherJob', 'RandomPrimeJob', 'CheckPrimeJob', 'Sign', 'SignJob', 'Verify', 'SecureContext', 'certVerifySpkac', 'certExportPublicKey', 'certExportChallenge', 'parseX509', 'internalVerifyIntegrity', 'addBlockedSPKIForTesting', 'clearBlockedSPKIsForTesting'];

export default {
  // TLS sockets are not implemented: the classes exist so that tls, https and http2 load, and throw when used.
  tls_wrap: () => ({ TLSWrap: none('TLS connections'), TLSSocket: none('TLS connections'), wrap() { throw unavail('TLS connections'); }, HAVE_SSL_TRACE: 0 }),
  // HTTP/2 is not implemented: its constants, and the buffers its lib reads at load.
  http2: (N) => ({ constants: N.K.http2, nameForErrorCode: N.K.http2Errors, kBitfield: 0, kSessionPriorityListenerCount: 1, kSessionFrameErrorListenerCount: 2, kSessionMaxInvalidFrames: 4, kSessionMaxRejectedStreams: 8, kSessionUint8FieldCount: 12, ...N.K.pick(['kSessionHasRemoteSettingsListeners', 'kSessionRemoteSettingsIsUpToDate', 'kSessionHasPingListeners', 'kSessionHasAltsvcListeners']), sessionState: new Float64Array(9), streamState: new Float64Array(6), streamStats: new Float64Array(6), sessionStats: new Float64Array(9), settingsBuffer: new Uint32Array(29), optionsBuffer: new Uint32Array(14), nghttp2ErrorString: (c) => `nghttp2 error ${c}`, refreshDefaultSettings() {}, packSettings() {}, setCallbackFunctions() {}, Http2Session: none('HTTP/2'), Http2Stream: none('HTTP/2') }),
  crypto: (N) => {
    // A job: new Job(mode, ...args). run() returns [err, result] in sync mode, else calls ondone(err, result) on the loop.
    const JOB = (fn, dig = -1, check = () => {}) => class { constructor(m, ...a) { if (dig >= 0) getAlg(a[dig]); check(...a); this.m = m; this.a = a; } run() { const r = [undefined, undefined]; try { r[1] = fn(...this.a); } catch (e) { r[0] = e; } if (this.m === 1) return r; N.later(() => this.ondone?.(...r)); } };
    const Buf = () => N.require('buffer').Buffer;
    const owner = new WeakMap(); // a KeyObject's handle
    // Bytes of a string (in encoding enc), a buffer, an ArrayBuffer, or a key (its handle or KeyObject).
    const bytes = (x, enc) => typeof x === 'string' ? Buf().from(x, enc) : x?.k ?? owner.get(x)?.k ?? N.u8(x);
    // A Buffer over the bytes u, or their text in encoding enc.
    const out = (u, enc) => { const b = Buf().from(u.buffer, u.byteOffset, u.byteLength); return enc && enc !== 'buffer' ? b.toString(enc) : b; };
    class Hash {
      constructor(alg) { this.h = alg instanceof Hash ? clone(alg.h) : hs(ALG[HASH_NAME(alg)] ?? throwErr('Digest method not supported')); }
      update(d, enc) { upd(this.h, bytes(d, enc)); return true; }
      digest(enc) { return out(fin(this.h), enc); }
    }
    class Hmac {
      init(name, key) { this.a = getAlg(name); this.k = hmacKey(this.a, bytes(key)); this.h = clone(this.k.i); }
      update(d, enc) { upd(this.h, bytes(d, enc)); return true; }
      digest(enc) { const g = clone(this.k.o); upd(g, fin(this.h)); return out(fin(g), enc); }
    }
    class KeyObjectHandle {
      init(type, data) { if (type !== 0) throw unavail('Asymmetric keys'); this.k = bytes(data).slice(); }
      getSymmetricKeySize() { return this.k.length; }
      export() { return out(this.k.slice()); }
      exportJwk(o) { o.kty = 'oct'; o.k = out(this.k).toString('base64url'); return o; }
      keyDetail(o) { o.length = this.k.length * 8; return o; }
      equals(o) { return o instanceof KeyObjectHandle && eq(this.k, o.k); }
    }
    // Cipher state: enc, mode, key schedule w/Nr, chaining block or counter (ctr), keystream ks/kp, GCM data, pad, and whether final ran.
    class CipherBase {
      constructor(enc) { this.enc = enc === true; this.pad = true; }
      init() { throw unavail('AES without an IV (EVP_BytesToKey)'); }
      initiv(name, key, iv, tagLen) {
        const c = aesName(name); if (!c) throw err('Unknown cipher', 'ERR_CRYPTO_UNKNOWN_CIPHER');
        key = bytes(key); if (key.length !== c.bits / 8) throw N.fault('ERR_CRYPTO_INVALID_KEYLEN');
        iv = iv == null ? new Uint8Array(0) : bytes(iv);
        if (c.mode === 'gcm' ? !iv.length : c.mode === 'ecb' ? iv.length : iv.length !== 16) throw N.fault('ERR_CRYPTO_INVALID_IV');
        Object.assign(this, { mode: c.mode, ...expand(key), done: false, pend: new Uint8Array(0), tagLen: tagLen > 0 ? tagLen : 16 });
        if (c.mode === 'gcm') {
          const H = toInt(encBlock(this, new Uint8Array(16))), J0 = iv.length === 12 ? Uint8Array.from([...iv, 0, 0, 0, 1]) : toBytes(ghash(H, new Uint8Array(0), iv));
          Object.assign(this, { H, J0, ctr: J0.slice(), inc: 4, aad: [], ct: [] });
          incr(this.ctr, 4);
        } else this.chain = iv.slice();
        if (c.mode === 'ctr') this.ctr = iv.slice(), this.inc = 16;
        this.ks = []; this.kp = 16;
      }
      setAutoPadding(on) { this.pad = !!on; return true; }
      setAAD(a) { this.aad.push(bytes(a).slice()); return true; }
      setAuthTag(t) { if (this.mode !== 'gcm' || this.enc) return false; this.tagIn = bytes(t).slice(); return true; }
      getAuthTag() { return this.mode === 'gcm' && this.enc && this.tag ? out(this.tag) : undefined; }
      // Counter modes XOR a keystream; CBC and ECB work on whole blocks and keep the rest pending.
      xor(d) {
        const o = new Uint8Array(d.length);
        for (let i = 0; i < d.length; i++) { if (this.kp === 16) { this.ks = encBlock(this, this.ctr); incr(this.ctr, this.inc); this.kp = 0; } o[i] = d[i] ^ this.ks[this.kp++]; }
        return o;
      }
      blocks(d) {
        const o = new Uint8Array(d.length);
        for (let i = 0; i < d.length; i += 16) {
          const b = d.subarray(i, i + 16);
          if (this.mode === 'ecb') o.set(this.enc ? encBlock(this, b) : decBlock(this, b), i);
          else if (this.enc) { const y = encBlock(this, b.map((x, k) => x ^ this.chain[k])); o.set(y, i); this.chain = y; }
          else { const y = decBlock(this, b); for (let k = 0; k < 16; k++) o[i + k] = y[k] ^ this.chain[k]; this.chain = b.slice(); }
        }
        return o;
      }
      update(d, enc) {
        if (this.done) throw err('Unsupported state', 'ERR_CRYPTO_INVALID_STATE');
        d = bytes(d, enc);
        if (this.mode === 'ctr' || this.mode === 'gcm') { const o = this.xor(d); if (this.mode === 'gcm') this.ct.push((this.enc ? o : d).slice()); return out(o); }
        const all = N.join([this.pend, d]);
        const n = this.enc || !this.pad ? all.length >> 4 : Math.max(0, all.length - 1) >> 4;
        this.pend = all.slice(n * 16);
        return out(this.blocks(all.subarray(0, n * 16)));
      }
      final() {
        if (this.done) throw err('Unsupported state', 'ERR_CRYPTO_INVALID_STATE');
        this.done = true;
        if (this.mode === 'ctr') return out(new Uint8Array(0));
        if (this.mode === 'gcm') {
          const S = toBytes(ghash(this.H, N.join(this.aad), N.join(this.ct))), T = Uint8Array.from(encBlock(this, this.J0), (x, i) => x ^ S[i]).slice(0, this.tagLen);
          if (this.enc) { this.tag = T; return out(new Uint8Array(0)); }
          if (!this.tagIn || this.tagIn.length !== T.length || !eq(T, this.tagIn)) throw err('Unsupported state or unable to authenticate data');
          return out(new Uint8Array(0));
        }
        if (this.enc) {
          if (!this.pad) { if (this.pend.length) throw err('error:1C80006B:Provider routines::wrong final block length', 'ERR_OSSL_WRONG_FINAL_BLOCK_LENGTH'); return out(this.blocks(new Uint8Array(0))); }
          const p = 16 - this.pend.length;
          return out(this.blocks(N.join([this.pend, new Uint8Array(p).fill(p)])));
        }
        if (this.pad) {
          if (this.pend.length !== 16) throw err('error:1C80006B:Provider routines::wrong final block length', 'ERR_OSSL_WRONG_FINAL_BLOCK_LENGTH');
          const m = this.blocks(this.pend), p = m[15];
          if (p < 1 || p > 16 || m.subarray(16 - p).some((x) => x !== p)) throw err('error:1C800064:Provider routines::bad decrypt', 'ERR_OSSL_BAD_DECRYPT');
          return out(m.subarray(0, 16 - p));
        }
        if (this.pend.length) throw err('error:1C80006B:Provider routines::wrong final block length', 'ERR_OSSL_WRONG_FINAL_BLOCK_LENGTH');
        return out(new Uint8Array(0));
      }
    }
    const secret = (u) => { const h = new KeyObjectHandle(); h.init(0, u); return h; };
    return {
      Hash, Hmac, KeyObjectHandle, CipherBase,
      getCipherInfo: (o, name, kl, il) => { const c = aesName(name); if (!c || (kl >= 0 && kl !== c.bits / 8) || (il >= 0 && il !== (c.mode === 'ecb' ? 0 : c.mode === 'gcm' ? 12 : 16))) return; return Object.assign(o, { mode: c.mode, name: `aes-${c.bits}-${c.mode}`, blockSize: c.mode === 'ctr' || c.mode === 'gcm' ? 1 : 16, ivLength: c.mode === 'ecb' ? 0 : c.mode === 'gcm' ? 12 : 16, keyLength: c.bits / 8 }); },
      HashJob: JOB((alg, data) => ab(digest(getAlg(alg), bytes(data)))),
      HmacJob: JOB((mode, dig, key, data, sig) => {
        const k = hmacKey(getAlg(dig), bytes(key)), h = clone(k.i), g = clone(k.o);
        upd(h, bytes(data)); upd(g, fin(h)); const mac = fin(g);
        return mode === 0 ? ab(mac) : eq(mac, bytes(sig));
      }, 1),
      PBKDF2Job: JOB((pw, salt, iter, len, dig) => ab(pbkdf2(getAlg(dig), bytes(pw), bytes(salt), iter, len)), 4),
      HKDFJob: JOB((dig, key, salt, info, len) => ab(hkdf(getAlg(dig), bytes(key), bytes(salt), bytes(info), len)), 0, (dig, key, salt, info, len) => { if (len > 255 * getAlg(dig).len) throw N.fault('ERR_CRYPTO_INVALID_KEYLEN'); }),
      ScryptJob: JOB((pw, salt, n, r, p, mem, len) => ab(scrypt(bytes(pw), bytes(salt), n, r, p, len)), -1, (pw, salt, n, r, p, mem) => { if (128 * n * r > mem) throw N.fault('ERR_CRYPTO_INVALID_SCRYPT_PARAMS', 'Invalid scrypt params: error:030000AC:digital envelope routines::memory limit exceeded'); if (n < 2 || (n & n - 1) !== 0 || r * p >= 2 ** 30 || !r || !p) throw N.fault('ERR_CRYPTO_INVALID_SCRYPT_PARAMS'); }),
      RandomBytesJob: JOB((buf, off, size) => { const t = new Uint8Array(size); N.sys('getrandom', t, size, 0); bytes(buf).set(t, off); }),
      // WebCrypto AES: the variant says mode and key size; GCM appends the tag on encrypt and checks it on decrypt.
      AESCipherJob: JOB((cm, key, data, v, p1, p2, p3) => {
        const mode = ['ctr', 'cbc', 'gcm', 'kw'][v / 3 | 0], gcm = mode === 'gcm';
        if (mode === 'kw') throw unavail('AES-KW');
        const c = new CipherBase(cm === 0);
        c.initiv(`aes-${[128, 192, 256][v % 3]}-${mode}`, key, p1, -1);
        if (mode === 'ctr') c.inc = p2 / 8;
        if (gcm) { if (cm === 0) c.tagLen = p2; else { c.tagLen = p2.byteLength; c.setAuthTag(p2); } if (p3) c.setAAD(p3); }
        const r = N.join([c.update(data), c.final(), gcm && cm === 0 ? c.getAuthTag() : []]);
        return ab(r);
      }),
      SecretKeyGenJob: JOB((bits) => { const t = new Uint8Array(bits / 8); N.sys('getrandom', t, t.length, 0); return secret(t); }),
      createNativeKeyObjectClass: (cb) => { class NativeKeyObject { constructor(h) { owner.set(this, h); } } return cb(NativeKeyObject); },
      oneShotDigest: (alg, id, cache, input, enc) => out(digest(getAlg(alg), bytes(input)), enc),
      getHashes: () => Object.keys(ALG), getCiphers: () => AES_NAMES, getCurves: () => [], getCachedAliases: () => ({}),
      getFipsCrypto: () => 0, setFipsCrypto() {}, testFipsCrypto: () => false, secureHeapUsed() {}, getOpenSSLSecLevelCrypto: () => 1, setEngine() {},
      timingSafeEqual(a, b) {
        if (a.byteLength !== b.byteLength) throw N.fault('ERR_CRYPTO_TIMING_SAFE_EQUAL_LENGTH', 'Input buffers must have the same byte length');
        return eq(bytes(a), bytes(b));
      },
      secureBuffer: (n) => new Uint8Array(n),
      getBundledRootCertificates: () => [], getExtraCACertificates: () => [], getSystemCACertificates: () => [], getUserRootCertificates: () => [], resetRootCertStore() {}, getSSLCiphers: () => [], startLoadingCertificatesOffThread() {},
      ...N.K.pick(['kCryptoJobAsync', 'kCryptoJobSync', 'kKeyTypeSecret', 'kKeyTypePublic', 'kKeyTypePrivate']), kKeyFormatDER: 0, kKeyFormatPEM: 1, kKeyFormatJWK: 2, kKeyEncodingPKCS1: 0, kKeyEncodingPKCS8: 1, kKeyEncodingSPKI: 2, kKeyEncodingSEC1: 3, ...N.K.pick(['kSigEncDER', 'kSigEncP1363']), kSignJobModeSign: 0, kSignJobModeVerify: 1, ...N.K.pick(['kWebCryptoKeyFormatRaw', 'kWebCryptoKeyFormatPKCS8', 'kWebCryptoKeyFormatSPKI', 'kWebCryptoKeyFormatJWK', 'kWebCryptoCipherEncrypt', 'kWebCryptoCipherDecrypt', 'kKeyVariantRSA_SSA_PKCS1_v1_5', 'kKeyVariantRSA_PSS', 'kKeyVariantRSA_OAEP', 'OPENSSL_EC_NAMED_CURVE', 'OPENSSL_EC_EXPLICIT_CURVE']), EVP_PKEY_ED25519: 1087, EVP_PKEY_ED448: 1088, EVP_PKEY_X25519: 1034, EVP_PKEY_X448: 1035, RSA_PKCS1_PSS_PADDING: 6, X509_CHECK_FLAG_ALWAYS_CHECK_SUBJECT: 1, X509_CHECK_FLAG_NEVER_CHECK_SUBJECT: 32, X509_CHECK_FLAG_NO_WILDCARDS: 2, X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS: 4, X509_CHECK_FLAG_MULTI_LABEL_WILDCARDS: 8, X509_CHECK_FLAG_SINGLE_LABEL_SUBDOMAINS: 16, kKeyVariantAES_CTR_128: 0, kKeyVariantAES_CTR_192: 1, kKeyVariantAES_CTR_256: 2, kKeyVariantAES_CBC_128: 3, kKeyVariantAES_CBC_192: 4, kKeyVariantAES_CBC_256: 5, kKeyVariantAES_GCM_128: 6, kKeyVariantAES_GCM_192: 7, kKeyVariantAES_GCM_256: 8, kKeyVariantAES_KW_128: 9, kKeyVariantAES_KW_192: 10, kKeyVariantAES_KW_256: 11,
      ...Object.fromEntries(NOT_CIPHER.map((n) => [n, none(n)])),
    };
  },
};
