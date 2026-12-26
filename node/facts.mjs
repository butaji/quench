// The names, numbers and texts Node takes from C and C++, each read where it is defined: Node's sources, its libraries' headers, the system's headers.
// read(file): the text of a file, under Node's tree or absolute; undefined when there is none. arch: the machine, as in /usr/include/ARCH-linux-gnu.
// used: the text of the bindings. The constants they name are the ones worked out here, once; the headers are then let go.
const known = (pairs) => Object.fromEntries(pairs.filter(([, v]) => v !== undefined));
// Made out here, because a function keeps the whole scope it is made in: in there it would keep the headers.
const lookup = (table) => ({ constant: (n) => table[n], pick: (names) => known(names.map((n) => [n, table[n]])) });
export default (read, arch, used, sdk) => {
  const defs = new Map(), clean = (t) => t.replace(/\\\r?\n/g, ' ').replace(/\/\*[^]*?\*\//g, ' ').replace(/(^|[^:"])\/\/.*$/gm, '$1'), src = (f) => clean(read('src/' + f));
  /** Takes in the macros, enums and constants of the text T. In one text the last definition of a name stands (the #else), of two texts the first. */
  const take = (t) => {
    const own = new Set(), set = (name, args, body) => { if (own.has(name) ? body : !defs.has(name)) { own.add(name); defs.set(name, { args, body }); } };
    for (const [, name, args, body] of t.matchAll(/^[ \t]*#[ \t]*define[ \t]+(\w+)(\([\w, ]*\))?[ \t]*(.*)$/gm)) set(name, args?.slice(1, -1).split(/, */), body.trim());
    for (const [, all] of t.matchAll(/\benum\b[^{;()]*\{([^}]*)\}/g)) { let last = '-1'; for (const item of all.replace(/^[ \t]*#.*$/gm, '').split(',')) { const m = /^\s*(\w+)\s*(?:=([^]*))?$/.exec(item); if (m) { set(m[1], undefined, m[2]?.trim() ?? last + '+1'); last = m[1]; } } }
    for (const [, name, body] of t.matchAll(/\bconst(?:expr)?\s+\w+\s+(\w+)\s*=([^;]*);/g)) set(name, undefined, body.trim());
  };
  const texts = (s) => [...s.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((m) => m[1]).join('');
  /** The constant expression E as a BigInt or a text; throws when it is not one. */
  const value = (e) => {
    if (e.includes('"')) return texts(e.replace(/\b[A-Z_]\w*\b(?=(?:[^"]*"[^"]*")*[^"]*$)/g, (id) => `"${value(id)}"`));
    const call = /\b([A-Za-z_]\w*)\s*\(([^()]*)\)/.exec(e), f = call && defs.get(call[1]);
    if (f?.args) return value(e.replace(call[0], () => '(' + f.args.reduce((b, p, i) => b.replace(new RegExp(`\\b${p}\\b`, 'g'), `(${call[2].split(',')[i]})`), f.body) + ')'));
    const js = e.replace(/\w+::/g, '').replace(/'(.)'/g, (_, c) => String(c.charCodeAt())).replace(/\(\s*(?:unsigned|signed|u?int\d*_t|int|long|\s)+\)/g, '').replace(/\b(0[xX][\da-fA-F]+|\d+)[uUlL]*\b|\b[A-Za-z_]\w*\b/g, (w, n) => n ? BigInt(/^0\d/.test(n) ? '0o' + n : n) + 'n' : w === 'true' ? '1n' : w === 'false' ? '0n' : ((v) => typeof v === 'string' ? JSON.stringify(v) : `(${v}n)`)(value(defs.get(w).body)));
    return Function(`return ${js}`)();
  };
  const attempt = (e) => { try { const v = value(e); return typeof v === 'bigint' ? Number(v) : v; } catch { return undefined; } }, constant = (n) => defs.has(n) ? attempt(defs.get(n).body) : undefined;
  const pick = (names) => known(names.map((n) => [n, constant(n)]));
  const args = (s) => [...s.matchAll(/((?:"(?:[^"\\]|\\.)*"\s*)+)|[^,"\s][^,"]*/g)].map((a) => a[1] ? texts(a[1]) : a[0].trim());
  /** The rows of the X-macro NAME: V(A, B...) gives [A, B...]. */
  const rows = (name) => [...(defs.get(name)?.body ?? '').matchAll(/\b(\w+)\(((?:"(?:[^"\\]|\\.)*"|[^()"])*)\)/g)].flatMap(([, m, a]) => m === 'V' || m === 'XX' ? [args(a)] : rows(m));

  for (const f of sdk
    ? ['sys/errno.h', 'sys/fcntl.h', 'sys/syscall.h', 'sys/mman.h', 'sys/poll.h', 'sys/socket.h', 'netinet/in.h', 'netinet6/in6.h', 'netinet/tcp.h', 'sys/signal.h', 'sys/_types/_s_ifmt.h', 'sys/stat.h', 'sys/dirent.h', 'sys/termios.h', 'sys/ttycom.h', 'sys/ioccom.h', 'time.h', 'sys/unistd.h', 'unistd.h', 'dlfcn.h', 'sys/mount.h']
    : ['asm/errno.h', 'asm-generic/errno.h', 'asm-generic/errno-base.h', 'bits/errno.h', 'asm/signal.h', 'asm-generic/signal-defs.h', 'asm/fcntl.h', 'asm-generic/fcntl.h', 'linux/stat.h', 'linux/fcntl.h', 'linux/inotify.h', 'linux/tcp.h', 'linux/in.h', 'linux/in6.h', 'linux/time.h', 'asm-generic/ioctls.h', 'asm-generic/termbits.h', 'asm-generic/termbits-common.h', 'asm-generic/mman-common.h', 'linux/mman.h', 'asm-generic/poll.h', 'asm/poll.h', 'asm-generic/socket.h', 'bits/socket.h', 'bits/socket_type.h', 'netinet/tcp.h', 'bits/dlfcn.h', 'dlfcn.h', 'dirent.h', 'unistd.h', 'asm/unistd.h', 'asm/unistd_64.h'])
    for (const d of sdk ? [''] : ['', arch + '-linux-gnu/']) take(clean(read((sdk ? sdk + '/' : '/usr/include/' + d) + f) ?? ''));
  const ssl = 'openssl/openssl/include/openssl/', made = sdk ? `openssl/config/archs/darwin64-${arch === 'aarch64' ? 'arm64' : 'x86_64'}-cc/no-asm/include/openssl/` : `openssl/config/archs/linux-${arch}/no-asm/include/openssl/`;
  for (const f of ['uv/include/uv.h', 'uv/include/uv/version.h', 'uv/include/uv/errno.h', 'uv/include/uv/unix.h', 'zlib/zlib.h', 'brotli/c/include/brotli/encode.h', 'brotli/c/include/brotli/decode.h', 'zstd/lib/zstd.h', 'zstd/lib/zstd_errors.h', 'llhttp/include/llhttp.h', 'nghttp2/lib/includes/nghttp2/nghttp2.h', 'v8/include/v8-version.h', 'v8/include/v8-object.h',
    made + 'opensslv.h', made + 'crypto.h', made + 'ssl.h', made + 'bio.h', made + 'err.h', made + 'x509_vfy.h', made + 'x509v3.h', made + 'asn1.h', made + 'x509.h', ...['prov_ssl.h', 'pemerr.h', 'rsa.h', 'dh.h', 'ec.h', 'engine.h', 'tls1.h', 'evp.h', 'obj_mac.h', 'core.h', 'evperr.h', 'dherr.h', 'bnerr.h', 'x509v3err.h'].map((f) => ssl + f)]) take(clean(read('deps/' + f)));
  for (const f of ['node_version.h', 'amaro_version.h', 'undici_version.h', 'acorn_version.h', 'node_constants.h', 'node_constants.cc', 'node_zlib.cc', 'node_http2.h', 'node_http2_state.h', 'node_http_common.h', 'async_wrap.h', 'util.h', 'env.h', 'base_object.h', 'node_messaging.h', 'inspector_agent.h', 'tracing/trace_event_common.h', 'node_options.h', 'stream_base.h', 'tcp_wrap.h', 'pipe_wrap.h', 'udp_wrap.h', 'cares_wrap.h', 'string_decoder.h', 'node_worker.h', 'node_perf_common.h', 'node_errors.h', 'node_exit_code.h', 'compile_cache.h', 'module_wrap.h', 'crypto/crypto_util.h', 'crypto/crypto_util.cc', 'crypto/crypto_keys.h', 'crypto/crypto_cipher.h', 'crypto/crypto_sig.h', 'crypto/crypto_sig.cc', 'crypto/crypto_ec.h', 'crypto/crypto_rsa.h', 'crypto/crypto_keygen.h', 'handle_wrap.h']) take(src(f));
  take(clean(read('deps/v8/include/v8-promise.h'))); take(src('js_native_api_types.h'));

  defs.set('HAVE_AMARO', { body: '1' }); // Node's type stripper runs on WebAssembly
  const listed = (t) => known([...t.matchAll(/NODE_DEFINE_(?:STRING_)?CONSTANT\(\s*target,\s*(?:"(\w+)",\s*)?(\w+)\)/g)].map((m) => [m[1] ?? m[2], constant(m[2])]));
  const groups = Object.fromEntries([...src('node_constants.cc').matchAll(/^void Define(\w+)Constants\([^]*?\{([^]*?)^\}/gm)].map((m) => [m[1], listed(m[2])]));
  const zlib = { ...listed(src('node_zlib.cc')), Z_MAX_CHUNK: Infinity, ...Object.fromEntries([...defs.get('BROTLI_DECODER_ERROR_CODES_LIST').body.matchAll(/\((\w+), (\w+), (-?\d+)\)/g)].map(([, a, b, v]) => ['BROTLI_DECODER' + a + b, Number(v)])) };
  const os = { UV_UDP_REUSEADDR: constant('UV_UDP_REUSEADDR'), dlopen: groups.DLOpen, errno: groups.Errno, signals: groups.Signal, priority: groups.Priority };
  const uv = known(rows('UV_ERRNO_MAP').map(([n, text]) => [defs.has(n) ? -constant(n) : constant('UV__' + n), [n, text]]));
  const named = (list, prefix) => rows(list).map(([n, v]) => [prefix + n, v ?? constant(prefix + n)]);
  const http2 = { ...known([...named('HTTP2_CONSTANTS', ''), ['NGHTTP2_DEFAULT_WEIGHT', constant('NGHTTP2_DEFAULT_WEIGHT')], ...named('HTTP_KNOWN_HEADERS', 'HTTP2_HEADER_'), ...named('HTTP_KNOWN_METHODS', 'HTTP2_METHOD_'), ...rows('HTTP_STATUS_CODES').map(([n, v]) => ['HTTP_STATUS_' + n, Number(v)])]) };

  // The command line: an option has the type of the field it sets, and the field's default.
  const TYPE = { bool: 'kBoolean', 'std::string': 'kString', int64_t: 'kInteger', uint64_t: 'kUInteger', HostPort: 'kHostPort', 'std::vector<std::string>': 'kStringList' };
  const field = Object.fromEntries([...src('node_options.h').matchAll(/^\s+(bool|std::string|u?int64_t|std::vector<std::string>|HostPort)\s+(\w+)\s*(?:=([^;]*)|\{([^}]*)\})?;/gm)].map(([, t, n, v, h]) =>
    [n, { type: TYPE[t], value: t === 'bool' ? !!attempt(v ?? '0') : t === 'std::string' ? attempt(v ?? '""') : t === 'HostPort' ? (([host, port]) => ({ host, port: constant(port) }))(args(h)) : t.includes('vector') ? [] : attempt(v ?? '0') ?? 0 }]));
  const cc = src('node_options.cc'), calls = (name) => [...cc.matchAll(new RegExp(`\\b${name}\\(((?:"(?:[^"\\\\]|\\\\.)*"|[^()"]|\\([^()]*\\))*)\\);`, 'g'))].map((m) => [m[1], ...[...m[1].matchAll(/((?:"(?:[^"\\]|\\.)*"\s*)+)/g)].map((t) => texts(t[1]))]);
  const options = Object.fromEntries(calls('AddOption').map(([all, name, helpText]) => {
    const f = field[/&\w+::(\w+)/.exec(all)?.[1]] ?? { type: all.includes('V8Option') ? 'kV8Option' : 'kNoOp' };
    return [name, { value: f.value, helpText, type: constant(f.type), envVarSettings: constant(all.includes('kAllowedInEnvvar') ? 'kAllowedInEnvvar' : 'kDisallowedInEnvvar'), defaultIsTrue: f.value === true }];
  }));
  const byValue = (names, cut) => Object.fromEntries(names.map((n) => [constant(n), n.slice(cut)]));
  const pairs = (name) => calls(name).map((c) => c.slice(1)), list = (n) => rows(n).map((r) => r.at(-1)), dotted = (...ns) => ns.map(constant).join('.');
  const words = new Set(used.match(/\w+/g)), heads = [...used.matchAll(/'(\w+_)' \+/g)].map((m) => m[1]);
  const table = pick([...defs.keys()].filter((n) => words.has(n) || heads.some((h) => n.startsWith(h) && words.has(n.slice(h.length)))));
  // The functions of Node-API: { name: [[type, name] of each parameter] }, and what each status says.
  const napi = Object.fromEntries(['js_native_api.h', 'node_api.h'].flatMap((f) => [...src(f).replace(/^\s*#.*$/gm, '').matchAll(/NAPI_CDECL\s+((?:napi|node_api)_\w+)\(([^)]*)\);/g)].map(([, n, ps]) => [n, ps.split(',').map((p) => /^(?:const )?(?:struct )?(\w+(?: ?\*+)?) ?(\*?)(\w+)$/.exec(p.replace(/\s+/g, ' ').trim())?.slice(1)).map((m) => [(m[0] + m[1]).replace(/ /g, ''), m[2]])])));
  return {
    napi, napiMessages: [, ...[...read('src/js_native_api_v8.cc').match(/error_messages\[\] = \{([^]*?)\}/)[1].matchAll(/"([^"]*)"/g)].map((m) => m[1])],
    ...lookup(table), uv, sslLibs: byValue(rows('OSSL_ERROR_CODES_MAP').map(([n]) => 'ERR_LIB_' + n), 8), verifyErrors: byValue([...defs.keys()].filter((n) => /^X509_V_ERR_[A-Z_]+$/.test(n)), 11), blockedKeys: src('crypto/crypto_context.cc').match(/kBlockedSPKIs\[\] = \{([^]*?)\n\};/)[1].replace(/\/\/.*/g, '').match(/\{[^}]*\}/g).map((m) => m.match(/(?<=0x)\w\w/g).join('')), rootCerts: texts(read('src/node_root_certs.h')).replaceAll('\\n', '\n').match(/-----BEGIN[^]*?-----END CERTIFICATE-----/g), faults: Object.fromEntries(rows('ERRORS_WITH_CODE')), faultTexts: Object.fromEntries(rows('PREDEFINED_ERROR_MESSAGES')), http2, http2Hidden: known(named('HTTP2_HIDDEN_CONSTANTS', '')), http2Errors: rows('HTTP2_ERROR_CODES').map(([n]) => n), methods: list('HTTP_METHOD_MAP'), allMethods: list('HTTP_ALL_METHOD_MAP'), providers: Object.fromEntries(rows('NODE_ASYNC_PROVIDER_TYPES').map(([n], i) => [n, i])),
    constants: { os, fs: groups.Fs, crypto: groups.Crypto, zlib, trace: groups.Trace, internal: groups.Internal }, options, aliases: Object.fromEntries(pairs('AddAlias').map(([a, ...to]) => [a, to])), implies: pairs('Implies'), denies: pairs('ImpliesNot'),
    versions: { node: dotted('NODE_MAJOR_VERSION', 'NODE_MINOR_VERSION', 'NODE_PATCH_VERSION'), uv: dotted('UV_VERSION_MAJOR', 'UV_VERSION_MINOR', 'UV_VERSION_PATCH'), modules: String(constant('NODE_MODULE_VERSION')), napi: String(constant('NODE_API_SUPPORTED_VERSION_MAX')), openssl: constant('OPENSSL_VERSION_STR'), v8: dotted('V8_MAJOR_VERSION', 'V8_MINOR_VERSION', 'V8_BUILD_NUMBER', 'V8_PATCH_LEVEL') + /v8_embedder_string': '([^']*)/.exec(read('common.gypi'))[1], ...known(['amaro', 'undici', 'acorn', 'zlib'].map((n) => [n, constant(n.toUpperCase() + '_VERSION')])) }, lts: constant('NODE_VERSION_LTS_CODENAME'),
  };
};
