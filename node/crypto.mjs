// node:crypto over the system's OpenSSL 3 (libcrypto.so.3, libssl.so.3), which the dynamic loader opens at the first use: N.ssl calls its C functions by name.
const build = (N) => {
  const { H, K } = N, C = N.C, found = {}, at = (f) => found[f] ??= H.call(-1, f);
  const load = () => {
    const { RTLD_NOW, RTLD_GLOBAL } = K.constants.os.dlopen;
    for (const so of ['libcrypto.so.3', 'libssl.so.3']) if (!H.call(at('dlopen'), so, RTLD_NOW | RTLD_GLOBAL)) throw Object.assign(new Error(`Cannot load ${so}: node:crypto and node:tls need the system's OpenSSL 3`), { code: 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM' });
    load.done = true; process.versions.openssl = cstr(L.OpenSSL_version(C.OPENSSL_VERSION_STRING));
  };
  /** L.NAME(...args) calls the C function NAME. Arguments go as in N.sys; a list is an array of words. A 32-bit result is an int. */
  const L = new Proxy({}, { get: (t, f) => t[f] ??= (...a) => {
    if (!load.done) load();
    if (a.length && a[0] === undefined) throw new TypeError('Illegal invocation');
    const p = at(f); if (!p) throw new Error(`The system's OpenSSL has no ${f}`);
    const r = H.call(p, ...a); return r > 0x7fffffff && r <= 0xffffffff ? r | 0 : r;
  } });
  const mem = (p, n) => { const b = new Uint8Array(n); if (n) L.memcpy(b, p, n); return b; }, cstr = (p) => p ? N.dec(mem(p, L.strlen(p))) : undefined;
  /** What F writes through its pointer argument. */
  const ref = (f) => { const p = new BigUint64Array(1); f(p); return Number(p[0]); };
  /** The error OpenSSL queued, as Node words it, or one that says TEXT. */
  const fail = (text) => {
    const all = []; for (let e; e = L.ERR_get_error();) all.push(e);
    if (!all.length) return new Error(text);
    const say = (e) => { const b = new Uint8Array(256); L.ERR_error_string_n(e, b, 256); return N.dec(b, 0, b.indexOf(0)); }, e = all[0];
    const err = new Error(say(e)), reason = cstr(L.ERR_reason_error_string(e)), name = K.sslLibs[e >>> 23 & 255], library = cstr(L.ERR_lib_error_string(e));
    if (all.length > 1) err.opensslErrorStack = all.slice(1).reverse().map(say);
    if (library) err.library = library;
    if (reason) { err.reason = reason; err.code = `ERR_${name === 'SSL' ? '' : 'OSSL_'}${name ? name + '_' : ''}${reason.replaceAll(' ', '_').toUpperCase()}`; }
    return err;
  };
  const raise = (lib, reason) => { L.ERR_new(); L.ERR_set_error(lib, reason, 0); return fail(); };
  const ok = (r, text) => { if (r > 0) return r; throw fail(text); };
  let freed; /** The C object P, freed by the function FREE when O is gone. */
  const own = (o, free, p) => { (freed ??= new FinalizationRegistry(([f, q]) => L[f](q))).register(o, [free, p], o); return p; };
  /** Frees now the C object P that O owned. */
  const drop = (o, free, p) => { if (p) { freed.unregister(o); L[free](p); } };
  /** Runs F with the C object P, which the function FREE ends. */
  const using = (p, free, f) => { try { return f(p); } finally { L[free](p); } };
  const bio = (b, f) => using(L.BIO_new(L.BIO_s_mem()), 'BIO_free', (m) => { if (b.length) L.BIO_write(m, b, b.length); return f(m); });
  /** The bytes that F writes to a BIO; undefined when it gives 0. */
  const print = (f) => using(L.BIO_new(L.BIO_s_mem()), 'BIO_free', (m) => { if (!(f(m) > 0)) return; const b = new Uint8Array(L.BIO_ctrl(m, C.BIO_CTRL_PENDING, 0, 0)); L.BIO_read(m, b, b.length); return b; });
  // OSSL_PARAM arrays: P(key, value) is one; a text, bytes, an int, or an unsigned number as big-endian bytes (un).
  const P = (k, v) => v === undefined ? [] : typeof v === 'string' ? [k, C.OSSL_PARAM_UTF8_STRING, v, H.size(v), -1] : typeof v === 'number' ? [k, C.OSSL_PARAM_INTEGER, new BigInt64Array([BigInt(v)]), 8, -1] : v.un ? [k, C.OSSL_PARAM_UNSIGNED_INTEGER, v.un.slice().reverse(), v.un.length, -1] : [k, C.OSSL_PARAM_OCTET_STRING, v, v.length, -1];
  const un = (b) => b && { un: b.length ? b : new Uint8Array(1) }, params = (o) => Object.entries(o).flatMap(([k, v]) => P(k, v));
  const bn = (b) => ok(L.BN_bin2bn(b, b.length, 0)), unbn = (p, n = L.BN_num_bits(p) + 7 >> 3) => { const b = new Uint8Array(n); L.BN_bn2binpad(p, b, n); return b; };
  const cmem = (b) => { const p = L.CRYPTO_malloc(b.length || 1, 0, 0); L.memcpy(p, b, b.length); return p; }; // bytes that OpenSSL frees
  return N.ssl = { L, at, raise, cmem, drop, mem, cstr, ref, fail, ok, own, using, bio, print, P: params, un, bn, unbn };
};
const core = (N) => N.ssl ?? build(N);

class NoHttp2 { constructor() { throw Object.assign(new Error('HTTP/2 is not available in Quench'), { code: 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM' }); } }
export default {
  // HTTP/2 is not implemented: its constants, and the buffers its lib reads at load.
  http2: (N) => ({ constants: N.K.http2, nameForErrorCode: N.K.http2Errors, kBitfield: 0, kSessionPriorityListenerCount: 1, kSessionFrameErrorListenerCount: 2, kSessionMaxInvalidFrames: 4, kSessionMaxRejectedStreams: 8, kSessionUint8FieldCount: 12, ...N.K.pick(['kSessionHasRemoteSettingsListeners', 'kSessionRemoteSettingsIsUpToDate', 'kSessionHasPingListeners', 'kSessionHasAltsvcListeners']), sessionState: new Float64Array(9), streamState: new Float64Array(6), streamStats: new Float64Array(6), sessionStats: new Float64Array(9), settingsBuffer: new Uint32Array(29), optionsBuffer: new Uint32Array(14), nghttp2ErrorString: (c) => `nghttp2 error ${c}`, refreshDefaultSettings() {}, packSettings() {}, setCallbackFunctions() {}, Http2Session: NoHttp2, Http2Stream: NoHttp2 }),
  crypto: (N) => {
    const { L, at, raise, cmem, mem, cstr, ref, fail, ok, own, using, bio, print, P, un, bn, unbn } = core(N), { C, K } = N;
    const SECRET = 0, PUBLIC = 1, PRIVATE = 2, FORMAT = { kKeyFormatDER: 0, kKeyFormatPEM: 1, kKeyFormatJWK: 2 }, TYPE = { kKeyEncodingPKCS1: 0, kKeyEncodingPKCS8: 1, kKeyEncodingSPKI: 2, kKeyEncodingSEC1: 3 };
    const throwing = (f) => { throw typeof f === 'string' ? N.fault(f) : f; };
    const Buf = () => N.require('buffer').Buffer;
    const owner = new WeakMap(); // a KeyObject's handle
    // Bytes of a string (in encoding enc), a buffer, an ArrayBuffer, or a secret key (its handle or KeyObject).
    const bytes = (x, enc) => typeof x === 'string' ? Buf().from(x, enc) : x?.k ?? owner.get(x)?.k ?? N.u8(x);
    // A Buffer over the bytes u, or their text in encoding enc.
    const out = (u, enc) => { const b = Buf().from(u.buffer, u.byteOffset, u.byteLength); return enc && enc !== 'buffer' ? b.toString(enc) : b; };
    const ab = (u) => u.byteLength === u.buffer.byteLength ? u.buffer : u.slice().buffer, b64 = (u) => u.toBase64({ alphabet: 'base64url', omitPadding: true });
    const eq = (a, b) => a.length === b.length && L.CRYPTO_memcmp(a, b, a.length) === 0;
    const random = (n) => { const b = new Uint8Array(n); if (n) ok(L.RAND_bytes(b, n), 'Generating random bytes failed'); return b; };
    /** What F(buffer, length pointer) makes: it says the length for buffer 0 first. */
    const sized = (f, text) => { const n = new BigUint64Array(1); ok(f(0, n), text); const b = new Uint8Array(Number(n[0])); ok(f(b, n), text); return b.subarray(0, Number(n[0])); };
    const md = (name, what = '') => L.EVP_get_digestbyname(name) || throwing(Object.assign(new TypeError(`Invalid ${what}digest: ${name}`), { code: 'ERR_CRYPTO_INVALID_DIGEST' })), mdName = (name, what) => cstr(L.EVP_MD_get0_name(md(name, what)));
    // A job: new Job(mode, ...args). run() returns [err, result] in sync mode, else calls ondone(err, result) on the loop.
    const JOB = (fn, check = () => {}) => class { constructor(m, ...a) { check(...a); this.m = m; this.a = a; } run() { const r = [undefined, undefined]; try { r[1] = fn(...this.a); } catch (e) { r[0] = e; } if (this.m === C.kCryptoJobSync) return r; N.later(() => this.ondone?.(...r), this); } };

    class Hash {
      constructor(alg, len) {
        const from = alg instanceof Hash && alg, m = from ? from.m : L.EVP_get_digestbyname(alg); if (!m) throw fail('Digest method not supported');
        this.c = own(this, 'EVP_MD_CTX_free', L.EVP_MD_CTX_new()); this.m = m; this.n = L.EVP_MD_get_size(m);
        ok(from ? L.EVP_MD_CTX_copy_ex(this.c, from.c) : L.EVP_DigestInit_ex(this.c, m, 0), 'Digest method not supported');
        if (len === undefined || len === this.n) return;
        if (!(L.EVP_MD_get_flags(m) & C.EVP_MD_FLAG_XOF)) { throw raise(C.ERR_LIB_EVP, C.EVP_R_NOT_XOF_OR_INVALID_LENGTH); }
        this.n = len; this.xof = true;
      }
      update(d, enc) { d = bytes(d, enc); return L.EVP_DigestUpdate(this.c, d, d.length) === 1; }
      digest(enc) { if (!this.d) { this.d = new Uint8Array(this.n); if (this.n) ok(this.xof ? L.EVP_DigestFinalXOF(this.c, this.d, this.n) : L.EVP_DigestFinal_ex(this.c, this.d, 0)); } return out(this.d.slice(), enc); }
    }
    class Hmac {
      init(name, key) { const k = bytes(key); this.c = own(this, 'HMAC_CTX_free', L.HMAC_CTX_new()); this.m = md(name); ok(L.HMAC_Init_ex(this.c, k, k.length, this.m, 0)); return this; }
      update(d, enc) { d = bytes(d, enc); return L.HMAC_Update(this.c, d, d.length) === 1; }
      digest(enc) { let d = new Uint8Array(0); if (this.c) { d = new Uint8Array(L.EVP_MD_get_size(this.m)); ok(L.HMAC_Final(this.c, d, 0)); this.c = 0; } return out(d, enc); }
    }
    /** LEN bytes from the key derivation function NAME. */
    const kdf = (name, o, len) => using(L.EVP_KDF_fetch(0, name, 0), 'EVP_KDF_free', (f) => using(L.EVP_KDF_CTX_new(f), 'EVP_KDF_CTX_free', (c) => { const b = new Uint8Array(len); if (len) ok(L.EVP_KDF_derive(c, b, len, P(o)), 'Deriving bits failed'); return b; }));

    // Asymmetric keys: an EVP_PKEY, made from its parameters, by generation, or by OpenSSL's decoders.
    const KEYPAIR = 0x87, PUBKEY = 0x86, PARAMS = 0x84;
    const context = (type, f) => using(typeof type === 'string' ? L.EVP_PKEY_CTX_new_from_name(0, type, 0) : L.EVP_PKEY_CTX_new_from_pkey(0, type, 0), 'EVP_PKEY_CTX_free', f);
    const fromData = (type, o, sel) => context(type, (c) => { let p; L.EVP_PKEY_fromdata_init(c); p = ref((q) => L.EVP_PKEY_fromdata(c, q, sel, P(o))); if (!p) L.ERR_clear_error(); return p; });
    const generate = (type, o, paramgen) => context(type, (c) => { ok(paramgen ? L.EVP_PKEY_paramgen_init(c) : L.EVP_PKEY_keygen_init(c), 'Key generation job failed'); const ps = P(o); if (ps.length) ok(L.EVP_PKEY_CTX_set_params(c, ps), 'Key generation job failed'); return ref((q) => ok(L.EVP_PKEY_generate(c, q), 'Key generation job failed')); });
    const kind = (p) => cstr(L.EVP_PKEY_get0_type_name(p)).toLowerCase().replace('dhx', 'dh');
    const number = (p, name, n) => { const b = ref((q) => L.EVP_PKEY_get_bn_param(p, name, q)); if (!b) { L.ERR_clear_error(); return; } return using(b, 'BN_clear_free', () => unbn(b, n)); };
    const string = (p, name) => { const b = new Uint8Array(80); if (L.EVP_PKEY_get_utf8_string_param(p, name, b, 80, 0) !== 1) { L.ERR_clear_error(); return; } return N.dec(b, 0, b.indexOf(0)); };
    const octets = (p, name) => sized((b, n) => L.EVP_PKEY_get_octet_string_param(p, name, b, b ? b.length : 0, n));
    const STRUCT = { [TYPE.kKeyEncodingPKCS1]: 'type-specific', [TYPE.kKeyEncodingSEC1]: 'type-specific', [TYPE.kKeyEncodingSPKI]: 'SubjectPublicKeyInfo', [TYPE.kKeyEncodingPKCS8]: 'PrivateKeyInfo' };
    let nothing;
    const decode = (d, pem, struct, type, sel) => {
      const q = L.CRYPTO_zalloc(8, 0, 0);
      try {
        return using(L.OSSL_DECODER_CTX_new_for_pkey(q, pem ? 'PEM' : 'DER', struct ?? 0, type ?? 0, sel, 0, 0), 'OSSL_DECODER_CTX_free', (c) => {
          L.OSSL_DECODER_CTX_set_pem_password_cb(c, at('PEM_def_callback'), nothing ??= cmem(new Uint8Array(1))); // OpenSSL would else ask the terminal
          return bio(d, (m) => L.OSSL_DECODER_from_bio(c, m)) === 1 ? Number(new BigUint64Array(mem(q, 8).buffer)[0]) : 0;
        });
      } finally { L.CRYPTO_free(q, 0, 0); }
    };
    const readPrivate = (d, format, type, pass) => {
      const pem = format === FORMAT.kKeyFormatPEM, ask = at('PEM_def_callback'), secret = N.join([pass ?? [], [0]]); let p; // the callback gives the text at its argument
      if (pem) { if (pass === undefined && /ENCRYPTED/.test(N.dec(d))) throw raise(C.ERR_LIB_CRYPTO, C.ERR_R_INTERRUPTED_OR_CANCELLED); p = bio(d, (m) => L.PEM_read_bio_PrivateKey(m, 0, ask, secret)); }
      else if (type === TYPE.kKeyEncodingPKCS8 && d[d[1] & 128 ? 2 + (d[1] & 127) : 2] !== 2) { if (pass === undefined) throw N.fault('ERR_MISSING_PASSPHRASE', 'Passphrase required for encrypted key'); p = bio(d, (m) => L.d2i_PKCS8PrivateKey_bio(m, 0, ask, secret)); }
      else p = decode(d, false, type === TYPE.kKeyEncodingPKCS8 ? 0 : STRUCT[type], type === TYPE.kKeyEncodingPKCS1 ? 'RSA' : type === TYPE.kKeyEncodingSEC1 ? 'EC' : 0, KEYPAIR);
      if (p) { L.ERR_clear_error(); return p; }
      throw fail('Failed to read private key');
    };
    const readPublic = (d, format, type, pass) => {
      if (format === FORMAT.kKeyFormatPEM) {
        const t = N.dec(d);
        if (/-----BEGIN (TRUSTED |X509 )?CERTIFICATE-----/.test(t)) return using(ok(bio(d, (m) => L.PEM_read_bio_X509(m, 0, 0, '')), 'Failed to read asymmetric key'), 'X509_free', (x) => ok(L.X509_get_pubkey(x)));
        if (/-----BEGIN [\w ]*PRIVATE KEY-----/.test(t)) return readPrivate(d, format, type, pass);
      } else if (type === TYPE.kKeyEncodingPKCS8 || type === TYPE.kKeyEncodingSEC1) return readPrivate(d, format, type, pass);
      const pem = format === FORMAT.kKeyFormatPEM, p = decode(d, pem, pem ? 0 : STRUCT[type], !pem && type === TYPE.kKeyEncodingPKCS1 ? 'RSA' : 0, PUBKEY);
      if (p) { L.ERR_clear_error(); return p; }
      if (!pem && type === TYPE.kKeyEncodingPKCS1) { L.ERR_clear_error(); return readPrivate(d, format, type, pass); }
      throw fail('Failed to read asymmetric key');
    };
    const write = (p, type, format, enc, cipher, pass) => {
      if (enc === TYPE.kKeyEncodingPKCS1 && kind(p) !== 'rsa') throw N.fault('ERR_CRYPTO_INCOMPATIBLE_KEY', 'The selected key encoding pkcs1 can only be used for RSA keys.');
      if (enc === TYPE.kKeyEncodingSEC1 && kind(p) !== 'ec') throw N.fault('ERR_CRYPTO_INCOMPATIBLE_KEY', 'The selected key encoding sec1 can only be used for EC keys.');
      if (cipher != null && !L.EVP_get_cipherbyname(cipher)) throw N.fault('ERR_CRYPTO_UNKNOWN_CIPHER'); const secret = cipher != null && N.join([bytes(pass), [0]]), k = secret.length - 1;
      const b = secret && enc !== TYPE.kKeyEncodingPKCS8 ? print((m) => L.PEM_write_bio_PrivateKey_traditional(m, p, L.EVP_get_cipherbyname(cipher), secret, k, 0, 0)) : using(L.OSSL_ENCODER_CTX_new_for_pkey(p, type === PRIVATE ? KEYPAIR : PUBKEY, format === FORMAT.kKeyFormatPEM ? 'PEM' : 'DER', STRUCT[enc], 0), 'OSSL_ENCODER_CTX_free', (c) => {
        if (secret) { ok(L.OSSL_ENCODER_CTX_set_cipher(c, cipher, 0)); ok(L.OSSL_ENCODER_CTX_set_passphrase(c, secret, k)); }
        return print((m) => L.OSSL_ENCODER_to_bio(c, m));
      });
      if (!b) throw fail(`Failed to encode ${type === PRIVATE ? 'private' : 'public'} key`);
      return format === FORMAT.kKeyFormatPEM ? N.dec(b) : out(b);
    };
    const CURVES = { 'P-256': 'prime256v1', secp256k1: 'secp256k1', 'P-384': 'secp384r1', 'P-521': 'secp521r1' }, RSA = { n: 'n', e: 'e', d: 'd', p: 'rsa-factor1', q: 'rsa-factor2', dp: 'rsa-exponent1', dq: 'rsa-exponent2', qi: 'rsa-coefficient1' };
    class KeyObjectHandle {
      set(type, p) { this.type = type; this.p = own(this, 'EVP_PKEY_free', p); return this; }
      init(type, data, format, enc, pass) {
        if (type === SECRET) { this.type = type; this.k = bytes(data).slice(); return; }
        if (data instanceof KeyObjectHandle) { L.EVP_PKEY_up_ref(data.p); this.set(type, data.p); return; }
        this.set(type, (type === PUBLIC ? readPublic : readPrivate)(bytes(data), format, enc, pass == null ? undefined : bytes(pass)));
      }
      initECRaw(group, pub) { const p = fromData('EC', { group, pub: bytes(pub) }, PUBKEY); if (p) this.set(PUBLIC, p); return !!p; }
      initEDRaw(name, d, type) { const p = fromData(name, { [type === PRIVATE ? 'priv' : 'pub']: bytes(d) }, type === PRIVATE ? KEYPAIR : PUBKEY); if (p) this.set(type, p); return !!p; }
      initJwk(j, crv) {
        const u = (k) => j[k] === undefined ? undefined : typeof j[k] === 'string' ? bytes(j[k], 'base64url') : throwing(N.fault('ERR_CRYPTO_INVALID_JWK', 'Invalid JWK data')), type = j.d === undefined ? PUBLIC : PRIVATE, sel = type === PRIVATE ? KEYPAIR : PUBKEY;
        if (j.kty === 'oct') { this.type = SECRET; this.k = u('k')?.slice() ?? throwing(N.fault('ERR_CRYPTO_INVALID_JWK', 'Invalid JWK secret key format')); return SECRET; }
        if (j.kty === 'RSA') this.set(type, fromData('RSA', Object.fromEntries(Object.entries(RSA).map(([k, n]) => [n, un(u(k))])), sel) || throwing(N.fault('ERR_CRYPTO_INVALID_JWK', 'Invalid JWK RSA key')));
        else if (j.kty === 'EC') {
          const group = CURVES[crv] ?? throwing(N.fault('ERR_CRYPTO_INVALID_CURVE', `Invalid JWK EC key curve: ${crv}`)), x = u('x'), y = u('y'); if (!x || !y) throw N.fault('ERR_CRYPTO_INVALID_JWK', 'Invalid JWK EC key');
          this.set(type, fromData('EC', { group, pub: N.join([[4], x, y]), priv: un(u('d')) }, sel) || throwing(N.fault('ERR_CRYPTO_INVALID_JWK', 'Invalid JWK EC key')));
        } else return;
        return type;
      }
      exportJwk(o, pss) {
        if (this.type === SECRET) return Object.assign(o, { kty: 'oct', k: b64(this.k) });
        const p = this.p, t = kind(p), prv = this.type === PRIVATE;
        if (t === 'rsa' || t === 'rsa-pss' && pss) { o.kty = 'RSA'; for (const k of prv ? Object.keys(RSA) : ['n', 'e']) o[k] = b64(number(p, RSA[k])); return o; }
        if (t === 'ec') {
          const g = string(p, 'group'), crv = Object.keys(CURVES).find((c) => CURVES[c] === g) ?? throwing(N.fault('ERR_CRYPTO_JWK_UNSUPPORTED_CURVE', `Unsupported JWK EC curve: ${g}.`)), n = L.EVP_PKEY_get_bits(p) + 7 >> 3;
          Object.assign(o, { kty: 'EC', x: b64(number(p, 'qx', n)), y: b64(number(p, 'qy', n)), crv }); if (prv) o.d = b64(number(p, 'priv', n)); return o;
        }
        const crv = { ed25519: 'Ed25519', ed448: 'Ed448', x25519: 'X25519', x448: 'X448' }[t]; if (!crv) throw N.fault('ERR_CRYPTO_JWK_UNSUPPORTED_KEY_TYPE');
        Object.assign(o, { crv, x: b64(octets(p, 'pub')) }); if (prv) o.d = b64(octets(p, 'priv')); o.kty = 'OKP'; return o;
      }
      getSymmetricKeySize() { return this.k.length; }
      getAsymmetricKeyType() { return kind(this.p); }
      checkEcKeyData() { return context(this.p, (c) => (this.type === PRIVATE ? L.EVP_PKEY_check(c) : L.EVP_PKEY_public_check(c)) === 1); }
      export(format, ...a) { return this.type === SECRET ? out(this.k.slice()) : format === FORMAT.kKeyFormatJWK ? this.exportJwk({}, false) : write(this.p, this.type, format, ...a); }
      keyDetail(o) {
        if (this.type === SECRET) { o.length = this.k.length * 8; return o; }
        const p = this.p, t = kind(p);
        if (t === 'ec') { o.namedCurve = string(p, 'group'); return o; }
        if (t === 'dsa') { o.modulusLength = L.EVP_PKEY_get_bits(p); o.divisorLength = number(p, 'q').length * 8; return o; }
        o.modulusLength = L.EVP_PKEY_get_bits(p); o.publicExponent = ab(number(p, 'e'));
        const h = t === 'rsa-pss' && (string(p, 'digest') ?? (this.export(FORMAT.kKeyFormatDER, this.type === PRIVATE ? TYPE.kKeyEncodingPKCS8 : TYPE.kKeyEncodingSPKI).indexOf('2a864886f70d01010a30', 'hex') < 0 ? undefined : 'sha1')); // parameters all at their defaults read as none
        if (h) { const s = new Int32Array(1); L.EVP_PKEY_get_int_param(p, 'saltlen', s); const low = (x) => x.toLowerCase().replace(/^sha2-/, 'sha').replace('/', '-'); o.hashAlgorithm = low(h); o.mgf1HashAlgorithm = low(string(p, 'mgf1-digest') ?? h); o.saltLength = s[0]; }
        return o;
      }
      equals(o) { return this.type === SECRET ? eq(this.k, o.k) : L.EVP_PKEY_eq(this.p, o.p) === 1; }
    }
    const handle = (type, x) => type === SECRET ? Object.assign(new KeyObjectHandle(), { type, k: x }) : new KeyObjectHandle().set(type, x);
    const keyFrom = (type, data, ...how) => { if (data instanceof KeyObjectHandle) return data; const h = new KeyObjectHandle(); h.init(type, data, ...how); return h; };
    /** A key pair in the encodings that a caller of generateKeyPair asked for. */
    const pair = (p, pf, pt, sf, st, cipher, pass) => { L.EVP_PKEY_up_ref(p); const pub = handle(PUBLIC, p), prv = handle(PRIVATE, p); return [pf === undefined ? pub : pub.export(pf, pt), sf === undefined ? prv : prv.export(sf, st, cipher, pass)]; };

    // Signatures. ECDSA and DSA give two numbers in DER; WebCrypto and 'ieee-p1363' want them side by side.
    const width = (p) => { const t = kind(p); return t === 'ec' ? L.EVP_PKEY_get_bits(p) + 7 >> 3 : t === 'dsa' ? number(p, 'q').length : 0; };
    const toRaw = (d, n) => { const r = new Uint8Array(2 * n); let i = d[1] & 128 ? 2 + (d[1] & 127) : 2; for (const end of [n, 2 * n]) { const len = d[i + 1], x = d.subarray(i + 2, i + 2 + len), y = x.length > n ? x.subarray(x.length - n) : x; r.set(y, end - y.length); i += 2 + len; } return r; };
    const toDer = (r, n) => { const int = (x) => { let i = 0; while (i < x.length - 1 && !x[i]) i++; x = x.subarray(i); return N.join(x[0] & 128 ? [[2, x.length + 1, 0], x] : [[2, x.length], x]); }, b = N.join([int(r.subarray(0, n)), int(r.subarray(n))]); return N.join([b.length > 127 ? [48, 129, b.length] : [48, b.length], b]); };
    const signing = (init, p, alg, pad, salt, f) => using(L.EVP_MD_CTX_new(), 'EVP_MD_CTX_free', (c) => {
      const rsa = kind(p).startsWith('rsa'), o = { 'pad-mode': rsa && pad !== undefined ? pad : undefined, saltlen: rsa && salt !== undefined && (pad === C.RSA_PKCS1_PSS_PADDING || kind(p) === 'rsa-pss') ? salt : undefined };
      ok(L[init](c, 0, alg == null ? 0 : mdName(alg), 0, 0, p, P(o)), 'Failed to initialize the signature'); return f(c);
    });
    const sign = (p, d, alg, pad, salt, enc) => { const s = signing('EVP_DigestSignInit_ex', p, alg, pad, salt, (c) => sized((b, n) => L.EVP_DigestSign(c, b, n, d, d.length), 'Signing failed')), n = enc === C.kSigEncP1363 && width(p); return n ? toRaw(s, n) : s; };
    const verify = (p, d, sig, alg, pad, salt, enc) => { const n = enc === C.kSigEncP1363 && width(p); if (n && sig.length !== 2 * n) return false; if (n) sig = toDer(sig, n); const r = signing('EVP_DigestVerifyInit_ex', p, alg, pad, salt, (c) => L.EVP_DigestVerify(c, sig, sig.length, d, d.length)); L.ERR_clear_error(); return r === 1; };
    class Signer {
      init(alg) { if (/^dss1$/i.test(alg)) alg = 'SHA1'; md(alg); this.alg = alg; this.d = []; }
      update(d, enc) { this.d.push(bytes(d, enc).slice()); }
      key(type, ...a) { const k = keyFrom(type, ...a); if (/^(ed|x)\d/.test(kind(k.p))) throw N.fault('ERR_CRYPTO_UNSUPPORTED_OPERATION'); return k.p; }
    }
    class Sign extends Signer { sign(data, format, type, pass, pad, salt, enc) { return out(sign(this.key(PRIVATE, data, format, type, pass), N.join(this.d), this.alg, pad, salt, enc)); } }
    class Verify extends Signer { verify(data, format, type, pass, sig, pad, salt, enc) { return verify(this.key(PUBLIC, data, format, type, pass), N.join(this.d), bytes(sig), this.alg, pad, salt, enc); } }
    const rsaOp = (op, p, d, pad, hash, label) => context(p, (c) => {
      ok(L[`EVP_PKEY_${op}_init`](c)); ok(L.EVP_PKEY_CTX_set_rsa_padding(c, pad));
      if (op === 'decrypt' && pad === C.RSA_PKCS1_PADDING && L.EVP_PKEY_CTX_ctrl_str(c, 'rsa_pkcs1_implicit_rejection', '1') <= 0) { L.ERR_clear_error(); throw N.fault('ERR_INVALID_ARG_VALUE', 'RSA_PKCS1_PADDING is no longer supported for private decryption'); }
      if (hash !== undefined) ok(L.EVP_PKEY_CTX_set_rsa_oaep_md(c, L.EVP_get_digestbyname(hash)));
      if (label?.byteLength) { const l = bytes(label); ok(L.EVP_PKEY_CTX_set0_rsa_oaep_label(c, cmem(l), l.length)); }
      return sized((b, n) => L[`EVP_PKEY_${op}`](c, b, n, d, d.length));
    });
    const rsaFn = (op, type) => (data, format, enc, pass, buffer, pad, hash, label) => { if (hash !== undefined && !L.EVP_get_digestbyname(hash)) throw raise(C.ERR_LIB_EVP, C.EVP_R_INVALID_DIGEST); return out(rsaOp(op, keyFrom(type, data, format, enc, pass).p, bytes(buffer), pad, hash, label).slice()); };
    const derive = (p, peer) => context(p, (c) => { ok(L.EVP_PKEY_derive_init(c), 'Deriving bits failed'); if (kind(p) === 'dh') L.EVP_PKEY_CTX_set_params(c, P({ pad: 1 })); if (L.EVP_PKEY_derive_set_peer(c, peer) !== 1) throw fail('Deriving bits failed'); return sized((b, n) => L.EVP_PKEY_derive(c, b, n), 'Deriving bits failed'); });

    // Ciphers.
    const MODE = { [C.EVP_CIPH_ECB_MODE]: 'ecb', [C.EVP_CIPH_CBC_MODE]: 'cbc', [C.EVP_CIPH_CFB_MODE]: 'cfb', [C.EVP_CIPH_OFB_MODE]: 'ofb', [C.EVP_CIPH_CTR_MODE]: 'ctr', [C.EVP_CIPH_GCM_MODE]: 'gcm', [C.EVP_CIPH_CCM_MODE]: 'ccm', [C.EVP_CIPH_XTS_MODE]: 'xts', [C.EVP_CIPH_WRAP_MODE]: 'wrap', [C.EVP_CIPH_OCB_MODE]: 'ocb', [C.EVP_CIPH_STREAM_CIPHER]: 'stream' };
    const badTag = (n) => N.fault('ERR_CRYPTO_INVALID_AUTH_TAG', `Invalid authentication tag length: ${n}`), gcmTag = (n) => n === 4 || n === 8 || n >= 12 && n <= 16;
    class CipherBase {
      constructor(enc) { this.enc = enc === true; }
      initiv(name, key, iv, tagLen) {
        const e = L.EVP_get_cipherbyname(name); if (!e) throw N.fault('ERR_CRYPTO_UNKNOWN_CIPHER');
        key = bytes(key); const ivLen = L.EVP_CIPHER_get_iv_length(e), mode = this.mode = MODE[L.EVP_CIPHER_get_mode(e)], chacha = /^chacha20-poly1305$/i.test(name); this.aead = chacha || ['gcm', 'ccm', 'ocb'].includes(mode);
        if (iv == null) { if (ivLen) throw N.fault('ERR_CRYPTO_INVALID_IV'); } else { iv = bytes(iv); if (!this.aead && iv.length !== ivLen || this.aead && !iv.length || chacha && iv.length > 12) throw N.fault('ERR_CRYPTO_INVALID_IV'); }
        const c = this.c = own(this, 'EVP_CIPHER_CTX_free', L.EVP_CIPHER_CTX_new());
        if (mode === 'wrap') L.EVP_CIPHER_CTX_set_flags(c, C.EVP_CIPHER_CTX_FLAG_WRAP_ALLOW);
        ok(L.EVP_CipherInit_ex(c, e, 0, 0, 0, this.enc), 'Failed to initialize cipher');
        if (this.aead) {
          if (L.EVP_CIPHER_CTX_ctrl(c, C.EVP_CTRL_AEAD_SET_IVLEN, iv.length, 0) !== 1) { L.ERR_clear_error(); throw N.fault('ERR_CRYPTO_INVALID_IV'); }
          if (tagLen < 0 && chacha) tagLen = 16;
          if (mode === 'gcm') { if (tagLen >= 0 && !gcmTag(tagLen)) throw badTag(tagLen); }
          else {
            if (tagLen < 0) throw N.fault('ERR_CRYPTO_INVALID_AUTH_TAG', `authTagLength required for ${name}`);
            if (L.EVP_CIPHER_CTX_ctrl(c, C.EVP_CTRL_AEAD_SET_TAG, tagLen, 0) !== 1) { L.ERR_clear_error(); throw badTag(tagLen); }
            if (mode === 'ccm') this.max = iv.length === 12 ? 16777215 : iv.length === 13 ? 65535 : 2 ** 31 - 1;
          }
          this.tagLen = tagLen;
        }
        if (L.EVP_CIPHER_CTX_set_key_length(c, key.length) !== 1) { L.ERR_clear_error(); throw N.fault('ERR_CRYPTO_INVALID_KEYLEN'); }
        ok(L.EVP_CipherInit_ex(c, 0, 0, key, iv ?? 0, this.enc), 'Failed to initialize cipher'); this.bs = L.EVP_CIPHER_get_block_size(e);
      }
      setAutoPadding(on) { return !!this.c && L.EVP_CIPHER_CTX_set_padding(this.c, on) === 1; }
      check(n) { if (n > this.max) throw N.fault('ERR_CRYPTO_INVALID_MESSAGELEN'); }
      pass() { if (this.tag && !this.passed) { this.passed = true; return L.EVP_CIPHER_CTX_ctrl(this.c, C.EVP_CTRL_AEAD_SET_TAG, this.tag.length, this.tag) === 1; } return true; }
      step(o, d) { const n = new Int32Array(1); return L.EVP_CipherUpdate(this.c, o, n, d, d.length) === 1 ? n[0] : -1; }
      setAAD(a, plain) {
        if (!this.c || !this.aead) return false;
        if (this.mode === 'ccm') { if (plain < 0) throw N.fault('ERR_MISSING_ARGS', 'options.plaintextLength required for CCM mode with AAD'); this.check(plain); if (!this.enc && !this.pass()) return false; if (L.EVP_CipherUpdate(this.c, 0, new Int32Array(1), 0, plain) !== 1) return false; }
        return this.step(0, bytes(a)) >= 0;
      }
      setAuthTag(t) {
        if (!this.c || !this.aead || this.enc || this.tag) return false;
        t = bytes(t); if (this.mode === 'gcm' ? !gcmTag(t.length) || this.tagLen >= 0 && this.tagLen !== t.length : t.length !== this.tagLen) throw badTag(t.length);
        if (this.mode === 'gcm' && this.tagLen < 0 && t.length !== 16 && N.options['--pending-deprecation']) N.require('process').emitWarning('Using AES-GCM authentication tags of less than 128 bits without specifying the authTagLength option when initializing decryption is deprecated.', 'DeprecationWarning', 'DEP0182');
        this.tag = t.slice(); return true;
      }
      getAuthTag() { return !this.c && this.enc && this.tag ? out(this.tag) : undefined; }
      update(d, enc) {
        if (!this.c) throw N.fault('ERR_CRYPTO_INVALID_STATE', 'Unsupported state');
        d = bytes(d, enc); this.check(d.length); if (!this.enc && this.aead) this.pass();
        const o = new Uint8Array(d.length + this.bs + (this.mode === 'wrap' ? 8 : 0)), n = this.step(o, d);
        if (n < 0) { L.ERR_clear_error(); if (!this.enc && this.mode === 'ccm') { this.bad = true; return out(new Uint8Array(0)); } throw N.fault('ERR_CRYPTO_INVALID_STATE', 'Trying to add data in unsupported state'); }
        return out(o.slice(0, n));
      }
      final() {
        const c = this.c; if (!c) throw N.fault('ERR_CRYPTO_INVALID_STATE', 'Unsupported state'); if (!this.enc && this.aead) this.pass();
        const o = new Uint8Array(this.bs), n = new Int32Array(1); let good = !this.enc && this.mode === 'ccm' ? !this.bad : L.EVP_CipherFinal_ex(c, o, n) === 1;
        if (good && this.enc && this.aead) { this.tag = new Uint8Array(this.tagLen >= 0 ? this.tagLen : 16); good = L.EVP_CIPHER_CTX_ctrl(c, C.EVP_CTRL_AEAD_GET_TAG, this.tag.length, this.tag) === 1; }
        this.c = 0; if (!good) throw fail(this.aead ? 'Unsupported state or unable to authenticate data' : 'Unsupported state');
        return out(o.slice(0, n[0]));
      }
    }
    const cipherInfo = (o, name, kl, il) => {
      const c = typeof name === 'string' ? L.EVP_get_cipherbyname(name) : L.EVP_get_cipherbyname(L.OBJ_nid2sn(name)); if (!c) return;
      const mode = MODE[L.EVP_CIPHER_get_mode(c)], nid = L.EVP_CIPHER_get_nid(c); let ivLength = L.EVP_CIPHER_get_iv_length(c), keyLength = L.EVP_CIPHER_get_key_length(c);
      if (kl !== undefined) { if (kl !== keyLength && !(L.EVP_CIPHER_get_flags(c) & C.EVP_CIPH_VARIABLE_LENGTH)) return; keyLength = kl; }
      if (il !== undefined) { if (mode === 'ccm' ? il < 7 || il > 13 : mode === 'gcm' ? il < 1 : mode === 'ocb' ? il < 1 || il > 15 : il !== ivLength) return; ivLength = il; }
      Object.assign(o, { mode, name: cstr(L.OBJ_nid2sn(nid)), nid }); if (mode !== 'stream') o.blockSize = L.EVP_CIPHER_get_block_size(c); if (ivLength) o.ivLength = ivLength; o.keyLength = keyLength; return o;
    };
    const aes = (mode, key, d, variant, p1, p2, p3) => {
      const [bits, m] = AES[variant], enc = mode === C.kWebCryptoCipherEncrypt, gcm = m === 'gcm', c = new CipherBase(enc), k = bytes(key);
      if (m === 'ctr') { // WebCrypto's counter is the last p2 bits only: a wrap inside them must not carry further
        const iv = bytes(p1).slice(), big = (b) => BigInt('0x' + b.toHex()), n = BigInt(p2), size = 1n << n, start = big(iv) & size - 1n, blocks = BigInt(Math.ceil(d.byteLength / 16)), u = bytes(d); if (blocks > size) throw new Error('Cipher job failed');
        const run = (v, x) => { const z = new CipherBase(enc); z.initiv(`aes-${bits}-ctr`, k, v, -1); return z.update(x); }, left = Number(size - start < blocks ? size - start : blocks) * 16;
        const wrapped = Uint8Array.fromHex((big(iv) - start).toString(16).padStart(32, '0')); return N.join([run(iv, u.subarray(0, left)), run(wrapped, u.subarray(left))]);
      }
      c.initiv(m === 'wrap' ? `id-aes${bits}-wrap` : `aes-${bits}-${m}`, k, m === 'wrap' ? new Uint8Array(8).fill(0xa6) : p1, gcm ? enc ? p2 : p2.byteLength : -1);
      if (gcm) { if (!enc) c.setAuthTag(p2); if (p3?.byteLength) c.setAAD(p3); }
      return N.join([c.update(d), c.final(), gcm && enc ? c.getAuthTag() : []]);
    };
    const AES = ['ctr', 'cbc', 'gcm', 'wrap'].flatMap((m) => [128, 192, 256].map((b) => [b, m, `kKeyVariantAES_${m === 'wrap' ? 'KW' : m.toUpperCase()}_${b}`])); // a variant is its place here

    // Diffie-Hellman over numbers and curves.
    const MODP = { modp1: 'rfc2409_prime_768', modp2: 'rfc2409_prime_1024', modp5: 'rfc3526_prime_1536', modp14: 'rfc3526_prime_2048', modp15: 'rfc3526_prime_3072', modp16: 'rfc3526_prime_4096', modp17: 'rfc3526_prime_6144', modp18: 'rfc3526_prime_8192' };
    const modp = (name) => L[`BN_get_${Object.hasOwn(MODP, name) ? MODP[name] : throwing('ERR_CRYPTO_UNKNOWN_DH_GROUP')}`](0), word = (n) => Uint8Array.of(n >>> 24, n >>> 16, n >>> 8, n);
    class DiffieHellman {
      constructor(p, g) {
        this.dh = own(this, 'DH_free', L.DH_new());
        if (typeof p === 'number' && p < 2) throw raise(C.ERR_LIB_DH, C.DH_R_MODULUS_TOO_SMALL); if (typeof g === 'number') g = g < 2 ? [] : word(g); else g = bytes(g); if (!g.some((x, i) => x > (i === g.length - 1 ? 1 : 0))) throw raise(C.ERR_LIB_DH, C.DH_R_BAD_GENERATOR);
        if (typeof p === 'number') ok(L.DH_generate_parameters_ex(this.dh, p, L.BN_get_word(bn(g)), 0)); else L.DH_set0_pqg(this.dh, bn(bytes(p)), 0, bn(g));
        const c = new Int32Array(1); ok(L.DH_check(this.dh, c), 'Checking DH parameters failed'); this.verifyError = c[0];
      }
      get(name, code, text) { const p = L[`DH_get0_${name}`](this.dh); if (!p) throw N.fault('ERR_CRYPTO_INVALID_STATE', text); return out(unbn(p)); }
      generateKeys() { ok(L.DH_generate_key(this.dh), 'Key generation failed'); return this.getPublicKey(); }
      computeSecret(k) {
        k = bytes(k); return using(bn(k), 'BN_free', (b) => {
          const c = new Int32Array(1); L.DH_check_pub_key(this.dh, b, c); L.ERR_clear_error();
          if (c[0]) throw c[0] & 3 ? N.fault('ERR_CRYPTO_INVALID_KEYLEN', `Supplied key is too ${c[0] & 1 ? 'small' : 'large'}`) : N.fault('ERR_CRYPTO_INVALID_KEYTYPE', 'Unspecified validation error');
          const o = new Uint8Array(L.DH_size(this.dh)), n = L.DH_compute_key(o, b, this.dh); if (n < 0) throw fail('Computing the secret failed'); o.copyWithin(o.length - n, 0, n).fill(0, 0, o.length - n); return out(o);
        });
      }
      getPrime() { return this.get('p', 0, 'p is null'); } getGenerator() { return this.get('g', 0, 'g is null'); }
      getPublicKey() { return this.get('pub_key', 0, 'No public key - did you forget to generate one?'); } getPrivateKey() { return this.get('priv_key', 0, 'No private key - did you forget to generate one?'); }
      setPublicKey(k) { L.DH_set0_key(this.dh, bn(bytes(k)), 0); } setPrivateKey(k) { L.DH_set0_key(this.dh, 0, bn(bytes(k))); }
    }
    class DiffieHellmanGroup extends DiffieHellman { constructor(name) { const p = modp(name); super(unbn(p), 2); L.BN_free(p); } }
    const curve = (name) => L.OBJ_sn2nid(name) || throwing('ERR_CRYPTO_INVALID_CURVE');
    const point = (g, b, f) => using(L.EC_POINT_new(g), 'EC_POINT_free', (q) => { const good = L.EC_POINT_oct2point(g, q, b, b.length, 0) === 1; L.ERR_clear_error(); return f(good && q); });
    const pointBytes = (g, q, form) => { const n = L.EC_POINT_point2oct(g, q, form, 0, 0, 0), b = new Uint8Array(n); ok(L.EC_POINT_point2oct(g, q, form, b, n, 0), 'Failed to get public key'); return out(b); };
    class ECDH {
      constructor(name) { this.k = undefined; this.e = own(this, 'EC_KEY_free', ok(L.EC_KEY_new_by_curve_name(curve(name)), 'Failed to create key using named curve')); this.g = L.EC_KEY_get0_group(this.e); }
      generateKeys() { ok(L.EC_KEY_generate_key(this.e), 'Failed to generate key'); }
      getPublicKey(form) { return pointBytes(this.g, L.EC_KEY_get0_public_key(this.e) || throwing(N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to get ECDH public key')), form); }
      getPrivateKey() { return out(unbn(L.EC_KEY_get0_private_key(this.e) || throwing(N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to get ECDH private key')))); }
      setPublicKey(b) { point(this.g, bytes(b), (q) => { if (!q) throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to convert Buffer to EC_POINT'); ok(L.EC_KEY_set_public_key(this.e, q)); }); }
      setPrivateKey(b) {
        using(bn(bytes(b)), 'BN_clear_free', (n) => {
          if (L.BN_is_zero(n) || L.BN_cmp(n, L.EC_GROUP_get0_order(this.g)) >= 0) throw N.fault('ERR_CRYPTO_INVALID_KEYTYPE', 'Private key is not valid for specified curve.');
          using(L.EC_POINT_new(this.g), 'EC_POINT_free', (q) => { ok(L.EC_POINT_mul(this.g, q, n, 0, 0, 0)); ok(L.EC_KEY_set_private_key(this.e, n)); ok(L.EC_KEY_set_public_key(this.e, q)); });
        });
      }
      computeSecret(b) {
        if (L.EC_KEY_check_key(this.e) !== 1) { L.ERR_clear_error(); throw N.fault('ERR_CRYPTO_INVALID_KEYPAIR'); }
        return point(this.g, bytes(b), (q) => { if (!q) return 'ERR_CRYPTO_ECDH_INVALID_PUBLIC_KEY'; const o = new Uint8Array(L.EC_GROUP_get_degree(this.g) + 7 >> 3); ok(L.ECDH_compute_key(o, o.length, q, this.e, 0), 'Failed to compute ECDH key'); return out(o); });
      }
    }
    const dhKeys = (p, g, ...enc) => {
      const named = enc.length === 5; if (named) enc.unshift(g); // a group has no generator
      const ps = typeof p === 'number' ? generate('DH', { pbits: p, generator: g, type: 'generator' }, true) : fromData('DH', { p: un(named ? unbn(modp(p)) : bytes(p)), g: un(named ? Uint8Array.of(2) : typeof g === 'number' ? word(g) : bytes(g)) }, PARAMS);
      return using(ps, 'EVP_PKEY_free', () => pair(generate(ps, {}), ...enc));
    };
    const raw = (h) => ab(octets(h.p, h.type === PRIVATE ? 'priv' : 'pub')), webExport = (format, h) => { if (kind(h.p) === 'ec') L.EVP_PKEY_set_utf8_string_param(h.p, 'point-format', 'uncompressed'); return format === C.kWebCryptoKeyFormatRaw ? raw(h) : ab(N.u8(write(h.p, h.type, FORMAT.kKeyFormatDER, format === C.kWebCryptoKeyFormatPKCS8 ? TYPE.kKeyEncodingPKCS8 : TYPE.kKeyEncodingSPKI))); };
    const spki = (d, f, no) => { d = bytes(d); const s = L.NETSCAPE_SPKI_b64_decode(d, d.length); if (!s) { L.ERR_clear_error(); return no; } return using(s, 'NETSCAPE_SPKI_free', f); };
    const names = (what, fetch) => { const all = new Set(); for (let nid = 1; nid < 1400; nid++) for (const n of [L.OBJ_nid2sn(nid), L.OBJ_nid2ln(nid)]) if (n) { const t = cstr(n), f = L[`EVP_get_${what}byname`](n), m = f && L[`EVP_${fetch}_fetch`](0, L[`EVP_${fetch}_get0_name`](f), 0); if (!m) continue; L[`EVP_${fetch}_free`](m); all.add(/^(RSA-|id-)|With/.test(t) ? t : t.toLowerCase()); } L.ERR_clear_error(); return [...all].sort(); };
    const OKP = { [C.EVP_PKEY_ED25519]: 'ED25519', [C.EVP_PKEY_ED448]: 'ED448', [C.EVP_PKEY_X25519]: 'X25519', [C.EVP_PKEY_X448]: 'X448' }, curveOf = (name) => L.EC_curve_nist2nid(name) || curve(name);
    N.keys = { handle, bytes, out, write, number, octets, string, random, PUBLIC, FORMAT, TYPE };
    const variants = Object.fromEntries(Object.keys(AES).map((k) => [AES[k][2], +k])), len = (n, alg) => { if (n > 255 * L.EVP_MD_get_size(md(alg))) throw N.fault('ERR_CRYPTO_INVALID_KEYLEN'); };
    return {
      Hash, Hmac, KeyObjectHandle, CipherBase, Sign, Verify, DiffieHellman, DiffieHellmanGroup, ECDH, getCipherInfo: cipherInfo,
      HashJob: JOB((alg, d, n) => { const h = new Hash(alg, n === undefined ? n : n / 8); h.update(d); return ab(N.u8(h.digest()).slice()); }),
      HmacJob: JOB((mode, alg, key, d, sig) => { const h = new Hmac().init(alg, key); h.update(d); const m = N.u8(h.digest()).slice(); return mode === C.kSignJobModeSign ? ab(m) : eq(m, bytes(sig)); }, (mode, alg) => md(alg)),
      PBKDF2Job: JOB((pass, salt, iter, n, digest) => ab(kdf('PBKDF2', { pass: bytes(pass), salt: bytes(salt), iter, digest: mdName(digest) }, n)), (p, s, i, n, alg) => md(alg)),
      HKDFJob: JOB((digest, key, salt, info, n) => ab(kdf('HKDF', { digest: mdName(digest), key: bytes(key), salt: bytes(salt), info: bytes(info) }, n)), (alg, k, s, i, n) => len(n, alg)),
      ScryptJob: JOB((pass, salt, n, r, p, max, size) => ab(kdf('SCRYPT', { pass: bytes(pass), salt: bytes(salt), n, r, p, maxmem_bytes: max }, size)), (pass, salt, n, r, p, max) => {
        if (L.EVP_PBE_scrypt(0, 0, 0, 0, n, r, p, max, 0, 0) !== 1) throw N.fault('ERR_CRYPTO_INVALID_SCRYPT_PARAMS', L.ERR_peek_error() ? 'Invalid scrypt params: ' + fail().message : undefined);
      }),
      RandomBytesJob: JOB((buf, off, n) => { bytes(buf).set(random(n), off); }),
      RandomPrimeJob: JOB((bits, safe, add, rem) => using(L.BN_new(), 'BN_clear_free', (p) => { ok(L.BN_generate_prime_ex(p, bits, safe, add ? bn(bytes(add)) : 0, rem ? bn(bytes(rem)) : 0, 0), 'could not generate prime'); return ab(unbn(p, bits + 7 >> 3)); }), (bits, safe, add, rem) => {
        const a = add && bn(bytes(add)); if (a && L.BN_num_bits(a) > bits) throw N.fault('ERR_OUT_OF_RANGE', 'invalid options.add'); if (a && rem && L.BN_cmp(a, bn(bytes(rem))) <= 0) throw N.fault('ERR_OUT_OF_RANGE', 'invalid options.rem');
      }),
      CheckPrimeJob: JOB((x, checks) => using(bn(bytes(x)), 'BN_free', (p) => L.BN_is_prime_ex(p, checks, 0, 0) === 1), (x) => { if (N.u8(x).length > 1 << 25) throw raise(C.ERR_LIB_BN, C.BN_R_BIGNUM_TOO_LONG); }),
      AESCipherJob: JOB((...a) => ab(aes(...a))), SecretKeyGenJob: JOB((bits) => handle(SECRET, random(bits / 8))),
      SignJob: JOB((mode, data, format, type, pass, d, alg, salt, pad, enc, sig) => {
        const p = keyFrom(mode === C.kSignJobModeSign ? PRIVATE : PUBLIC, data, format, type, pass).p; d = bytes(d);
        return mode === C.kSignJobModeSign ? ab(sign(p, d, alg, pad, salt, enc).slice()) : verify(p, d, bytes(sig), alg, pad, salt, enc);
      }, (mode, data, f, t, p, d, alg) => { if (alg != null) md(alg); }),
      RSACipherJob: JOB((mode, key, d, variant, hash, label) => ab(rsaOp(mode === C.kWebCryptoCipherEncrypt ? 'encrypt' : 'decrypt', key.p, bytes(d), C.RSA_PKCS1_OAEP_PADDING, hash, label).slice())),
      RsaKeyPairGenJob: JOB((variant, bits, e, ...enc) => {
        const o = { bits, e: un(word(e)) }; if (variant !== C.kKeyVariantRSA_PSS) return pair(generate('RSA', o), ...enc);
        const [hash, mgf, saltlen, ...rest] = enc; return pair(generate('RSA-PSS', { ...o, digest: hash && mdName(hash), 'mgf1-digest': mgf ?? hash ? mdName(mgf ?? hash, 'MGF1 ') : undefined, saltlen: saltlen < 0 ? undefined : saltlen ?? (hash && L.EVP_MD_get_size(md(hash))) }), ...rest);
      }, (variant, bits, e, hash, mgf) => { if (variant === C.kKeyVariantRSA_PSS) { if (hash !== undefined) md(hash); if (mgf !== undefined) md(mgf, 'MGF1 '); } }),
      DsaKeyPairGenJob: JOB((pbits, qbits, ...enc) => using(generate('DSA', { pbits, qbits: qbits < 0 ? undefined : qbits }, true), 'EVP_PKEY_free', (ps) => pair(generate(ps, {}), ...enc))),
      EcKeyPairGenJob: JOB((name, param, ...enc) => pair(generate('EC', { group: cstr(L.OBJ_nid2sn(curveOf(name))), encoding: param === C.OPENSSL_EC_NAMED_CURVE ? 'named_curve' : 'explicit' }), ...enc), (name) => curveOf(name)),
      NidKeyPairGenJob: JOB((id, ...enc) => pair(generate(OKP[id], {}), ...enc)), DhKeyPairGenJob: JOB(dhKeys, (p) => typeof p === 'string' && modp(p)),
      ECDHBitsJob: JOB((pub, prv) => ab(derive(prv.p, pub.p).slice())), DHBitsJob: JOB((pub, prv) => ab(derive(prv.p, pub.p).slice())), statelessDH: (prv, pub) => out(derive(prv.p, pub.p).slice()),
      ECKeyExportJob: JOB(webExport), RSAKeyExportJob: JOB(webExport), DHKeyExportJob: JOB(webExport),
      ECDHConvertKey: (k, name, form) => { k = bytes(k); if (!k.length) return ''; return using(L.EC_GROUP_new_by_curve_name(curve(name)), 'EC_GROUP_free', (g) => point(g, k, (q) => q ? pointBytes(g, q, form) : throwing(N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to convert Buffer to EC_POINT')))); },
      publicEncrypt: rsaFn('encrypt', PUBLIC), privateDecrypt: rsaFn('decrypt', PRIVATE), privateEncrypt: rsaFn('sign', PRIVATE), publicDecrypt: rsaFn('verify_recover', PUBLIC),
      certVerifySpkac: (d) => spki(d, (s) => using(L.NETSCAPE_SPKI_get_pubkey(s), 'EVP_PKEY_free', (p) => L.NETSCAPE_SPKI_verify(s, p) > 0), false),
      certExportPublicKey: (d) => spki(d, (s) => using(L.NETSCAPE_SPKI_get_pubkey(s), 'EVP_PKEY_free', (p) => out(print((m) => L.PEM_write_bio_PUBKEY(m, p)))), ''),
      certExportChallenge: (d) => spki(d, (s) => { const [, challenge] = new BigUint64Array(mem(Number(new BigUint64Array(mem(s, 8).buffer)[0]), 16).buffer), q = ref((r) => L.ASN1_STRING_to_UTF8(r, Number(challenge))); return out(N.enc(cstr(q))); }, ''),
      createNativeKeyObjectClass(cb) {
        const S = N.isolateSymbols;
        class NativeKeyObject {
          constructor(h) { owner.set(this, h); }
          get [N.privateSymbols.transfer_mode_private_symbol]() { return 2; }
          [S.messaging_clone_symbol]() { const h = owner.get(this); return { data: h.k ?? N.u8(h.export(FORMAT.kKeyFormatDER, h.type === PRIVATE ? TYPE.kKeyEncodingPKCS8 : TYPE.kKeyEncodingSPKI)), deserializeInfo: 'native:' + h.type }; }
          [S.messaging_deserialize_symbol](d) { const h = owner.get(this); h.init(h.type, d, FORMAT.kKeyFormatDER, h.type === PRIVATE ? TYPE.kKeyEncodingPKCS8 : TYPE.kKeyEncodingSPKI); }
        }
        const all = cb(NativeKeyObject); N.revive = (type) => { if (type === 'x509') return N.newCert(); const h = new KeyObjectHandle(); h.type = type; return new all[{ [SECRET]: 1, [PUBLIC]: 2, [PRIVATE]: 3 }[type]](h); }; return all;
      },
      oneShotDigest: (alg, id, cache, d, enc) => { const h = new Hash(alg); h.update(d); return h.digest(enc); },
      getHashes: () => names('digest', 'MD'), getCiphers: () => names('cipher', 'CIPHER'), getCachedAliases: () => ({}),
      getCurves: () => { const n = L.EC_get_builtin_curves(0, 0), b = new BigUint64Array(2 * n); L.EC_get_builtin_curves(b, n); return Array.from({ length: n }, (_, i) => cstr(L.OBJ_nid2sn(Number(b[2 * i] & 0xffffffffn)))); },
      getFipsCrypto: () => 0, setFipsCrypto() {}, testFipsCrypto: () => false, secureHeapUsed() {}, getOpenSSLSecLevelCrypto: () => using(L.SSL_CTX_new(L.TLS_method()), 'SSL_CTX_free', (c) => L.SSL_CTX_get_security_level(c)), setEngine: () => true,
      timingSafeEqual(a, b) { if (a.byteLength !== b.byteLength) throw N.fault('ERR_CRYPTO_TIMING_SAFE_EQUAL_LENGTH', 'Input buffers must have the same byte length'); return eq(bytes(a), bytes(b)); },
      secureBuffer: (n) => new Uint8Array(n),
      ...FORMAT, ...TYPE, ...variants,
      ...K.pick(['kCryptoJobAsync', 'kCryptoJobSync', 'kKeyTypeSecret', 'kKeyTypePublic', 'kKeyTypePrivate', 'kSigEncDER', 'kSigEncP1363', 'kSignJobModeSign', 'kSignJobModeVerify', 'kWebCryptoKeyFormatRaw', 'kWebCryptoKeyFormatPKCS8', 'kWebCryptoKeyFormatSPKI', 'kWebCryptoKeyFormatJWK', 'kWebCryptoCipherEncrypt', 'kWebCryptoCipherDecrypt', 'kKeyVariantRSA_SSA_PKCS1_v1_5', 'kKeyVariantRSA_PSS', 'kKeyVariantRSA_OAEP', 'OPENSSL_EC_NAMED_CURVE', 'OPENSSL_EC_EXPLICIT_CURVE', 'EVP_PKEY_ED25519', 'EVP_PKEY_ED448', 'EVP_PKEY_X25519', 'EVP_PKEY_X448', 'RSA_PKCS1_PSS_PADDING', ...['ALWAYS_CHECK_SUBJECT', 'NEVER_CHECK_SUBJECT', 'NO_WILDCARDS', 'NO_PARTIAL_WILDCARDS', 'MULTI_LABEL_WILDCARDS', 'SINGLE_LABEL_SUBDOMAINS'].map((n) => 'X509_CHECK_FLAG_' + n)]),
    };
  },
};
