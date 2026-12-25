// Bytes and text: buffer, string_decoder, encoding_binding.
const bad = (N, enc) => { const { ERR_ENCODING_INVALID_ENCODED_DATA: E } = N.require('internal/errors').codes; throw new E(enc, undefined); };
const differ = (N, a, b) => Math.sign(N.c('memcmp', a, b, Math.min(a.length, b.length)) | 0 || a.length - b.length), isUtf8 = (N, b) => differ(N, N.enc(N.dec(b)), b) === 0;
const utf8 = (N, b, fatal) => { if (fatal && !isUtf8(N, b)) bad(N, 'utf-8'); return N.dec(b); };
const C1 = '\u20ac\x81\u201a\u0192\u201e\u2026\u2020\u2021\u02c6\u2030\u0160\u2039\u0152\x8d\u017d\x8f\x90\u2018\u2019\u201c\u201d\u2022\u2013\u2014\u02dc\u2122\u0161\u203a\u0153\x9d\u017e\u0178';
const win1252 = (N, b) => N.text(b, 4).replace(/[\x80-\x9f]/g, (c) => C1[c.charCodeAt(0) - 128]);
export default {
  string_decoder: (N) => {
    const kEnc = 6, kMissing = 4, kHave = 5;
    // How many of the last bytes start a character that is not complete, and how many it needs.
    const tail = { 1: (b) => { for (let k = 1; k <= 3 && k <= b.length; k++) { const c = b[b.length - k]; if (c >= 0xc2) { const n = c < 0xe0 ? 2 : c < 0xf0 ? 3 : c < 0xf5 ? 4 : 0; return n > k && N.dec(b.subarray(b.length - k)).length === 1 ? [k, n - k] : [0, 0]; } if (c < 0x80) break; } return [0, 0]; },
      3: (b) => { const odd = b.length % 2, h = b[b.length - 1 - odd]; return b.length > 1 && h >= 0xd8 && h < 0xdc ? [2 + odd, 2 - odd] : [odd, odd]; }, 2: (b) => [b.length % 3, (3 - b.length % 3) % 3], 7: (b) => [b.length % 3, (3 - b.length % 3) % 3] };
    const say = (st, b) => N.text(b, st[kEnc]);
    return { encodings: N.encodings, ...N.K.pick(['kIncompleteCharactersStart', 'kIncompleteCharactersEnd']), kMissingBytes: kMissing, kBufferedBytes: kHave, kEncodingField: kEnc, kNumFields: 7, kSize: 7,
      decode(st, v) { if (typeof v === 'string') return v; let b = N.u8(v); if (st[kHave]) b = N.join([st.subarray(0, st[kHave]), b]); const [keep, miss] = tail[st[kEnc]]?.(b) ?? [0, 0]; const s = say(st, N.part(b, 0, b.length - keep)); if (keep) st.set(b.subarray(b.length - keep)); st[kHave] = keep; st[kMissing] = miss; return s; },
      flush(st) { const b = st.slice(0, st[kEnc] === 3 ? st[kHave] & ~1 : st[kHave]); st[kHave] = st[kMissing] = 0; return say(st, new Uint8Array(b)); } };
  },
  buffer: (N) => {
    const bytes = (s, e) => N.bytes(String(s), e), view = N.u8;
    const slice = (e) => function(a = 0, z = this.length) { if (e === 1 && a === 0 && z === this.length) return N.H.text(this); return N.text(this, e, Math.max(0, a), Math.min(z, this.length)); };
    const put = (e) => function(s, o = 0, n = this.length - o) { return into(this, s, o, n, e); };
    const into = (b, s, o, n, e) => { let x = bytes(s, e); n = Math.min(n, b.length - o); if (x.length > n) { if (e === 1) while (n > 0 && (x[n] & 0xc0) === 0x80) n--; else if (e === 3) n &= ~1; x = x.slice(0, n); } b.set(x, o); return x.length; };
    const at = (h, n, from, dir, step = 1) => {
      if (from < 0) from += h.length; if (from < 0) { if (!dir) return -1; from = 0; } if (!n.length) return Math.min(from, h.length); const last = h.length - n.length;
      if (dir) { n = Uint8Array.from(n); for (const base = N.addr(h); from <= last; from++) { const p = N.c('memmem', base + from, h.length - from, n, n.length); if (!p) return -1; if (((from = p - base) % step) === 0) return from; } return -1; }
      for (let i = Math.min(from, last); i >= 0; i--) if (i % step === 0) { let k = 0; while (k < n.length && h[i + k] === n[k]) k++; if (k === n.length) return i; } return -1;
    };
    const swap = (n) => (b) => { for (let i = 0; i + n <= b.length; i += n) for (let p = i, q = i + n - 1; p < q; p++, q--) { const c = b[p]; b[p] = b[q]; b[q] = c; } return b; }, cmp = (a, b) => differ(N, a, b);
    return {
      kMaxLength: 2 ** 53 - 1, kStringMaxLength: 536870888, setBufferPrototype() {}, createUnsafeArrayBuffer: (n) => new ArrayBuffer(n), byteLengthUtf8: (s) => N.H.size(s.toWellFormed()),
      utf8Slice: slice(1), latin1Slice: slice(4), asciiSlice: slice(0), hexSlice: slice(5), base64Slice: slice(2), base64urlSlice: slice(7), ucs2Slice: slice(3),
      base64Write: put(2), base64urlWrite: put(7), hexWrite: put(5), ucs2Write: put(3), utf8WriteStatic: (b, s, o = 0, n = b.length) => N.H.put(b, s, o, n), latin1WriteStatic: (b, s, o = 0, n = b.length) => into(b, s, o, n, 4), asciiWriteStatic: (b, s, o = 0, n = b.length) => into(b, s, o, n, 0),
      compare: (a, b) => cmp(view(a), view(b)), compareOffset: (a, b, ts, ss, tl, sl) => cmp(view(a).subarray(ss, ss + sl), view(b).subarray(ts, ts + tl)),
      copy: (s, t, ts, ss, n) => { view(t).set(view(s).subarray(ss, ss + n), ts); return n; }, copyArrayBuffer: (d, o, s, so, n) => new Uint8Array(d, o, n).set(new Uint8Array(s, so, n)),
      fill(b, v, a, z, e) { if (a < 0 || z > b.length) return -2; if (a >= z) return; if (typeof v !== 'string' && !ArrayBuffer.isView(v) && !(v instanceof ArrayBuffer)) { view(b).fill(v & 255, a, z); return; } const x = typeof v === 'string' ? bytes(v, Math.abs(N.encoding(e))) : view(v); if (!x.length) return -1; const to = view(b).subarray(a, z); let n = Math.min(x.length, z - a); to.set(x.subarray(0, n)); for (; n < z - a; n *= 2) to.copyWithin(n, 0, n); },
      indexOfString: (b, s, o, e, d) => at(b, bytes(s, e), o, d, e === 3 ? 2 : 1), indexOfBuffer: (b, v, o, e, d) => at(b, view(v), o, d, e === 3 ? 2 : 1), indexOfNumber: (b, v, o, d) => at(b, [v & 255], o, d),
      swap16: swap(2), swap32: swap(4), swap64: swap(8), isAscii: (b) => view(b).every((c) => c < 128), isUtf8: (b) => isUtf8(N, view(b)),
      btoa(s) { for (let i = 0; i < s.length; i++) if (s.charCodeAt(i) > 255) return -1; return N.text(bytes(s, 4), 2); }, atob(s) { s = s.replace(/[\t\n\f\r ]/g, ''); if (s.length % 4 === 0) s = s.replace(/==?$/, ''); if (s.length % 4 === 1) return -3; if (/[^A-Za-z0-9+/]/.test(s)) return -1; return N.text(N.bytes(s, 2), 4); },
    };
  },
  encoding_binding: (N) => { const r = new Uint32Array(2); return { encodeIntoResults: r, encodeUtf8String: (s) => N.enc(s), encodeInto(s, d) { const n = r[1] = N.H.put(d, s, 0, d.length); r[0] = n === N.H.size(s) ? s.length : N.dec(d.subarray(0, n)).length; },
    decodeUTF8: (v, keepBom, fatal) => { const s = utf8(N, N.u8(v), fatal); return !keepBom && s[0] === '\ufeff' ? s.slice(1) : s; },
    toASCII: (s) => s, toUnicode: (s) => s, decodeWindows1252: (v) => win1252(N, N.u8(v)) }; },
  // Text decoders with state: a character cut by the end of a chunk waits for the next one.
  icu: (N) => {
    const cut = { // how many bytes at the end are an unfinished character
      'utf-8': (b) => { for (let i = 1; i <= 3 && i <= b.length; i++) { const c = b[b.length - i]; if (c >= 0xc0) return i < (c >= 0xf0 ? 4 : c >= 0xe0 ? 3 : 2) ? i : 0; if (c < 0x80) return 0; } return 0; },
      'utf-16le': (b) => { const odd = b.length & 1, h = b[b.length - odd - 1]; return odd + (h >= 0xd8 && h < 0xdc ? 2 : 0); }, 'utf-16be': (b) => { const odd = b.length & 1, h = b[b.length - odd - 2]; return odd + (h >= 0xd8 && h < 0xdc ? 2 : 0); }, 'windows-1252': () => 0 };
    const wide = /[\u1100-\u115f\u2329\u232a\u2e80-\u303e\u3041-\ua4cf\ua960-\ua97f\uac00-\ud7a3\uf900-\ufaff\ufe10-\ufe19\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6\u{1f300}-\u{1f64f}\u{1f900}-\u{1f9ff}\u{20000}-\u{3fffd}]|\p{Emoji_Presentation}/u, none = /[\p{Mn}\p{Me}\p{Cf}]/u;
    const utf16 = (b, big, fatal) => { const s = N.text(big ? N.binding('buffer').swap16(b.slice()) : b, 3); if (fatal && (b.length & 1 || !s.isWellFormed())) bad(N, 'utf-16le'); return s.toWellFormed() + (b.length & 1 ? '\ufffd' : ''); };
    const names = ['utf8', 'utf16le', 'ucs2', 'latin1', 'binary', 'ascii'];
    return {
      hasConverter: (n) => n in cut, icuErrName: () => 'U_ILLEGAL_ARGUMENT_ERROR', getConverter: (name, flags) => name in cut ? { name, flags, rest: [], first: true } : undefined,
      decode(h, v, flush) {
        let b = N.u8(v); if (h.rest.length) b = N.join([h.rest, b]);
        const n = flush ? 0 : cut[h.name](b), fatal = h.flags & 2; h.rest = b.slice(b.length - n); b = b.subarray(0, b.length - n);
        let s = h.name === 'utf-8' ? utf8(N, b, fatal) : h.name === 'windows-1252' ? win1252(N, b) : utf16(b, +(h.name === 'utf-16be'), fatal);
        if (h.first && s) { h.first = false; if (!(h.flags & 4) && s[0] === '\ufeff') s = s.slice(1); }
        if (flush) h.first = true; return s;
      },
      transcode(src, from, to) { if (!names.includes(from) || !names.includes(to)) return 1; const { Buffer: B } = N.require('buffer'), s = B.from(src).toString(from), max = to === 'ascii' ? 127 : to === 'latin1' || to === 'binary' ? 255 : 0x10ffff; return B.from(max > 255 ? s : Array.from(s, (c) => c.codePointAt(0) > max ? '?' : c).join(''), to); },
      getStringWidth(s) { let w = 0; for (const c of s) w += none.test(c) ? 0 : wide.test(c) ? 2 : 1; return w; },
    };
  },
};
