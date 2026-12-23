// The host each bundle gets, the same code in every runtime: the engine is what differs, not its node:* modules.
import { Buffer } from "buffer/";
const G = globalThis;
const later = (f, ...a) => { Promise.resolve().then(() => f(...a)); return 0; };
G.Buffer = Buffer;
G.process = G.own && G.process || { env: { NODE_ENV: "production" }, nextTick: later, version: "v22.0.0", versions: { node: "22.0.0" }, platform: "linux", argv: [], cwd: () => "/", on() {}, once() {}, emit() {}, emitWarning() {}, hrtime: Object.assign(() => [0, 0], { bigint: () => 0n }), stdout: { write() {} }, stderr: { write() {} }, exit: G.process && G.process.exit ? G.process.exit.bind(G.process) : () => {}, memoryUsage: () => ({}), pid: 1 };
G.global = G; if (!G.crypto) G.crypto = { subtle: {}, getRandomValues: (a) => { for (let i = 0; i < a.length; i++) a[i] = Math.random() * 256; return a; }, randomUUID: () => "00000000-0000-4000-8000-000000000000" }; G.WebAssembly ??= {}; G.require = undefined;
G.queueMicrotask = later; G.setImmediate = later; G.setTimeout = (f, ms, ...a) => ms ? { unref() {}, ref() {} } : later(f, ...a); G.clearTimeout = G.clearImmediate = G.clearInterval = () => {}; G.setInterval = () => ({ unref() {} });
// V8's stack interface: a library asks for call sites and reads names off them; a runtime without it gets empty ones.
if (!Error.captureStackTrace) {
  const site = { getFileName: () => "/app.js", getLineNumber: () => 1, getColumnNumber: () => 1, getFunctionName: () => null, getTypeName: () => null, getMethodName: () => null, getThis: () => undefined, isEval: () => false, isNative: () => false, isConstructor: () => false, getEvalOrigin: () => "", toString: () => "/app.js:1:1" };
  Error.captureStackTrace = (o) => { const p = Error.prepareStackTrace; o.stack = p ? p(o, Array(10).fill(site)) : "Error\n    at /app.js:1:1"; };
}
const utf8 = (s) => Buffer.from(s, "utf8");
G.TextEncoder = class { encode(s = "") { return utf8(s); } };
G.TextDecoder = class { decode(b) { return b ? Buffer.from(b).toString("utf8") : ""; } };
class Signal { aborted = false; addEventListener() {} removeEventListener() {} }
G.AbortSignal = Signal; G.AbortController = class { signal = new Signal(); abort() { this.signal.aborted = true; } };
G.Event = class { constructor(type) { this.type = type; } }; G.EventTarget = class { addEventListener() {} removeEventListener() {} dispatchEvent() { return true; } };
G.ReadableStream = class {}; G.WritableStream = class {}; G.TransformStream = class {}; G.Blob = class {}; G.File = class {}; G.FormData = class {};
class Search {
  constructor(q = "") { this.l = q.replace(/^\?/, "").split("&").filter(Boolean).map((p) => p.split("=").map((x) => decodeURIComponent(x.replace(/\+/g, " ")))); }
  get(k) { const e = this.l.find((x) => x[0] === k); return e ? e[1] ?? "" : null; }
  getAll(k) { return this.l.filter((x) => x[0] === k).map((x) => x[1]); }
  has(k) { return this.l.some((x) => x[0] === k); }
  forEach(f) { for (const [k, v] of this.l) f(v, k, this); }
  keys() { return this.l.map((x) => x[0])[Symbol.iterator](); }
  entries() { return this.l[Symbol.iterator](); }
  [Symbol.iterator]() { return this.entries(); }
}
G.URLSearchParams = Search;
G.URL = class {
  constructor(u, base) {
    const m = /^(\w+:)\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/.exec(u) || /^(\w+:)\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/.exec(base.replace(/\/$/, "") + u);
    [, this.protocol, this.host, this.pathname, this.search = "", this.hash = ""] = m;
    this.hostname = this.host.split(":")[0]; this.pathname ||= "/"; this.origin = this.protocol + "//" + this.host; this.href = this.origin + this.pathname + this.search + this.hash;
  }
  get searchParams() { return this.sp ??= new Search(this.search); }
  toString() { return this.href; }
};
class Headers {
  constructor(h) { this.m = new Map(); if (h) for (const [k, v] of h instanceof Headers ? h.m : Array.isArray(h) ? h : Object.entries(h)) this.append(k, v); }
  get(k) { return this.m.get(k.toLowerCase()) ?? null; }
  set(k, v) { this.m.set(k.toLowerCase(), String(v)); }
  append(k, v) { k = k.toLowerCase(); const o = this.m.get(k); this.m.set(k, o === undefined ? String(v) : o + ", " + v); }
  has(k) { return this.m.has(k.toLowerCase()); }
  delete(k) { this.m.delete(k.toLowerCase()); }
  forEach(f) { this.m.forEach((v, k) => f(v, k, this)); }
  entries() { return this.m.entries(); } keys() { return this.m.keys(); } values() { return this.m.values(); }
  getSetCookie() { return []; }
  [Symbol.iterator]() { return this.m.entries(); }
}
class Body {
  async text() { return this.b == null ? "" : typeof this.b === "string" ? this.b : Buffer.from(this.b).toString("utf8"); }
  async json() { return JSON.parse(await this.text()); }
  async arrayBuffer() { return utf8(await this.text()).buffer; }
  get body() { return this.b ?? null; }
}
G.MessageChannel = class { constructor() { const p = {}; this.port1 = p; this.port2 = { postMessage: () => later(() => p.onmessage && p.onmessage({})) }; } };
G.Headers = Headers;
G.Request = class Request extends Body { constructor(url, i = {}) { super(); this.url = String(url.url ?? url); this.method = i.method || url.method || "GET"; this.headers = new Headers(i.headers || url.headers); this.b = i.body ?? url.b; this.signal = new Signal(); } };
G.Response = class Response extends Body { constructor(b, i = {}) { super(); this.b = b; this.status = i.status ?? 200; this.statusText = i.statusText ?? ""; this.headers = new Headers(i.headers); this.ok = this.status < 300; if (typeof b === "string" && !this.headers.has("content-type")) this.headers.set("content-type", "text/plain;charset=UTF-8"); } static json(v, i) { return new Response(JSON.stringify(v), { ...i, headers: { "content-type": "application/json" } }); } };
