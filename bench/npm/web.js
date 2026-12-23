// The fetch classes for engines that lack them: what the frameworks use, over whole text bodies.
(g => {
    const add = (name, make) => { if (g[name] === undefined) g[name] = make(); };
    add("EventTarget", () => class EventTarget { addEventListener() {} removeEventListener() {} dispatchEvent() { return true; } });
    add("Event", () => class Event { constructor(type) { this.type = type; } });
    add("AbortSignal", () => class AbortSignal extends g.EventTarget { constructor() { super(); this.aborted = false; this.reason = undefined; } throwIfAborted() { if (this.aborted) throw this.reason; } });
    add("AbortController", () => class AbortController { constructor() { this.signal = new g.AbortSignal(); } abort(why) { this.signal.aborted = true; this.signal.reason = why; } });
    add("URLSearchParams", () => {
        const dec = s => decodeURIComponent(s.replace(/\+/g, " ")), enc = s => encodeURIComponent(s).replace(/%20/g, "+");
        return class URLSearchParams {
            #list = [];
            constructor(init = "") {
                if (typeof init === "string") { for (const p of init.replace(/^\?/, "").split("&")) if (p) { const i = p.indexOf("="); this.#list.push(i < 0 ? [dec(p), ""] : [dec(p.slice(0, i)), dec(p.slice(i + 1))]); } }
                else for (const [k, v] of init[Symbol.iterator] ? init : Object.entries(init)) this.#list.push([String(k), String(v)]);
            }
            get size() { return this.#list.length; }
            get(k) { const e = this.#list.find(e => e[0] === k); return e ? e[1] : null; }
            getAll(k) { return this.#list.filter(e => e[0] === k).map(e => e[1]); }
            has(k) { return this.#list.some(e => e[0] === k); }
            append(k, v) { this.#list.push([String(k), String(v)]); }
            set(k, v) { const e = this.#list.find(e => e[0] === k); if (e) { e[1] = String(v); this.#list = this.#list.filter(x => x === e || x[0] !== k); } else this.append(k, v); }
            delete(k) { this.#list = this.#list.filter(e => e[0] !== k); }
            forEach(f) { for (const [k, v] of this.#list) f(v, k, this); }
            keys() { return this.#list.map(e => e[0])[Symbol.iterator](); }
            values() { return this.#list.map(e => e[1])[Symbol.iterator](); }
            entries() { return this.#list[Symbol.iterator](); }
            [Symbol.iterator]() { return this.entries(); }
            toString() { return this.#list.map(e => enc(e[0]) + "=" + enc(e[1])).join("&"); }
        };
    });
    add("URL", () => class URL {
        constructor(url, base) {
            const parts = u => /^([a-z][a-z0-9+.-]*:)\/\/([^\/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(u);
            let m = parts(String(url));
            if (!m && base !== undefined) { const b = parts(String(base)); if (b) m = parts(b[1] + "//" + b[2] + (/^\//.test(url) ? "" : "/") + url); }
            if (!m) throw new TypeError("Invalid URL");
            this.protocol = m[1]; this.host = m[2]; this.pathname = m[3] || "/"; this.search = m[4] || ""; this.hash = m[5] || "";
            const i = this.host.indexOf(":"); this.hostname = i < 0 ? this.host : this.host.slice(0, i); this.port = i < 0 ? "" : this.host.slice(i + 1);
            this.searchParams = new g.URLSearchParams(this.search);
        }
        get origin() { return this.protocol + "//" + this.host; }
        get href() { return this.origin + this.pathname + this.search + this.hash; }
        toString() { return this.href; }
        toJSON() { return this.href; }
        static canParse(u, b) { try { new g.URL(u, b); return true; } catch { return false; } }
    });
    add("Headers", () => class Headers {
        #map = new Map();
        constructor(init) { if (init) { if (init instanceof g.Headers) init.forEach((v, k) => this.append(k, v)); else for (const [k, v] of init[Symbol.iterator] ? init : Object.entries(init)) this.append(k, v); } }
        get(k) { const v = this.#map.get(k.toLowerCase()); return v === undefined ? null : v; }
        set(k, v) { this.#map.set(String(k).toLowerCase(), String(v)); }
        has(k) { return this.#map.has(k.toLowerCase()); }
        delete(k) { this.#map.delete(k.toLowerCase()); }
        append(k, v) { const n = String(k).toLowerCase(), was = this.#map.get(n); this.#map.set(n, was === undefined ? String(v) : was + ", " + v); }
        getSetCookie() { const v = this.get("set-cookie"); return v === null ? [] : [v]; }
        forEach(f) { this.#map.forEach((v, k) => f(v, k, this)); }
        keys() { return this.#map.keys(); } values() { return this.#map.values(); } entries() { return this.#map.entries(); }
        [Symbol.iterator]() { return this.#map.entries(); }
    });
    if (g.Request === undefined || g.Response === undefined) {
        const text = b => b === null || b === undefined ? "" : typeof b === "string" ? b : b instanceof Uint8Array || b instanceof ArrayBuffer ? new g.TextDecoder().decode(b) : String(b);
        class Body {
            #body; bodyUsed = false;
            constructor(body) { this.#body = body === undefined ? null : body; }
            get body() { return this.#body; }
            async text() { this.bodyUsed = true; return text(this.#body); }
            async json() { return JSON.parse(await this.text()); }
            async arrayBuffer() { return new g.TextEncoder().encode(await this.text()).buffer; }
        }
        const type = (h, b) => { if (typeof b === "string" && !h.has("content-type")) h.set("content-type", "text/plain;charset=UTF-8"); return h; };
        g.Request = class Request extends Body {
            constructor(input, init = {}) {
                const from = typeof input === "object" && input instanceof Request ? input : null;
                super(init.body ?? (from && from.body));
                this.url = from ? from.url : new g.URL(input).href; this.method = init.method || (from ? from.method : "GET");
                this.headers = type(new g.Headers(init.headers || (from && from.headers)), init.body); this.signal = init.signal || new g.AbortSignal();
            }
            clone() { return new Request(this); }
        };
        g.Response = class Response extends Body {
            constructor(body, init = {}) { super(body); this.status = init.status ?? 200; this.statusText = init.statusText || ""; this.headers = type(new g.Headers(init.headers), body); }
            get ok() { return this.status >= 200 && this.status < 300; }
            clone() { return new Response(this.body, this); }
            static json(v, init = {}) { const h = new g.Headers(init.headers); if (!h.has("content-type")) h.set("content-type", "application/json"); return new Response(JSON.stringify(v), {...init, headers: h}); }
        };
        for (const n of ["ReadableStream", "FormData", "Blob", "File"]) add(n, () => class {});
    }
})(globalThis);
