// The node built-ins the frameworks load, as far as in-process requests use them. The same code runs in every engine.
const EventEmitter = require("events"), {Readable, Writable, PassThrough, pipeline, finished} = require("readable-stream");
const {Buffer} = require("buffer/");
const nop = () => {};
const phrases = {200: "OK", 201: "Created", 204: "No Content", 302: "Found", 304: "Not Modified", 400: "Bad Request", 401: "Unauthorized", 403: "Forbidden", 404: "Not Found", 405: "Method Not Allowed", 413: "Payload Too Large", 415: "Unsupported Media Type", 500: "Internal Server Error", 503: "Service Unavailable"};
class Socket extends EventEmitter {
    constructor() { super(); this.remoteAddress = "127.0.0.1"; this.remotePort = 1; this.encrypted = false; this.writable = this.readable = true; this.destroyed = false; }
    setTimeout() { return this; } setKeepAlive() { return this; } setNoDelay() { return this; } destroy() { this.destroyed = true; return this; } end() { return this; } write() { return true; } cork() {} uncork() {} ref() { return this; } unref() { return this; } address() { return {address: "127.0.0.1", port: 80, family: "IPv4"}; }
}
class IncomingMessage extends Readable {
    constructor(method, url, body) {
        super();
        if (typeof method !== "string") return;
        this.method = method; this.url = url; this.httpVersion = "1.1"; this.httpVersionMajor = 1; this.httpVersionMinor = 1;
        this.headers = {host: "localhost", accept: "*/*"}; this.complete = true; this.aborted = false;
        if (body != null) { this.headers["content-type"] = "application/json"; this.headers["content-length"] = String(body.length); this.push(Buffer.from(body)); }
        this.rawHeaders = Object.entries(this.headers).flat();
        this.socket = this.connection = new Socket();
        this.push(null);
    }
    _read() {}
    setTimeout() { return this; }
}
class OutgoingMessage extends Writable {}
class ServerResponse extends OutgoingMessage {
    constructor(req, done) {
        super();
        this.req = req; this.done = done; this.statusCode = 200; this.statusMessage = undefined; this.headersSent = false; this.sendDate = false; this.finished = false;
        this.store = Object.create(null); this.parts = [];
        this.socket = this.connection = req.socket;
    }
    setHeader(k, v) { this.store[k.toLowerCase()] = v; return this; }
    getHeader(k) { return this.store[k.toLowerCase()]; }
    hasHeader(k) { return k.toLowerCase() in this.store; }
    removeHeader(k) { delete this.store[k.toLowerCase()]; }
    getHeaders() { return Object.assign(Object.create(null), this.store); }
    getHeaderNames() { return Object.keys(this.store); }
    appendHeader(k, v) { const was = this.getHeader(k); return this.setHeader(k, was === undefined ? v : [].concat(was, v)); }
    writeHead(status, message, headers) {
        this.statusCode = status;
        if (typeof message !== "string") headers = message; else this.statusMessage = message;
        if (Array.isArray(headers)) for (let i = 0; i < headers.length; i += 2) this.setHeader(headers[i], headers[i + 1]);
        else if (headers) for (const k in headers) this.setHeader(k, headers[k]);
        this.headersSent = true; return this;
    }
    flushHeaders() { this.headersSent = true; }
    writeContinue() {} assignSocket() {} detachSocket() {} setTimeout() { return this; }
    _write(chunk, enc, next) { this.headersSent = true; this.parts.push(typeof chunk === "string" ? chunk : Buffer.from(chunk).toString("utf8")); next(); }
    end(chunk, enc, cb) { this.headersSent = true; this.finished = true; this.once("finish", () => this.done(this.parts.join(""))); return super.end(chunk, enc, cb); }
}
class Server extends EventEmitter {
    constructor(options, handler) { super(); const h = typeof options === "function" ? options : handler; if (h) this.on("request", h); }
    listen() { return this; } close(cb) { if (cb) cb(); return this; } address() { return null; } setTimeout() { return this; } closeIdleConnections() {} closeAllConnections() {}
}
const METHODS = ["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "ACL", "BIND", "CHECKOUT", "CONNECT", "COPY", "LINK", "LOCK", "M-SEARCH", "MERGE", "MKACTIVITY", "MKCALENDAR", "MKCOL", "MOVE", "NOTIFY", "PROPFIND", "PROPPATCH", "PURGE", "QUERY", "REBIND", "REPORT", "SEARCH", "SOURCE", "SUBSCRIBE", "TRACE", "UNBIND", "UNLINK", "UNLOCK", "UNSUBSCRIBE"];
class Agent { constructor() { this.options = {}; } destroy() {} }
const http = {IncomingMessage, OutgoingMessage, ServerResponse, Server, Agent, METHODS, STATUS_CODES: phrases, maxHeaderSize: 16384, globalAgent: new Agent(), createServer: (a, b) => new Server(a, b), request: nop, get: nop, validateHeaderName: nop, validateHeaderValue: nop};
class AsyncLocalStorage { run(v, f, ...a) { const was = this.v; this.v = v; try { return f(...a); } finally { this.v = was; } } getStore() { return this.v; } enterWith(v) { this.v = v; } exit(f, ...a) { return this.run(undefined, f, ...a); } disable() {} }
class AsyncResource { constructor(type) { this.type = type; } runInAsyncScope(f, self, ...a) { return f.apply(self, a); } emitDestroy() { return this; } bind(f) { return f; } static bind(f) { return f; } }
const channel = () => ({hasSubscribers: false, publish: nop, subscribe: nop, unsubscribe: nop, bindStore: nop, runStores: (c, f, self, ...a) => f.apply(self, a)});
const tracing = () => ({hasSubscribers: false, start: channel(), end: channel(), asyncStart: channel(), asyncEnd: channel(), error: channel(), traceSync: (f, c, self, ...a) => f.apply(self, a), tracePromise: (f, c, self, ...a) => f.apply(self, a), traceCallback: (f, p, c, self, ...a) => f.apply(self, a)});
const hash = () => { let h = 5381; return {update(s) { s = String(s); for (let i = 0; i < s.length; i++) h = (h * 33 ^ s.charCodeAt(i)) >>> 0; return this; }, digest(enc) { const s = h.toString(16).padStart(8, "0").repeat(5); return enc ? s : Buffer.from(s); }}; };
let ids = 0;
const crypto = {createHash: hash, createHmac: hash, randomBytes: n => Buffer.alloc(n, 7), randomInt: (a, b) => b === undefined ? 0 : a, randomFillSync: b => b, randomUUID: () => "00000000-0000-4000-8000-" + String(++ids).padStart(12, "0"), timingSafeEqual: (a, b) => a.length === b.length && a.every((x, i) => x === b[i]), getRandomValues: b => b, getHashes: () => ["sha1"], webcrypto: {}};
const assert = Object.assign((ok, why) => { if (!ok) throw why instanceof Error ? why : Error(why || "assertion failed"); }, {equal: (a, b, w) => assert(a == b, w), strictEqual: (a, b, w) => assert(a === b, w), notStrictEqual: (a, b, w) => assert(a !== b, w), deepEqual: nop, deepStrictEqual: nop, fail: w => assert(false, w)});
assert.ok = assert; assert.AssertionError = Error; assert.strict = assert;
class StringDecoder { constructor(e) { this.encoding = e; } write(b) { return Buffer.from(b).toString(this.encoding); } end(b) { return b ? this.write(b) : ""; } }
const fs = {existsSync: () => false, readFileSync() { throw Object.assign(Error("no files"), {code: "ENOENT"}); }, statSync() { throw Object.assign(Error("no files"), {code: "ENOENT"}); }, stat: nop, lstat: nop, open: nop, close: nop, fstat: nop, readFile: nop, writeFile: nop, unlink: nop, readdir: nop, realpath: nop, mkdir: nop, createReadStream: nop, createWriteStream: nop, promises: {}, constants: {}, ReadStream: class extends Readable {}, WriteStream: class extends Writable {}, Stats: class {}};
const os = {tmpdir: () => "/tmp", EOL: "\n", hostname: () => "localhost", platform: () => "linux", type: () => "Linux", cpus: () => [{}], networkInterfaces: () => ({}), homedir: () => "/", release: () => "6", arch: () => "x64", constants: {signals: {}}};
const net = {Socket, Server, isIP: s => /^\d+\.\d+\.\d+\.\d+$/.test(s) ? 4 : /:/.test(s) ? 6 : 0, isIPv4: s => net.isIP(s) === 4, isIPv6: s => net.isIP(s) === 6, createServer: http.createServer, connect: nop, createConnection: nop, BlockList: class { addAddress() {} addSubnet() {} check() { return false; } }};
class Zip extends PassThrough {}
const zlib = {constants: {}, createGzip: () => new Zip(), createGunzip: () => new Zip(), createDeflate: () => new Zip(), createInflate: () => new Zip(), createInflateRaw: () => new Zip(), createBrotliCompress: () => new Zip(), createBrotliDecompress: () => new Zip(), Gzip: Zip, Gunzip: Zip, Deflate: Zip, Inflate: Zip, inflateSync: b => b, deflateSync: b => b, gzipSync: b => b, gunzipSync: b => b};
const types = {isDate: v => v instanceof Date, isRegExp: v => v instanceof RegExp, isNativeError: v => v instanceof Error, isPromise: v => v instanceof Promise, isProxy: () => false, isUint8Array: v => v instanceof Uint8Array, isAnyArrayBuffer: v => v instanceof ArrayBuffer, isArrayBufferView: ArrayBuffer.isView, isMap: v => v instanceof Map, isSet: v => v instanceof Set, isAsyncFunction: v => typeof v === "function" && v.constructor && v.constructor.name === "AsyncFunction"};
module.exports = {
    http, https: http, http2: {constants: {}, Http2ServerRequest: class {}, Http2ServerResponse: class {}, createServer: http.createServer, createSecureServer: http.createServer}, net, tls: {...net, TLSSocket: Socket}, fs, "fs/promises": fs.promises, os, crypto, zlib, assert, url: Object.assign({}, require("url/"), {URL: globalThis.URL, URLSearchParams: globalThis.URLSearchParams}),
    dns: {lookup: (h, o, cb) => (cb || o)(null, "127.0.0.1", 4), promises: {}}, tty: {isatty: () => false, ReadStream: class {}, WriteStream: class {}}, async_hooks: {AsyncLocalStorage, AsyncResource, executionAsyncId: () => 1, triggerAsyncId: () => 0, createHook: () => ({enable: nop, disable: nop})},
    diagnostics_channel: {channel, tracingChannel: tracing, subscribe: nop, unsubscribe: nop, hasSubscribers: () => false}, child_process: {spawn: nop, exec: nop}, worker_threads: {isMainThread: true, Worker: class {}, parentPort: null}, cluster: {isPrimary: true, isMaster: true},
    module: {createRequire: () => () => { throw Error("no require"); }, builtinModules: []}, vm: {}, v8: {getHeapStatistics: () => ({heap_size_limit: 1e9})}, perf_hooks: {performance: {now: () => globalThis.performance.now(), eventLoopUtilization: () => ({idle: 0, active: 0, utilization: 0})}, monitorEventLoopDelay: nop}, timers: {setTimeout: (...a) => setTimeout(...a), clearTimeout: t => clearTimeout(t), setImmediate: (...a) => setImmediate(...a), clearImmediate: t => clearImmediate(t), setInterval: (...a) => setInterval(...a), clearInterval: t => clearInterval(t)}, "timers/promises": {},
    string_decoder: {StringDecoder}, "util/types": types, "stream/web": {}, "stream/promises": {pipeline, finished}, repl: {}, inspector: {}, readline: {}, dgram: {}, process: globalThis.process, console: globalThis.console,
};
