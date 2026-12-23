// Web and node globals for engines that lack them; an engine's own always wins.
(g => {
    const add = (name, make) => { if (g[name] === undefined) g[name] = make(); };
    const fill = (name, make) => { if (g[name] === undefined) g[name] = {}; const all = make(); for (const k in all) if (!(k in g[name])) g[name][k] = all[k]; };
    add("queueMicrotask", () => f => { Promise.resolve().then(f); });
    // Timers without a clock: due callbacks run from the job queue in order. A timer with a delay is only remembered.
    add("setTimeout", () => (f, ms = 0, ...a) => { const t = {on: true, ref() { return t; }, unref() { return t; }, hasRef() { return false; }}; if (!(ms > 0)) Promise.resolve().then(() => { if (t.on) f(...a); }); return t; });
    add("clearTimeout", () => t => { if (t) t.on = false; });
    add("setInterval", () => () => ({ref() { return this; }, unref() { return this; }}));
    add("clearInterval", () => () => {});
    add("setImmediate", () => (f, ...a) => g.setTimeout(f, 0, ...a));
    add("clearImmediate", () => g.clearTimeout);
    add("TextEncoder", () => class TextEncoder { get encoding() { return "utf-8"; } encode(s = "") { const u = unescape(encodeURIComponent(s)), b = new Uint8Array(u.length); for (let i = 0; i < u.length; i++) b[i] = u.charCodeAt(i); return b; } });
    add("TextDecoder", () => class TextDecoder { get encoding() { return "utf-8"; } decode(b = []) { const u = b instanceof ArrayBuffer ? new Uint8Array(b) : b; let s = ""; for (let i = 0; i < u.length; i++) s += String.fromCharCode(u[i]); return decodeURIComponent(escape(s)); } });
    add("btoa", () => s => {
        const abc = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"; let r = "";
        for (let i = 0; i < s.length; i += 3) {
            const a = s.charCodeAt(i), b = s.charCodeAt(i + 1), c = s.charCodeAt(i + 2);
            r += abc[a >> 2] + abc[(a & 3) << 4 | b >> 4] + (i + 1 < s.length ? abc[(b & 15) << 2 | c >> 6] : "=") + (i + 2 < s.length ? abc[c & 63] : "=");
        }
        return r;
    });
    fill("process", () => ({env: {}, argv: ["", ""], version: "v22.24.0", versions: {node: "22.24.0"}, platform: "linux", pid: 1, cwd: () => "/", nextTick: (f, ...a) => { Promise.resolve().then(() => f(...a)); }, on() { return this; }, once() { return this; }, emit() { return false; }, off() { return this; }, removeListener() { return this; }, emitWarning() {}, hrtime: Object.assign(() => [0, 0], {bigint: () => 0n}), uptime: () => 0, stdout: {fd: 1, write() { return true; }}, stderr: {fd: 2, write() { return true; }}, memoryUsage: () => ({rss: 0, heapUsed: 0})}));
    // V8's stack hook: depd asks it for call sites when a package loads.
    if (!Error.captureStackTrace) {
        const site = {getFileName: () => "bundle.js", getLineNumber: () => 1, getColumnNumber: () => 1, isEval: () => false, isNative: () => false, getFunctionName: () => null, getThis: () => undefined, getTypeName: () => null, getMethodName: () => null, getEvalOrigin: () => undefined};
        Error.stackTraceLimit = 10;
        Error.captureStackTrace = o => { o.stack = Error.prepareStackTrace ? Error.prepareStackTrace(o, [site, site, site, site]) : ""; };
    }
})(globalThis);
