// TLS over the system's libssl.so.3: certificates, contexts, and the encrypted stream. OpenSSL works on two memory BIOs; the socket's bytes go in and out of them here.
const make = (N) => {
  const { C, K } = N; N.binding('tcp_wrap');
  const { L, cmem, mem, cstr, ref, fail, ok, own, drop, using, bio, print } = N.ssl, { bytes, out, write, handle, number, octets, string, random, PUBLIC, FORMAT, TYPE } = N.keys;
  const text = (f) => { const b = print(f); return b && N.dec(b); }, each = (stack, f) => stack ? Array.from({ length: L.OPENSSL_sk_num(stack) }, (_, i) => f(L.OPENSSL_sk_value(stack, i))) : [];
  /** The DER of the C object P, by its function I2D. */
  const der = (i2d, p) => { let n; const q = ref((r) => { n = L[i2d](p, r); }), b = mem(q, n); L.CRYPTO_free(q, 0, 0); return b; };

  // Certificates.
  const objText = (o, plain) => { const b = new Uint8Array(256), n = L.OBJ_obj2txt(b, 256, o, plain ? 1 : 0); return N.dec(b.subarray(0, Math.min(n, 255))); };
  const words = (p, n) => Array.from(new BigUint64Array(mem(p, 8 * n).buffer), Number), kindOf = (p) => new Int32Array(mem(p, 4).buffer)[0];
  const asn1 = (p) => mem(L.ASN1_STRING_get0_data(p), L.ASN1_STRING_length(p));
  // A name in a list that the commas separate: one that holds a comma, a quote or a control character goes as a JSON string, so that no name can pass for two.
  const altName = (b, utf8, prefix = '') => {
    const good = (c) => c >= 32 && c !== 127 && (c < 127 || utf8), safe = b.every((c) => good(c) && !`"\\,'`.includes(String.fromCharCode(c)));
    if (safe) return prefix + N.dec(b);
    const o = [...N.enc('"' + prefix)]; for (const c of b) o.push(...c === 92 || c === 34 ? [92, c] : good(c) && c !== 44 ? [c] : N.enc('\\u00' + c.toString(16).padStart(2, '0')));
    return N.dec(Uint8Array.from([...o, 34]));
  };
  const OTHER = () => ({ [C.NID_id_on_SmtpUTF8Mailbox]: 'SmtpUTF8Mailbox', [C.NID_XmppAddr]: 'XmppAddr', [C.NID_SRVName]: 'SRVName', [C.NID_ms_upn]: 'UPN', [C.NID_NAIRealm]: 'NAIRealm' });
  const generalName = (g) => {
    const type = kindOf(g), d = words(g, 2)[1];
    if (type === C.GEN_DNS) return 'DNS:' + altName(asn1(d)); if (type === C.GEN_EMAIL) return 'email:' + altName(asn1(d)); if (type === C.GEN_URI) return 'URI:' + altName(asn1(d));
    if (type === C.GEN_DIRNAME) return 'DirName:' + altName(print((m) => L.X509_NAME_print_ex(m, d, 0, C.XN_FLAG_RFC2253 & ~C.ASN1_STRFLGS_ESC_MSB & ~C.ASN1_STRFLGS_ESC_CTRL)) ?? [], true);
    if (type === C.GEN_IPADD) { const b = asn1(d); return 'IP Address:' + (b.length === 4 ? b.join('.') : b.length === 16 ? Array.from({ length: 8 }, (_, i) => (b[2 * i] << 8 | b[2 * i + 1]).toString(16).toUpperCase()).join(':') : `<invalid length=${b.length}>`); }
    if (type === C.GEN_RID) return 'Registered ID:' + objText(d, true);
    if (type === C.GEN_OTHERNAME) { const [id, value] = words(d, 2), name = OTHER()[L.OBJ_obj2nid(id)], utf8 = name !== 'SRVName'; return 'othername:' + (name && kindOf(value) === (utf8 ? C.V_ASN1_UTF8STRING : C.V_ASN1_IA5STRING) ? altName(asn1(words(value, 2)[1]), utf8, name + ':') : '<unsupported>'); }
    return type === C.GEN_X400 ? 'X400Name:<unsupported>' : 'EdiPartyName:<unsupported>';
  };
  /** The values F gives for the items of the extension NID; undefined without it, null when it is malformed or empty. */
  const extension = (x, nid, free, f) => { if (L.X509_get_ext_by_NID(x, nid, -1) < 0) return; const s = L.X509_get_ext_d2i(x, nid, 0, 0); if (!s) { L.ERR_clear_error(); return null; } try { const r = each(s, f); return r.length ? r : null; } finally { L[free](s); } };
  const MULTI = () => C.ASN1_STRFLGS_ESC_2253 | C.ASN1_STRFLGS_ESC_CTRL | C.ASN1_STRFLGS_UTF8_CONVERT | C.XN_FLAG_SEP_MULTILINE | C.XN_FLAG_FN_SN;
  const nameText = (n) => text((m) => L.X509_NAME_print_ex(m, n, 0, MULTI())), time = (t) => L.ASN1_TIME_check(t) === 1 ? text((m) => L.ASN1_TIME_print(m, t)) : 'Bad time value';
  const date = (t) => { const b = new Int32Array(16); return new Date(L.ASN1_TIME_to_tm(t, b) === 1 ? Date.UTC(b[5] + 1900, b[4], b[3], b[2], b[1], b[0]) : NaN); };
  const nameObject = (n) => {
    const o = Object.create(null), kinds = ['UTF8STRING', 'NUMERICSTRING', 'PRINTABLESTRING', 'T61STRING', 'IA5STRING', 'UTCTIME', 'GENERALIZEDTIME', 'ISO64STRING', 'UNIVERSALSTRING', 'BMPSTRING'].map((k) => C['V_ASN1_' + k]);
    for (let i = 0; i < L.X509_NAME_entry_count(n); i++) {
      const e = L.X509_NAME_get_entry(n, i), id = L.X509_NAME_ENTRY_get_object(e), v = L.X509_NAME_ENTRY_get_data(e), nid = L.OBJ_obj2nid(id); if (!kinds.includes(L.ASN1_STRING_type(v))) continue;
      let len; const p = ref((r) => { len = L.ASN1_STRING_to_UTF8(r, v); }); if (len < 0) { L.ERR_clear_error(); throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to convert X509 name to UTF-8'); }
      const k = nid ? cstr(L.OBJ_nid2sn(nid)) : objText(id, true), s = N.dec(mem(p, len)); L.CRYPTO_free(p, 0, 0); o[k] = k in o ? [o[k], s].flat() : s;
    }
    return o;
  };
  const issued = (x, by) => { const r = L.X509_check_issued(by, x) === 0; L.ERR_clear_error(); return r; };
  class X509Certificate {
    constructor(p, issuer) { if (p) this.p = own(this, 'X509_free', p); this.up = issuer; }
    get [N.privateSymbols.transfer_mode_private_symbol]() { return 2; }
    [N.isolateSymbols.messaging_clone_symbol]() { return { data: this.raw(), deserializeInfo: 'native:x509' }; } [N.isolateSymbols.messaging_deserialize_symbol](d) { this.p = own(this, 'X509_free', up(parseX509(d).p)); }
    get key() { return this.k ??= handle(PUBLIC, ok(L.X509_get_pubkey(this.p))); }
    subject() { return nameText(L.X509_get_subject_name(this.p)); } issuer() { return nameText(L.X509_get_issuer_name(this.p)); }
    subjectAltName(old) { const r = extension(this.p, C.NID_subject_alt_name, 'GENERAL_NAMES_free', generalName); if (r === null && !old) throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to format subject alternative name'); return r === null ? 'DNS:' : r?.join(', '); }
    infoAccess() { return extension(this.p, C.NID_info_access, 'AUTHORITY_INFO_ACCESS_free', (d) => { const [method, where] = words(d, 2); return `${objText(method)} - ${generalName(where)}`; })?.join('\n'); }
    keyUsage() { return extension(this.p, C.NID_ext_key_usage, 'EXTENDED_KEY_USAGE_free', (o) => objText(o, true)) ?? undefined; }
    validFrom() { return time(L.X509_get0_notBefore(this.p)); } validTo() { return time(L.X509_get0_notAfter(this.p)); }
    validFromDate() { return date(L.X509_get0_notBefore(this.p)); } validToDate() { return date(L.X509_get0_notAfter(this.p)); }
    digest(md) { const b = new Uint8Array(64), n = new Uint32Array(1); ok(L.X509_digest(this.p, L[md](), b, n)); return b.subarray(0, n[0]).toHex().toUpperCase().match(/../g).join(':'); }
    fingerprint() { return this.digest('EVP_sha1'); } fingerprint256() { return this.digest('EVP_sha256'); } fingerprint512() { return this.digest('EVP_sha512'); }
    serialNumber() { return using(L.ASN1_INTEGER_to_BN(L.X509_get_serialNumber(this.p), 0), 'BN_free', (n) => { const s = L.BN_bn2hex(n), t = cstr(s); L.CRYPTO_free(s, 0, 0); return t; }); }
    pem() { return text((m) => L.PEM_write_bio_X509(m, this.p)); } raw() { return out(der('i2d_X509', this.p)); }
    publicKey() { return this.key; } getIssuerCert() { return this.up; }
    checkCA() { return L.X509_check_ca(this.p) === 1; } checkIssued(o) { return issued(this.p, o.p); }
    checkPrivateKey(k) { const r = L.X509_check_private_key(this.p, k.p) === 1; L.ERR_clear_error(); return r; } verify(k) { const r = L.X509_verify(this.p, k.p) === 1; L.ERR_clear_error(); return r; }
    match(r, value, what) { L.ERR_clear_error(); if (r === 1) return value; if (r === 0) return; throw r === -2 ? N.fault('ERR_INVALID_ARG_VALUE', `Invalid ${what}`) : N.fault('ERR_CRYPTO_OPERATION_FAILED'); }
    checkHost(name, flags) { let r; const b = N.enc(name), p = ref((q) => { r = L.X509_check_host(this.p, b, b.length, flags, q); }), s = p ? cstr(p) : name; if (p) L.CRYPTO_free(p, 0, 0); return this.match(r, s, 'name'); }
    checkEmail(name, flags) { const b = N.enc(name); return this.match(L.X509_check_email(this.p, b, b.length, flags), name, 'name'); }
    checkIP(ip, flags) { const a = /[\0%]/.test(ip) ? 0 : L.a2i_IPADDRESS(ip); return this.match(a ? using(a, 'ASN1_OCTET_STRING_free', () => { const b = asn1(a); return L.X509_check_ip(this.p, b, b.length, flags); }) : -2, ip, 'IP'); }
    toLegacy() {
      const x = this.p, k = L.X509_get0_pubkey(x), t = k ? this.key.getAsymmetricKeyType() : '', o = { subject: nameObject(L.X509_get_subject_name(x)), issuer: nameObject(L.X509_get_issuer_name(x)), subjectaltname: this.subjectAltName(true), infoAccess: this.infoAccess(), ca: this.checkCA() };
      if (t.startsWith('rsa')) Object.assign(o, { modulus: number(k, 'n').toHex().toUpperCase(), bits: L.EVP_PKEY_get_bits(k), exponent: '0x' + number(k, 'e').toHex().replace(/^0+/, ''), pubkey: write(k, PUBLIC, FORMAT.kKeyFormatDER, TYPE.kKeyEncodingSPKI) });
      else if (t === 'ec') { const g = string(k, 'group'); Object.assign(o, { bits: L.EVP_PKEY_get_bits(k), pubkey: out(octets(k, 'pub')), asn1Curve: g, nistCurve: cstr(L.EC_curve_nid2nist(L.OBJ_sn2nid(g))) }); }
      Object.assign(o, { valid_from: this.validFrom(), valid_to: this.validTo(), fingerprint: this.fingerprint(), fingerprint256: this.fingerprint256(), fingerprint512: this.fingerprint512(), ext_key_usage: this.keyUsage(), serialNumber: this.serialNumber(), raw: this.raw() });
      for (const n of Object.keys(o)) if (o[n] === undefined) delete o[n];
      return o;
    }
  }
  const up = (x) => { L.X509_up_ref(x); return x; }, cert = (x) => new X509Certificate(up(x));
  /** Every certificate in the PEM text B, each the caller's. An empty passphrase keeps OpenSSL from asking the terminal for one. */
  const readCerts = (b) => bio(b, (m) => { const all = []; for (let x; x = L.PEM_read_bio_X509_AUX(m, 0, 0, '');) all.push(x); const e = L.ERR_peek_last_error(); if ((e >>> 23 & 255) === C.ERR_LIB_PEM && (e & 0x7fffff) === C.PEM_R_NO_START_LINE) L.ERR_clear_error(); return all; });
  N.newCert = () => new X509Certificate();
  const parseX509 = (d) => { d = bytes(d); const pem = bio(d, (m) => L.PEM_read_bio_X509_AUX(m, 0, 0, '')); if (pem) return new X509Certificate(pem); const e = fail(), x = bio(d, (m) => L.d2i_X509_bio(m, 0)); if (!x) { L.ERR_clear_error(); throw e; } return new X509Certificate(x); };

  // The certificates that a client trusts: those in Node's source, NODE_EXTRA_CA_CERTS, and what tls.setDefaultCACertificates gives.
  const lists = {}, list = (name, get) => lists[name] ??= get().flatMap((t) => readCerts(typeof t === 'string' ? N.enc(t) : t));
  const file = (f) => { if (!f) return []; const t = N.H.read(f); if (t == null) throw new Error('No such file or directory'); return [t]; };
  const LIST = { bundled: () => K.rootCerts, extra: () => { const f = N.env.NODE_EXTRA_CA_CERTS; try { return file(f); } catch (e) { N.require('internal/process/warning').emitWarning(`Ignoring extra certs from \`${f}\`, load failed: ${e.message}`); return []; } }, system: () => { try { return file(N.env.SSL_CERT_FILE || ['/etc/ssl/certs/ca-certificates.crt', '/etc/pki/tls/certs/ca-bundle.crt', '/etc/ssl/cert.pem'].find((f) => N.sys('access', f, 4) === 0)); } catch { return []; } } };
  const pems = (l) => l.map((x) => text((m) => L.PEM_write_bio_X509(m, x)));
  const newStore = () => {
    const s = L.X509_STORE_new(), o = N.options, all = lists.user ?? [...o['--use-openssl-ca'] ? [] : list('bundled', LIST.bundled), ...o['--use-system-ca'] ? list('system', LIST.system) : [], ...list('extra', LIST.extra)];
    if (!lists.user && o['--use-openssl-ca']) L.X509_STORE_set_default_paths(s);
    for (const x of all) L.X509_STORE_add_cert(s, x);
    return s;
  };
  let roots; const rootStore = () => roots ??= newStore();

  // OpenSSL asks some questions only through C callbacks. These few bytes of machine code answer them: the constants 1 and 0; the protocol and the status in SAID, which JavaScript sets ahead; a list of new sessions; and key log lines written to a BIO.
  let codes;
  const shims = () => {
    if (codes) return codes;
    const map = (n) => N.sys('mmap', 0, n, C.PROT_READ | C.PROT_WRITE, C.MAP_PRIVATE | C.MAP_ANONYMOUS, -1, 0), code = map(4096), data = map(8192), keylog = L.BIO_new(L.BIO_s_mem()), at = {}, all = [];
    const word = (p) => [...new Uint8Array(new BigUint64Array([BigInt(p)]).buffer)], add = (name, b) => { at[name] = code + all.length; all.push(...b); };
    add('one', [0xb8, 1, 0, 0, 0, 0xc3]); add('zero', [0x31, 0xc0, 0xc3]); add('status', [0x8b, 0x06, 0xc3]); // return *(int *)arg
    add('protocol', [0x49, 0x8b, 0x01, 0x48, 0x89, 0x06, 0x41, 0x8a, 0x41, 0x08, 0x88, 0x02, 0x41, 0x8b, 0x41, 0x0c, 0xc3]); // *out = arg->p; *outlen = arg->n; return arg->r
    add('session', [0x48, 0xb8, ...word(data), 0x8b, 0x08, 0x81, 0xe1, 0xff, 1, 0, 0, 0x48, 0x89, 0x74, 0xc8, 0x08, 0xff, 0x00, 0xb8, 1, 0, 0, 0, 0xc3]); // data->at[data->n++ & 511] = session; return 1, which keeps it
    add('keylog', [0x48, 0xbf, ...word(keylog), 0x48, 0xb8, ...word(N.H.call(-1, 'BIO_puts')), 0xff, 0xe0]); // BIO_puts(keylog, line)
    L.memcpy(code, Uint8Array.from(all), all.length); ok(N.sys('mprotect', code, 4096, C.PROT_READ | C.PROT_EXEC) + 1);
    return codes = { ...at, data, protocolAt: data + 4200, statusAt: data + 4232, keylogBio: keylog };
  };
  /** What the shims answer during the next call: the protocol P (its place in the client's list), or R without one; and the status. */
  const say = (p, r, status) => { const { data, protocolAt, statusAt } = shims(), b = new Uint8Array(40 + 256), v = new DataView(b.buffer); v.setBigUint64(0, BigInt(data + 4240), true); v.setUint8(8, p?.length ?? 0); v.setInt32(12, p ? 0 : r, true); v.setInt32(statusAt - protocolAt, status, true); if (p) b.set(p, 40); L.memcpy(protocolAt, b, b.length); };

  class SecureContext {
    init(method, min, max) {
      const V = { TLSv1: C.TLS1_VERSION, TLSv1_1: C.TLS1_1_VERSION, TLSv1_2: C.TLS1_2_VERSION }, bad = (t) => { throw N.fault('ERR_TLS_INVALID_PROTOCOL_METHOD', t); }; let side = '';
      if (method != null) {
        const m = /^(SSLv2|SSLv3|SSLv23|TLS|TLSv1|TLSv1_1|TLSv1_2)(_server|_client)?_method$/.exec(method) ?? bad(`Unknown method: ${method}`); side = m[2] ?? '';
        if (m[1] === 'SSLv2' || m[1] === 'SSLv3') bad(`${m[1]} methods disabled`);
        if (m[1] === 'SSLv23') max = C.TLS1_2_VERSION; else if (m[1] === 'TLS') min = max = 0; else min = max = V[m[1]];
      }
      const c = this.c = own(this, 'SSL_CTX_free', ok(L.SSL_CTX_new(L[`TLS${side}_method`]()), 'SSL_CTX_new')), s = shims();
      L.SSL_CTX_set_options(c, C.SSL_OP_NO_SSLv2 | C.SSL_OP_NO_SSLv3); L.SSL_CTX_ctrl(c, C.SSL_CTRL_CLEAR_MODE, C.SSL_MODE_NO_AUTO_CHAIN, 0);
      L.SSL_CTX_ctrl(c, C.SSL_CTRL_SET_SESS_CACHE_MODE, C.SSL_SESS_CACHE_BOTH | C.SSL_SESS_CACHE_NO_INTERNAL_STORE | C.SSL_SESS_CACHE_NO_AUTO_CLEAR, 0);
      this.setMinProto(min); this.setMaxProto(max || C.TLS1_3_VERSION); this.setTicketKeys(random(48)); this.sid = '';
      L.SSL_CTX_set_verify(c, C.SSL_VERIFY_NONE, s.one); L.SSL_CTX_set_alpn_select_cb(c, s.protocol, s.protocolAt); L.SSL_CTX_sess_set_new_cb(c, s.session);
      L.SSL_CTX_callback_ctrl(c, C.SSL_CTRL_SET_TLSEXT_SERVERNAME_CB, s.zero); L.SSL_CTX_callback_ctrl(c, C.SSL_CTRL_SET_TLSEXT_STATUS_REQ_CB, s.status); L.SSL_CTX_ctrl(c, C.SSL_CTRL_SET_TLSEXT_STATUS_REQ_CB_ARG, 0, s.statusAt);
    }
    ctrl(name, n, p = 0) { return L.SSL_CTX_ctrl(this.c, C['SSL_CTRL_' + name], n, p); }
    setMinProto(v) { this.ctrl('SET_MIN_PROTO_VERSION', v); } setMaxProto(v) { this.ctrl('SET_MAX_PROTO_VERSION', v); } getMinProto() { return this.ctrl('GET_MIN_PROTO_VERSION', 0); } getMaxProto() { return this.ctrl('GET_MAX_PROTO_VERSION', 0); }
    setKey(k, pass) { using(ok(bio(bytes(k), (m) => L.PEM_read_bio_PrivateKey(m, 0, 0, pass ?? '')), 'PEM_read_bio_PrivateKey'), 'EVP_PKEY_free', (p) => ok(L.SSL_CTX_use_PrivateKey(this.c, p), 'SSL_CTX_use_PrivateKey')); }
    /** Takes X as the certificate, sent with those in CHAIN; all are freed here. */
    useCert(x, chain) {
      ok(L.SSL_CTX_use_certificate(this.c, x)); L.SSL_CTX_ctrl(this.c, C.SSL_CTRL_CHAIN, 0, 0); for (const ca of chain) ok(L.SSL_CTX_ctrl(this.c, C.SSL_CTRL_CHAIN_CERT, 1, ca));
      const by = chain.find((ca) => issued(x, ca)); this.cert = der('i2d_X509', x); const from = by ? up(by) : issuerOf(this.c, x); this.from = from ? der('i2d_X509', from) : null; for (const y of [x, from, ...chain]) if (y) L.X509_free(y);
    }
    setCert(d) { L.ERR_clear_error(); const [x, ...chain] = readCerts(bytes(d)); if (!x || L.ERR_peek_error()) throw fail('SSL_CTX_use_certificate_chain'); this.useCert(x, chain); }
    getCertificate() { return this.cert ? out(this.cert.slice()) : null; } getIssuer() { return this.from ? out(this.from.slice()) : null; }
    /** This context's own store: the roots are copied at its first change. */
    store() { let s = L.SSL_CTX_get_cert_store(this.c); if (s === roots) L.SSL_CTX_set_cert_store(this.c, s = newStore()); return s; }
    trust(x) { ok(L.X509_STORE_add_cert(this.store(), x)); ok(L.SSL_CTX_add_client_CA(this.c, x)); L.X509_free(x); }
    addCACert(d) { this.ownCA = true; for (const x of readCerts(bytes(d))) this.trust(x); L.ERR_clear_error(); } useOwnCA() { this.ownCA = true; }
    addRootCerts() { const s = rootStore(); L.X509_STORE_up_ref(s); L.SSL_CTX_set_cert_store(this.c, s); }
    addCRL(d) { const p = bio(bytes(d), (m) => L.PEM_read_bio_X509_CRL(m, 0, 0, '')); L.ERR_clear_error(); if (!p) throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to parse CRL'); using(p, 'X509_CRL_free', () => ok(L.X509_STORE_add_crl(this.store(), p))); L.X509_STORE_set_flags(this.store(), C.X509_V_FLAG_CRL_CHECK | C.X509_V_FLAG_CRL_CHECK_ALL); this.ownCRL = true; }
    setAllowPartialTrustChain() { L.X509_STORE_set_flags(this.store(), C.X509_V_FLAG_PARTIAL_CHAIN); }
    setCipherSuites(s) { ok(L.SSL_CTX_set_ciphersuites(this.c, s), 'Failed to set ciphers'); } setCiphers(s) { if (L.SSL_CTX_set_cipher_list(this.c, s) !== 1) { const e = fail('Failed to set ciphers'); if (s) throw e; } }
    setSigalgs(s) { ok(this.ctrl('SET_SIGALGS_LIST', 0, s)); } setECDHCurve(s) { if (s !== 'auto' && this.ctrl('SET_GROUPS_LIST', 0, s) !== 1) { L.ERR_clear_error(); throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Failed to set ECDH curve'); } }
    setDHParam(d) {
      if (d === true) { this.ctrl('SET_DH_AUTO', 1); return; }
      const dh = bio(bytes(d), (m) => L.PEM_read_bio_DHparams(m, 0, 0, '')); if (!dh) { L.ERR_clear_error(); return; }
      return using(dh, 'DH_free', () => { const n = L.DH_bits(dh); if (n < 1024) throw N.fault('ERR_INVALID_ARG_VALUE', 'DH parameter is less than 1024 bits'); if (this.ctrl('SET_TMP_DH', 0, dh) !== 1) { L.ERR_clear_error(); throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'Error setting temp DH parameter'); } return n < 2048 ? 'DH parameter is less than 2048 bits' : undefined; });
    }
    setOptions(n) { L.SSL_CTX_set_options(this.c, n); } setSessionTimeout(n) { L.SSL_CTX_set_timeout(this.c, n); }
    setSessionIdContext(s) { const b = N.enc(s); if (L.SSL_CTX_set_session_id_context(this.c, b, b.length) !== 1) throw new TypeError(text((m) => { L.ERR_print_errors(m); return 1; })); this.sid = s; }
    /** Node gives 48 bytes: a name, and 16 each for the MAC and the cipher, which OpenSSL wants as 32 each. */
    setTicketKeys(k) { this.keys = N.u8(k).slice(); const wide = (a) => { const o = new Uint8Array(32); ok(L.EVP_Digest(this.keys.subarray(a, a + 16), 16, o, 0, L.EVP_sha256(), 0)); return o; }; ok(this.ctrl('SET_TLSEXT_TICKET_KEYS', 80, N.join([this.keys.subarray(0, 16), wide(16), wide(32)]))); return true; }
    getTicketKeys() { return out(this.keys.slice()); }
    loadPKCS12(d, pass) {
      const p12 = bio(bytes(d), (m) => L.d2i_PKCS12_bio(m, 0)), no = () => { const e = fail('Unknown error'); return /unsupported/.test(e.message) ? N.fault('ERR_CRYPTO_UNSUPPORTED_OPERATION', 'Unsupported PKCS12 PFX data') : new Error(e.reason ?? e.message); }; if (!p12) throw no();
      const k = new BigUint64Array(1), x = new BigUint64Array(1), cas = new BigUint64Array(1); if (using(p12, 'PKCS12_free', () => L.PKCS12_parse(p12, pass ? N.dec(bytes(pass)) : '', k, x, cas)) !== 1) throw no();
      const [key, c, stack] = [k, x, cas].map((v) => Number(v[0])), chain = each(stack, up); if (!key || !c) throw N.fault('ERR_CRYPTO_OPERATION_FAILED', `Unable to load ${key ? 'certificate' : 'private key'} from PFX data`);
      this.useCert(c, chain.map(up)); using(key, 'EVP_PKEY_free', () => ok(L.SSL_CTX_use_PrivateKey(this.c, key))); for (const ca of chain) this.trust(ca); if (stack) L.OPENSSL_sk_free(stack);
    }
    close() { drop(this, 'SSL_CTX_free', this.c); this.c = 0; }
  }
  const issuerOf = (ctx, x) => using(L.X509_STORE_CTX_new(), 'X509_STORE_CTX_free', (s) => { const p = L.X509_STORE_CTX_init(s, L.SSL_CTX_get_cert_store(ctx), 0, 0) === 1 && ref((q) => L.X509_STORE_CTX_get1_issuer(q, s, x)); L.ERR_clear_error(); return p || 0; });

  /** What a server must know of the ClientHello in B before OpenSSL reads it: undefined until all of it is there, null when B starts with something else. */
  const clientHello = (b) => {
    const parts = []; let n = 0, o = 0;
    while (n < 4 || n < 4 + (parts.whole ??= N.join(parts), parts.whole[1] << 16 | parts.whole[2] << 8 | parts.whole[3])) {
      if (b.length < o + 5) return b.length > o && b[o] !== 22 ? null : undefined; const len = b[o + 3] << 8 | b[o + 4]; if (b[o] !== 22 || b[o + 1] !== 3 || !len || len > 16640) return null;
      if (b.length < o + 5 + len) return; parts.push(b.subarray(o + 5, o + 5 + len)); parts.whole = undefined; o += 5 + len; n += len; if (parts[0][0] !== 1 || n > 1 << 18) return null;
    }
    const h = N.join(parts), end = 4 + (h[1] << 16 | h[2] << 8 | h[3]), hello = { servername: '', sessionId: h.slice(39, 39 + h[38]), tlsTicket: false }, two = (i) => h[i] << 8 | h[i + 1]; let i = 39 + h[38]; i += 2 + two(i); i += 1 + h[i]; i += 2;
    for (; i + 4 <= end; i += 4 + two(i + 2)) {
      const t = two(i), v = h.subarray(i + 4, i + 4 + two(i + 2));
      if (t === C.TLSEXT_TYPE_server_name && v.length > 5) hello.servername = String.fromCharCode(...v.subarray(5, 5 + (v[3] << 8 | v[4]))); else if (t === C.TLSEXT_TYPE_session_ticket) hello.tlsTicket = v.length > 0; else if (t === C.TLSEXT_TYPE_application_layer_protocol_negotiation) hello.alpn = v.slice(2); else if (t === C.TLSEXT_TYPE_status_request) hello.ocsp = v[0] === 1;
    }
    return hello;
  };
  const protocols = (b) => { const all = []; for (let i = 0; i < b.length; i += 1 + b[i]) all.push(b.subarray(i + 1, i + 1 + b[i])); return all; };

  const RB = new Uint8Array(65536), WANT = [2, 3]; // SSL_ERROR_WANT_READ, SSL_ERROR_WANT_WRITE
  // The encrypted stream over the stream handle `parent`, whose bytes come to `tap`. A server reads the ClientHello before OpenSSL does (hello), since what depends on it is JavaScript's to decide, perhaps later: the session, the certificate for the name, the protocol.
  class TLSWrap extends N.StreamBase {
    constructor(parent, sc, server, held) {
      super(); if (!sc) return; const s = shims(); Object.assign(this, { under: parent, sc, server, held, protos: null, depth: 0, steps: [], hello: server ? undefined : {} });
      const ssl = this.ssl = own(this, 'SSL_free', ok(L.SSL_new(sc.c))); this.in = L.BIO_new(L.BIO_s_mem()); this.enc = L.BIO_new(L.BIO_s_mem()); L.SSL_set_bio(ssl, this.in, this.enc);
      for (const b of [this.in, this.enc]) L.BIO_ctrl(b, C.BIO_C_SET_BUF_MEM_EOF_RETURN, -1, 0);
      this.ctrl('MODE', C.SSL_MODE_RELEASE_BUFFERS | C.SSL_MODE_AUTO_RETRY | C.SSL_MODE_ACCEPT_MOVING_WRITE_BUFFER); L.SSL_set_verify(ssl, C.SSL_VERIFY_NONE, s.one); L[server ? 'SSL_set_accept_state' : 'SSL_set_connect_state'](ssl);
      parent.tap = (n, b) => this.got(n, b);
    }
    get fd() { return this.under.fd; } get writeQueueSize() { return this.ssl ? L.BIO_ctrl(this.enc, C.BIO_CTRL_PENDING, 0, 0) : 0; } getAsyncId() { return this.under.getAsyncId?.() ?? 0; } isClosing() { return false; }
    ctrl(name, n = 0, p = 0) { return L.SSL_ctrl(this.ssl, C['SSL_CTRL_' + name], n, p); }
    readStart() { return this.eof ? 0 : this.under.readStart(); } readStop() { return this.under.readStop(); }
    /** The result of F, a call into libssl, once what its callbacks left is dealt with; an error is then this.why. */
    run(f) {
      const { data, keylogBio } = shims(); L.ERR_clear_error(); say(this.proto, this.server && this.offers ? 2 : 3, this.server ? this.ocsp ? 0 : 3 : 1);
      const r = f(this.ssl), e = r > 0 ? 0 : L.SSL_get_error(this.ssl, r); this.why = e === 0 || WANT.includes(e) ? null : e === 6 ? 'end' : this.error(); L.ERR_clear_error();
      const n = kindOf(data), fresh = n ? words(data + 8, Math.min(n, 512)) : []; if (n) L.memcpy(data, new Uint32Array(1), 4);
      const lines = L.BIO_ctrl(keylogBio, C.BIO_CTRL_PENDING, 0, 0); if (lines) { const b = new Uint8Array(lines); L.BIO_read(keylogBio, b, lines); if (this.keylog) for (const l of N.dec(b).match(/(CLIENT|SERVER|EXPORTER|EARLY)_[^]*?(?=CLIENT_|SERVER_|EXPORTER_|EARLY_|$)/g) ?? []) this.onkeylog(out(N.enc(l.trimEnd() + '\n'))); }
      for (const p of fresh) {
        const d = der('i2d_SSL_SESSION', p), k = new Uint32Array(1), id = L.SSL_SESSION_get_id(p, k), name = mem(id, k[0]);
        if (this.sessions && this.ssl && d.length <= 10240) { if (this.server) this.waiting = true; this.announced = p; this.onnewsession(out(name), out(d)); this.announced = undefined; } L.SSL_SESSION_free(p);
      }
      return r;
    }
    /** The error on OpenSSL's queue, as Node's TLS words it: the last line, with the first one's reason. */
    error() {
      const NEW = 'tlsv1 alert no application protocol', e = L.ERR_peek_error(), reason = cstr(L.ERR_reason_error_string(e)) ?? ((e & 0x7fffff) === 1120 ? NEW : undefined), library = cstr(L.ERR_lib_error_string(e)), all = text((m) => { L.ERR_print_errors(m); return 1; }).trimEnd().split('\n');
      const err = new Error((all.at(-1) || 'socket hang up').replace('reason(1120)', NEW) + '\n'); if (library) err.library = library; if (reason) { err.reason = reason; err.code = 'ERR_SSL_' + reason.replaceAll(' ', '_').toUpperCase(); } return err;
    }
    got(n, b) {
      if (this.eof) return;
      if (n < 0) { this.clear(); if (this.eof) return; if (n === C.UV__EOF) this.eof = true; this.give(n); return; }
      if (!this.ssl) return; b = b.subarray(0, n);
      if (this.hello === undefined) { this.first = this.first ? N.join([this.first, b]) : b.slice(); const h = clientHello(this.first); if (h === undefined) return; this.hello = h ?? {}; this.greet(); return; }
      if (this.steps.length) { this.first = N.join([this.first, b]); return; }
      L.BIO_write(this.in, b, n); this.cycle();
    }
    receive(b) { this.got(b.byteLength, N.u8(b)); }
    // The server's questions about the hello, one after the other; each goes on with next().
    greet() {
      const h = this.hello, name = h.servername ?? '', owner = this[N.isolateSymbols.owner_symbol]; this.name = name; if (name && owner) owner.servername = name;
      // A session belongs to the name it was made for. Without a context that sets servers apart, one that asks for certificates resumes none.
      if (this.sc.sid) { const id = new Uint8Array(32), b = N.enc(this.sc.sid + '\0' + name); ok(L.EVP_Digest(b, b.length, id, 0, L.EVP_sha256(), 0)); ok(L.SSL_set_session_id_context(this.ssl, id, 32)); } else if (L.SSL_get_verify_mode(this.ssl) & C.SSL_VERIFY_PEER) { L.SSL_set_options(this.ssl, C.SSL_OP_NO_TICKET); this.fresh = true; }
      const known = h.sessionId !== undefined, s = this.steps;
      if (known && this.sessions) s.push(() => this.onclienthello({ sessionId: out(h.sessionId), servername: name, tlsTicket: h.tlsTicket }));
      if (known && this.asks) s.push(() => this.oncertcb({ servername: name, OCSPRequest: !!h.ocsp }));
      s.push(() => {
        if (h.alpn) {
          const theirs = protocols(h.alpn); this.offers = true;
          if (this.asksProtocol) { const at = this.ALPNCallback(out(h.alpn)); if (at !== undefined) this.proto = h.alpn.slice(at + 1, at + 1 + h.alpn[at]); if (!this.ssl) return; }
          else if (this.protos?.length) this.proto = protocols(this.protos).find((p) => theirs.some((q) => N.dec(p) === N.dec(q))); else this.offers = false;
        }
        if (this.ocsp) { this.ctrl('SET_TLSEXT_STATUS_REQ_OCSP_RESP', this.ocsp.length, cmem(this.ocsp)); }
        this.next();
      });
      s[0]();
    }
    next() { if (!this.ssl || !this.steps.length) return; this.steps.shift(); if (this.steps.length) { this.steps[0](); return; } const b = this.first; this.first = null; for (let i = 0; i < b.length; i += 65536) { const p = b.subarray(i, i + 65536); L.BIO_write(this.in, p, p.length); } this.cycle(); }
    loadSession(b) { if (this.fresh || !b?.byteLength) return; const d = bytes(b), p = L.d2i_SSL_SESSION(0, [d], d.length); L.ERR_clear_error(); if (p) { L.SSL_CTX_add_session(this.sc.c, p); this.loaded = p; } } endParser() { this.next(); }
    certCbDone() { const sc = this.sni_context; if (sc instanceof SecureContext) { if (!this.use(sc)) throw fail('CertCbDone'); } else if (sc && typeof sc === 'object') { this.onerror(new TypeError('Invalid SNI context')); return; } this.next(); }
    /** Takes the certificate, the trusted authorities and the revocation lists of the context SC. */
    use(sc, must) {
      const x = L.SSL_CTX_get0_certificate(sc.c); if (!x && !sc.ownCA && !sc.ownCRL) return !must;
      if (x) { const chain = ref((p) => L.SSL_CTX_ctrl(sc.c, C.SSL_CTRL_GET_CHAIN_CERTS, 0, p)); if (L.SSL_use_certificate(this.ssl, x) !== 1 || L.SSL_use_PrivateKey(this.ssl, L.SSL_CTX_get0_privatekey(sc.c)) !== 1 || chain && this.ctrl('CHAIN', 1, chain) !== 1) return false; }
      const cas = L.SSL_CTX_get_client_CA_list(sc.c); if (cas) L.SSL_set_client_CA_list(this.ssl, L.SSL_dup_CA_list(cas)); const theirs = L.SSL_CTX_get_cert_store(sc.c); if (x || sc.ownCA) return this.ctrl('SET_VERIFY_CERT_STORE', 1, theirs) === 1;
      const s = L.X509_STORE_new(), mine = L.SSL_CTX_get_cert_store(this.sc.c); // only revocation lists: they join the authorities this server has
      for (const [from, certs] of [[mine, true], [theirs, false]]) each(L.X509_STORE_get0_objects(from), (o) => { const c = L.X509_OBJECT_get0_X509(o), crl = L.X509_OBJECT_get0_X509_CRL(o); if (c && certs) L.X509_STORE_add_cert(s, c); if (crl) L.X509_STORE_add_crl(s, crl); });
      L.X509_STORE_set_flags(s, C.X509_V_FLAG_CRL_CHECK | C.X509_V_FLAG_CRL_CHECK_ALL); return this.ctrl('SET_VERIFY_CERT_STORE', 0, s) === 1;
    }
    setKeyCert(sc) { if (this.server && !this.use(sc, true)) throw fail('SetKeyCert'); }
    start() { this.started = true; this.cycle(); }
    cycle() { if (++this.depth > 1) return; for (; this.depth > 0; this.depth--) { this.push(); this.clear(); this.push(); this.flush(); } }
    busy() { return !this.ssl || !this.hello || this.steps.length > 0; }
    /** The handshake as far as it goes; whether it is over. */
    shake() {
      if (this.done) return true; if (this.busy() || this.broken || !this.server && !this.started) return false;
      if (!this.begun) { this.begun = true; this.onhandshakestart?.(N.now()); if (!this.ssl) return false; }
      const r = this.run((s) => L.SSL_do_handshake(s)); if (!this.ssl) return false;
      if (this.why) { this.broken = true; if (this.why === 'end') { this.why = null; this.end(); return false; } const e = this.why; this.flush(); this.onerror(e); return false; }
      if (r !== 1) return false;
      this.done = true; if (this.loaded) { L.SSL_CTX_remove_session(this.sc.c, this.loaded); L.SSL_SESSION_free(this.loaded); this.loaded = 0; }
      if (this.server && (this.getServername() || '') !== this.name) { this.broken = true; this.done = false; this.onerror(new Error('The server name changed during the handshake')); return false; }
      if (this.wantsStatus && !this.isSessionReused()) { let n; const p = ref((q) => { n = this.ctrl('GET_TLSEXT_STATUS_REQ_OCSP_RESP', 0, q); }); this.onocspresponse(p && n > 0 ? out(mem(p, n)) : null); }
      if (this.ssl) this.onhandshakedone(); return !!this.ssl;
    }
    end() { if (!this.eof) { this.eof = true; this.give(C.UV__EOF); } }
    /** Gives what OpenSSL has decrypted. */
    clear() {
      if (!this.shake()) return;
      while (!this.eof && !this.broken && this.ssl) {
        const n = this.run((s) => L.SSL_read(s, RB, RB.length)); if (!this.ssl) return;
        if (n > 0) { this.give(n, RB); continue; }
        if (this.why === 'end') this.end(); else if (this.why) { const e = this.why; this.broken = true; this.flush(); this.onerror(e); } return;
      }
    }
    /** Encrypts what waits to be written; an error, if that fails. */
    push() {
      const b = this.pending; if (!b || !this.done) return; this.pending = null;
      if (this.run((s) => L.SSL_write(s, b, b.length)) !== b.length) { const e = this.why; this.finish(-C.EPROTO, e?.message); return -C.EPROTO; }
    }
    finish(status, why) { const r = this.req; if (r) { this.req = null; r.oncomplete(status, this, why); } }
    /** Sends what OpenSSL has encrypted, one write at a time; the request is done when nothing is left. */
    flush() {
      if (this.busy() && !this.broken || !this.ssl || this.writing || this.waiting || this.held) return;
      const n = L.BIO_ctrl(this.enc, C.BIO_CTRL_PENDING, 0, 0); if (!n) { if (this.req && !this.pending && this.done) N.later(() => { if (!this.pending && !this.writing) this.finish(0); }); if (this.ending) this.half(); return; }
      const b = new Uint8Array(n), failed = (e) => { this.writing = false; if (this.ending) this.half(); else if (!this.shut) this.finish(e); }, after = (status) => { this.writing = false; if (!this.ssl) return; if (status < 0) return failed(status); this.push(); this.flush(); }; L.BIO_read(this.enc, b, n);
      this.writing = true; const r = this.under.writeBytes({ oncomplete: after }, b), later = N.streamState[3]; if (r < 0) failed(r); else { if (this.ending && !this.pending) this.half(); if (!later) N.later(() => after(0)); }
    }
    writeBytes(req, b) {
      const s = N.streamState; let r = 0; if (!this.ssl) r = -C.EPROTO;
      else { this.started = true; this.bytesWritten += b.length; this.req = req; if (b.length) this.pending = b; if (!b.length || !this.done) this.clear(); if (this.ssl && this.broken) { this.req = this.pending = null; r = -C.EPROTO; } else if (this.push()) r = 0; else this.flush(); }
      s[2] = b.length; s[3] = 1; return r;
    }
    /** Ends the stream once all that is encrypted has gone out. */
    shutdown(req) { this.shut = true; if (!this.ssl || !this.done || this.broken) return this.under.shutdown(req); this.run((s) => L.SSL_shutdown(s)); this.ending = req; this.flush(); return 0; }
    half() { const req = this.ending, r = this.under.shutdown(req); this.ending = null; if (r) N.later(() => req.oncomplete(r)); }
    writesIssuedByPrevListenerDone() { this.held = false; this.flush(); } newSessionDone() { this.waiting = false; this.cycle(); }
    destroySSL() {
      if (!this.ssl) return; const s = this.ssl; if (this.loaded) { L.SSL_CTX_remove_session(this.sc.c, this.loaded); L.SSL_SESSION_free(this.loaded); }
      this.finish(-C.ECANCELED, 'Canceled because of SSL destruction'); if (this.ending) this.half(); this.ssl = 0; this.under.tap = null; drop(this, 'SSL_free', s);
    }
    setVerifyMode(ask, reject) { L.SSL_set_verify(this.ssl, this.server && ask ? C.SSL_VERIFY_PEER | (reject ? C.SSL_VERIFY_FAIL_IF_NO_PEER_CERT : 0) : C.SSL_VERIFY_NONE, shims().one); }
    enableSessionCallbacks() { this.sessions = true; } enableCertCb() { this.asks = true; } enableALPNCb() { this.asksProtocol = true; } enableKeylogCallback() { this.keylog = true; L.SSL_CTX_set_keylog_callback(L.SSL_get_SSL_CTX(this.ssl), shims().keylog); }
    enableTrace() { L.SSL_set_msg_callback(this.ssl, N.H.call(-1, 'SSL_trace')); this.ctrl('SET_MSG_CALLBACK_ARG', 0, L.BIO_new_fd(2, 0)); }
    enablePskCallback() { throw N.fault('ERR_FEATURE_UNAVAILABLE_ON_PLATFORM', 'TLS with pre-shared keys is not available in Quench'); }
    getServername() { return this.server && !this.done && this.name || (this.ssl && cstr(L.SSL_get_servername(this.ssl, 0))) || false; } setServername(s) { this.ctrl('SET_TLSEXT_HOSTNAME', 0, s); }
    setALPNProtocols(b) { b = N.u8(b).slice(); if (this.server) this.protos = b; else L.SSL_set_alpn_protos(this.ssl, b, b.length); } getALPNNegotiatedProtocol() { const n = new Uint32Array(1), p = ref((q) => L.SSL_get0_alpn_selected(this.ssl, q, n)); return n[0] ? N.dec(mem(p, n[0])) : false; }
    requestOCSP() { this.wantsStatus = true; this.ctrl('SET_TLSEXT_STATUS_REQ_TYPE', C.TLSEXT_STATUSTYPE_ocsp); } setOCSPResponse(b) { this.ocsp = bytes(b).slice(); }
    peers() { const own = this.server ? L.SSL_get1_peer_certificate(this.ssl) : 0, all = each(L.SSL_get_peer_cert_chain(this.ssl), up).map((x) => new X509Certificate(x)); if (own) all.unshift(new X509Certificate(own)); return all; }
    getPeerX509Certificate() { return this.peers().reduceRight((up, x) => { x.up = up; return x; }, undefined); }
    getPeerCertificate(all) {
      const [x, ...rest] = this.peers(); if (!x) return; const o = x.toLegacy(); if (!all) return o; let at = o, c = x;
      for (;;) { let i = rest.findIndex((y) => c.checkIssued(y)), y = i >= 0 && rest.splice(i, 1)[0]; if (!y) { if (c.checkIssued(c)) break; const p = issuerOf(L.SSL_get_SSL_CTX(this.ssl), c.p); if (!p) break; y = new X509Certificate(p); } at = at.issuerCertificate = y.toLegacy(); c = y; }
      if (c.checkIssued(c)) at.issuerCertificate = at; return o;
    }
    getX509Certificate() { const x = L.SSL_get_certificate(this.ssl); return x ? cert(x) : undefined; } getCertificate() { return this.getX509Certificate()?.toLegacy(); }
    finished(which) { const b = new Uint8Array(64), n = L[which](this.ssl, b, 64); return n ? out(b.slice(0, n)) : undefined; } getFinished() { return this.finished('SSL_get_finished'); } getPeerFinished() { return this.finished('SSL_get_peer_finished'); }
    session() { return this.announced ?? L.SSL_get_session(this.ssl); } // the one being announced: libssl may have taken more since
    getSession() { const s = this.session(); return s ? out(der('i2d_SSL_SESSION', s)) : undefined; } setSession(b) { const d = bytes(b), p = L.d2i_SSL_SESSION(0, [d], d.length); L.ERR_clear_error(); if (p) using(p, 'SSL_SESSION_free', () => { if (L.SSL_set_session(this.ssl, p) !== 1) throw new Error('SSL_set_session error'); }); }
    isSessionReused() { return L.SSL_session_reused(this.ssl) === 1; }
    getTLSTicket() { const s = this.session(); if (!s) return; const n = new BigUint64Array(1), p = ref((q) => L.SSL_SESSION_get0_ticket(s, q, n)); return p ? out(mem(p, Number(n[0]))) : undefined; }
    getCipher() { const c = L.SSL_get_current_cipher(this.ssl); return c ? { name: cstr(L.SSL_CIPHER_get_name(c)), standardName: cstr(L.SSL_CIPHER_standard_name(c)), version: cstr(L.SSL_CIPHER_get_version(c)) } : undefined; } getProtocol() { return cstr(L.SSL_get_version(this.ssl)); }
    getEphemeralKeyInfo() {
      if (this.server) return null; const p = ref((q) => this.ctrl('GET_PEER_TMP_KEY', 0, q)); if (!p) return {};
      return using(p, 'EVP_PKEY_free', () => { const id = L.EVP_PKEY_get_id(p), size = L.EVP_PKEY_get_bits(p); return id === C.EVP_PKEY_DH ? { type: 'DH', size } : { type: 'ECDH', name: id === C.EVP_PKEY_EC ? string(p, 'group') : cstr(L.OBJ_nid2sn(id)), size }; });
    }
    getSharedSigalgs() {
      const NAME = { [C.EVP_PKEY_RSA]: 'RSA', [C.EVP_PKEY_RSA_PSS]: 'RSA-PSS', [C.EVP_PKEY_DSA]: 'DSA', [C.EVP_PKEY_EC]: 'ECDSA', [C.NID_ED25519]: 'Ed25519', [C.NID_ED448]: 'Ed448' }, s = new Int32Array(1), h = new Int32Array(1);
      return Array.from({ length: L.SSL_get_shared_sigalgs(this.ssl, 0, 0, 0, 0, 0, 0) }, (_, i) => { L.SSL_get_shared_sigalgs(this.ssl, i, s, h, 0, 0, 0); return `${NAME[s[0]] ?? cstr(L.OBJ_nid2sn(s[0])) ?? 'UNDEF'}+${cstr(L.OBJ_nid2sn(h[0])) ?? 'UNDEF'}`; });
    }
    exportKeyingMaterial(n, label, context) { const b = new Uint8Array(n), l = N.enc(label), c = context && bytes(context); ok(L.SSL_export_keying_material(this.ssl, b, n, l, l.length, c ?? 0, c?.length ?? 0, c ? 1 : 0), 'SSL_export_keying_material'); return out(b); }
    setMaxSendFragment(n) { return this.ctrl('SET_MAX_SEND_FRAGMENT', n); }
    renegotiate() { L.ERR_clear_error(); if (L.SSL_renegotiate(this.ssl) !== 1) throw fail(); this.done = false; }
    /** Why the peer's certificate is not to be trusted. A key that Node blocks counts as revoked, whoever signed for it. */
    verifyError() {
      const x = L.SSL_get1_peer_certificate(this.ssl); let e;
      if (x) {
        L.X509_free(x); e = L.SSL_get_verify_result(this.ssl); const hash = (y) => { const b = new Uint8Array(32), d = der('i2d_X509_PUBKEY', L.X509_get_X509_PUBKEY(y)); ok(L.EVP_Digest(d, d.length, b, 0, L.EVP_sha256(), 0)); return b.toHex(); };
        if ([L.SSL_get0_verified_chain(this.ssl), L.SSL_get_peer_cert_chain(this.ssl)].some((l) => each(l, hash).some((h) => K.blockedKeys.includes(h) || blocked.has(h)))) e = C.X509_V_ERR_CERT_REVOKED;
      } else e = L.SSL_SESSION_get_protocol_version(L.SSL_get_session(this.ssl)) === C.TLS1_3_VERSION && this.isSessionReused() ? C.X509_V_OK : C.X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT;
      return e === C.X509_V_OK ? null : Object.assign(new Error(cstr(L.X509_verify_cert_error_string(e))), { code: K.verifyErrors[e] ?? 'UNSPECIFIED' });
    }
  }
  const blocked = new Set();
  return {
    crypto: {
      SecureContext, parseX509, startLoadingCertificatesOffThread() {}, getBundledRootCertificates: () => K.rootCerts.map((t) => t.trimStart()), getExtraCACertificates: () => pems(list('extra', LIST.extra)), getSystemCACertificates: () => pems(list('system', LIST.system)), getUserRootCertificates: () => pems(lists.user),
      resetRootCertStore(a) { const all = a.flatMap((t) => { const l = readCerts(typeof t === 'string' ? N.enc(t) : bytes(t)); if (L.ERR_peek_error()) throw fail(); return l; }), seen = new Set(); if (a.length && !all.length) throw N.fault('ERR_CRYPTO_OPERATION_FAILED', 'No valid certificates found in the provided array'); lists.user = all.filter((x) => { const h = der('i2d_X509', x).toHex(); return !seen.has(h) && seen.add(h); }); if (roots) L.X509_STORE_free(roots); roots = undefined; },
      getSSLCiphers: () => using(L.SSL_CTX_new(L.TLS_method()), 'SSL_CTX_free', (c) => [...each(L.SSL_CTX_get_ciphers(c), (x) => cstr(L.SSL_CIPHER_get_name(x))), 'TLS_AES_128_CCM_8_SHA256', 'TLS_AES_128_CCM_SHA256']), // the last two are off by default
      addBlockedSPKIForTesting(h) { h = bytes(h); if (h.length !== 32) throw N.fault('ERR_OUT_OF_RANGE', 'SPKI hash must be 32 bytes'); blocked.add(h.toHex()); }, clearBlockedSPKIsForTesting() { blocked.clear(); },
    },
    tls_wrap: { TLSWrap, HAVE_SSL_TRACE: 1, wrap: (...a) => new TLSWrap(...a) },
  };
};
const shared = (N) => N.tls ??= make(N);
export default { crypto: (N) => shared(N).crypto, tls_wrap: (N) => { N.binding('crypto'); return N.tls.tls_wrap; } };
