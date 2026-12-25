// zlib, Brotli and zstd are the system's libraries, driven as Node's src/node_zlib.cc drives them.
const DEFLATE = 1, INFLATE = 2, GZIP = 3, GUNZIP = 4, DEFLATERAW = 5, INFLATERAW = 6, UNZIP = 7, BROTLI_DECODE = 8, ZSTD_COMPRESS = 10, UNSET = 0xffffffff, MAGIC = [0x1f, 0x8b];
const VERSION = '1.2.11', STREAM = 112; // zlib compares the version's first digit, and the size of its z_stream
export default { zlib(N) {
  const { K, cstr, addr } = N, Z = K.constants.zlib, need = (what) => `node:zlib needs the system's ${what}`;
  const zlib = N.library(['libz.so.1'], need('zlib')), zstd = N.library(['libzstd.so.1'], need('zstd')), brotli = N.library(['libbrotlidec.so.1', 'libbrotlienc.so.1'], need('Brotli'));
  const named = (re, n) => Object.keys(Z).find((k) => re.test(k) && Z[k] === n), problem = (msg, code, errno = -1) => ({ msg, code, errno });
  const begin = (failed, msg = 'Initialization failed') => { if (failed) throw Object.assign(new Error(msg), { code: 'ERR_ZLIB_INITIALIZATION_FAILED' }); };
  /** A handle: its run(flush, input, output) gives what is left of both, and problem() says what went wrong in it. */
  class Codec {
    constructor(mode) { this.mode = mode; }
    step(flush, input, at, size, out, to, room) { this.flush = flush; const part = (view, from, n) => { if (from + n > view.byteLength) throw Object.assign(new RangeError('access beyond the end of the buffer'), { code: 'ERR_OUT_OF_RANGE' }); return N.u8(view).subarray(from, from + n); };
      [this.unread, this.unused] = this.run(flush, part(input ?? new Uint8Array(0), at, size), part(out, to, room)).map(Number); return this.problem(); }
    done(p) { if (p) this.onerror(p.msg, p.errno, p.code); else { this.state[0] = this.unused; this.state[1] = this.unread; } return !p; }
    writeSync(...a) { this.done(this.step(...a)); }
    write(...a) { const p = this.step(...a); this.writing = true; N.later(() => { this.writing = false; if (this.done(p)) this.called.call(this); }); } // the work is done now, the callback runs in the loop's next turn
    params() {}
    close() { if (this.s) this.free(this.s); this.s = 0; }
    reset() { if (this.writing) throw new Error('Cannot reset zlib stream while a write is in progress'); this.again(); }
    again() { this.close(); this.open(); }
  }
  class Zlib extends Codec {
    packs = [DEFLATE, GZIP, DEFLATERAW].includes(this.mode); seen = 0; error = 0;
    init(bits, level, memory, strategy, state, called, dictionary) {
      const { mode } = this; Object.assign(this, { state, called, dictionary: dictionary && N.u8(dictionary).slice() });
      this.how = [level, 8, mode === GZIP || mode === GUNZIP ? bits + 16 : mode === UNZIP ? bits + 32 : mode === DEFLATERAW || mode === INFLATERAW ? -bits : bits, memory, strategy];
    }
    z(name, ...a) { return this.error = zlib[(this.packs ? 'deflate' : 'inflate') + name](this.s, ...a); }
    ready() {
      if (this.s) return true; this.s = new BigUint64Array(STREAM / 8); this.w = new Uint32Array(this.s.buffer);
      if (this.packs ? this.z('Init2_', ...this.how, VERSION, STREAM) : this.z('Init2_', this.how[2], VERSION, STREAM)) return false; this.preset(); return true;
    }
    preset() { this.error = 0; if (this.dictionary?.length && [DEFLATE, DEFLATERAW, INFLATERAW].includes(this.mode)) this.z('SetDictionary', this.dictionary, this.dictionary.length); }
    run(flush, input, out) {
      if (!this.ready()) return [input.length, out.length];
      for (let i = 0; i < input.length && this.mode === UNZIP; i++) if (input[i] !== MAGIC[this.seen]) this.mode = INFLATE; else if (++this.seen === 2) this.mode = GUNZIP;
      const { s, w, mode, dictionary } = this, go = () => this.z('', flush); s[0] = BigInt(addr(input)); w[2] = input.length; s[3] = BigInt(addr(out)); w[8] = out.length; go();
      if (this.error === Z.Z_NEED_DICT && dictionary?.length && mode !== INFLATERAW) if (!this.z('SetDictionary', dictionary, dictionary.length)) go(); else if (this.error === Z.Z_DATA_ERROR) this.error = Z.Z_NEED_DICT;
      while (w[2] && mode === GUNZIP && this.error === Z.Z_STREAM_END && input[input.length - w[2]]) { this.again(); go(); } // another member, or trailing garbage
      return [w[2], w[8]];
    }
    say(msg) { return problem(cstr(Number(this.s[6])) ?? msg, named(/^Z_(NEED_DICT|ERRNO|.*_ERROR)$/, this.error), this.error); }
    problem() {
      const { error, flush } = this; if (error === Z.Z_STREAM_END || (error === Z.Z_OK || error === Z.Z_BUF_ERROR) && !(this.w[8] && flush === Z.Z_FINISH)) return;
      return this.say(error === Z.Z_OK || error === Z.Z_BUF_ERROR ? 'unexpected end of file' : error === Z.Z_NEED_DICT ? `${this.dictionary?.length ? 'Bad' : 'Missing'} dictionary` : 'Zlib error');
    }
    params(level, strategy) { if (this.ready() && [DEFLATE, DEFLATERAW].includes(this.mode)) this.z('Params', level, strategy); if (this.error && this.error !== Z.Z_BUF_ERROR) this.done(this.say('Failed to set parameters')); }
    again() { if (this.ready() && this.mode !== UNZIP) this.z('Reset'); if (this.error) return this.done(this.say('Failed to reset stream')); this.preset(); }
    free() { this.z('End'); }
  }
  class Brotli extends Codec {
    get kind() { return this.mode === BROTLI_DECODE ? 'BrotliDecoder' : 'BrotliEncoder'; }
    init(params, state, called) { Object.assign(this, { state, called }); this.open(); params.forEach((v, i) => { if (v !== UNSET) begin(!brotli[this.kind + 'SetParameter'](this.s, i, v)); }); }
    open() { this.s = brotli[this.kind + 'CreateInstance'](0, 0, 0); begin(!this.s); }
    run(flush, input, out) {
      const v = BigUint64Array.of(...[input.length, addr(input), out.length, addr(out)].map(BigInt)), p = addr(v);
      this.last = brotli[this.kind + (this.mode === BROTLI_DECODE ? 'DecompressStream' : 'CompressStream')](this.s, ...(this.mode === BROTLI_DECODE ? [] : [flush]), p, p + 8, p + 16, p + 24, 0); return [v[0], v[2]];
    }
    problem() {
      if (this.mode !== BROTLI_DECODE) return this.last ? undefined : problem('Compression failed', 'ERR_BROTLI_COMPRESSION_FAILED');
      if (this.last === Z.BROTLI_DECODER_RESULT_ERROR) { const e = brotli.BrotliDecoderGetErrorCode(this.s); return problem('Decompression failed', 'ERR_' + cstr(brotli.BrotliDecoderErrorString(e)), e); }
      if (this.flush === Z.BROTLI_OPERATION_FINISH && this.last === Z.BROTLI_DECODER_RESULT_NEEDS_MORE_INPUT) return problem('unexpected end of file', 'Z_BUF_ERROR', Z.Z_BUF_ERROR);
    }
    free(s) { brotli[this.kind + 'DestroyInstance'](s); }
  }
  class Zstd extends Codec {
    init(params, size, state, called, dictionary) { Object.assign(this, { state, called, size: size ?? -1, dictionary }); this.open(); params.forEach((v, i) => { if (v !== UNSET) this.must('Setting parameter failed', `ZSTD_${this.kind}Ctx_setParameter`, i, v | 0); }); this.dictionary = undefined; }
    get kind() { return this.mode === ZSTD_COMPRESS ? 'C' : 'D'; }
    must(msg, name, ...a) { begin(zstd.ZSTD_isError(zstd[name](this.s, ...a)), msg); }
    open() {
      const { kind, dictionary: d } = this; this.s = zstd[`ZSTD_create${kind}Ctx`](); begin(!this.s); this.failed = undefined;
      if (d?.length) this.must('Failed to load zstd dictionary', `ZSTD_${kind}Ctx_loadDictionary`, N.u8(d), d.byteLength); if (kind === 'C') this.must('Could not set pledged src size', 'ZSTD_CCtx_setPledgedSrcSize', this.size);
    }
    run(flush, input, out) {
      const v = BigUint64Array.of(...[addr(out), out.length, 0, addr(input), input.length, 0].map(BigInt)), p = addr(v), r = this.mode === ZSTD_COMPRESS ? zstd.ZSTD_compressStream2(this.s, p, p + 24, flush) : zstd.ZSTD_decompressStream(this.s, p, p + 24);
      if (zstd.ZSTD_isError(r)) { const e = zstd.ZSTD_getErrorCode(r); this.failed = problem(cstr(zstd.ZSTD_getErrorString(e)), named(/^ZSTD_error_/, e), e); } return [v[4] - v[5], v[1] - v[2]];
    }
    problem() { return this.failed; }
    free(s) { zstd[`ZSTD_free${this.kind}Ctx`](s); }
  }
  return { Zlib, BrotliEncoder: Brotli, BrotliDecoder: Brotli, ZstdCompress: class extends Zstd { mode = ZSTD_COMPRESS; }, ZstdDecompress: Zstd, crc32: (d, v = 0) => { const b = typeof d === 'string' ? N.enc(d) : N.u8(d); return zlib.crc32(v, b, b.length) >>> 0; } };
} };
