// node:vm. A context is a realm whose global holds only what the language gives: every other name lives in the
// caller's object alone. A name of the object is an accessor on the global; one that comes later is found through
// the global's prototype. What a script itself declares there is handed to the object when the script ends.
const OURS = ['$262', 'global', 'print', 'process', 'require', 'clearInterval', 'clearTimeout', 'setInterval', 'setTimeout', 'performance', 'AsyncDisposableStack', 'DisposableStack', 'Float16Array', 'ShadowRealm', 'SuppressedError', 'Temporal'];
const own = Object.getOwnPropertyDescriptor, define = Object.defineProperty;
class Context {
  constructor(H, box) {
    const r = H.createRealm(), g = r.global; Object.assign(this, { run: r.script, g, box, links: new Map(), kept: new Map(), vars: new Map() });
    for (const k of OURS) delete g[k];
    define(g, Symbol.toStringTag, { value: 'Object', configurable: true });
    if (box === undefined) { this.box = g; return; }
    for (const k of Reflect.ownKeys(g)) { const d = own(g, k); this.kept.set(k, d.value ?? d.get); };
    const base = Object.getPrototypeOf(g), at = (k) => k in box ? box : base;
    Object.setPrototypeOf(g, new Proxy(Object.create(null), {
      get: (_, k, me) => at(k) === box ? (box[k] === box ? g : box[k]) : Reflect.get(base, k, me), has: (_, k) => k in box || k in base,
      set: (_, k, v) => Reflect.set(box, k, v), getOwnPropertyDescriptor: () => undefined, getPrototypeOf: () => base,
    }));
  }
  // A name that the global itself holds (`kept`: its value when both sides were last alike) stays a plain property there.
  enter() {
    const { g, box, links, kept } = this;
    for (const k of links.keys()) if (!Object.hasOwn(box, k)) { delete g[k]; links.delete(k); }
    for (const k of Reflect.ownKeys(box)) {
      if (links.has(k)) continue;
      const d = own(g, k), b = own(box, k);
      if (d && (this.vars.has(k) || !d.configurable)) { if (d.writable && 'value' in b && !Object.is(b.value, kept.get(k))) kept.set(k, g[k] = b.value); continue; }
      const link = { __proto__: null, get: () => (box[k] === box ? g : box[k]), set: 'value' in b && !b.writable ? undefined : (v) => { box[k] = v; }, enumerable: b.enumerable, configurable: true };
      define(g, k, link); links.set(k, link.get); kept.delete(k);
    }
  }
  leave() {
    const { g, box, links, kept, vars } = this;
    for (const m of [links, vars]) for (const k of m.keys()) if (!Object.hasOwn(g, k)) { delete box[k]; m.delete(k); kept.delete(k); }
    for (const k of Reflect.ownKeys(g)) {
      const d = own(g, k), link = links.get(k);
      if (link ? link === d.get : kept.has(k) && Object.is(kept.get(k), d.value ?? d.get)) continue;
      links.delete(k); kept.set(k, d.value ?? d.get); vars.set(k);
      if ('value' in d && Object.hasOwn(box, k)) box[k] = d.value; else try { define(box, k, { ...d, configurable: true }); } catch {}
    }
  }
  eval(source, name) { const f = this.run(source, name); if (this.box === this.g) return f(); this.enter(); try { return f(); } finally { this.leave(); } }
}
export default {
  contextify(N) {
    const contexts = new WeakMap(), S = N.privateSymbols, origins = N.origins = [];
    const name = (id, file) => { let n = origins.indexOf(id); if (n < 0) n = origins.push(id) - 1; return `vm:${n}\n${file}`; };
    // V8's code cache of a script: here only the mark of the text, for whoever asks whether the cache fits.
    const mark = (source) => N.require('buffer').Buffer.from('quench' + N.require('crypto').createHash('sha256').update(source).digest('hex'));
    const cache = (o, source, cached, produce) => { if (cached) o.cachedDataRejected = !mark(source).equals(N.require('buffer').Buffer.from(cached.buffer, cached.byteOffset, cached.byteLength)); if (produce) { o.cachedData = mark(source); o.cachedDataProduced = true; } return o; };
    return {
      ContextifyScript: class ContextifyScript {
        #source; #name; #run;
        constructor(source, file, line, column, cached, produce, context, id) {
          this[S.host_defined_option_symbol] = id; this.#source = source; this.#name = name(id, file); this.#run = N.H.script(source, this.#name);
          this.sourceMapURL = /^\/\/[#@] sourceMappingURL=(\S+)\s*$/m.exec(source)?.[1]; cache(this, source, cached, produce);
        }
        runInContext(box) { return box === null ? this.#run() : contexts.get(box).eval(this.#source, this.#name); }
        createCachedData() { return mark(this.#source); }
      },
      makeContext(box, title, origin, strings, wasm, queue, id) {
        const c = new Context(N.H, typeof box === 'symbol' ? undefined : box);
        contexts.set(c.box, c); c.box[S.contextify_context_private_symbol] = c.box; return c.box;
      },
      compileFunction(source, file, line, column, cached, produce, box, extensions, params = [], id) {
        const text = `(function (${params}) {${source}\n})`, f = box ? contexts.get(box).eval(text, name(id, file)) : N.H.script(text, name(id, file))();
        f[S.host_defined_option_symbol] = id; return cache({ function: f, sourceMapURL: undefined }, source, cached, produce);
      },
    };
  },
};
