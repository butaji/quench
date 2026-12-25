// A place that met several layouts answers from the ones it remembers, and sees every later change of an object, its layout or its prototypes.
const out = [], get = o => o.x, call = o => o.m(), put = (o, v) => { "use strict"; try { o.x = v; } catch (e) { return e.name; } return o.x; }, loose = (o, v) => { o.x = v; return o.x; };
class Z { m() { return "Z" + this.n; } } const mk = i => { const o = i % 2 ? new (class extends Z { m() { return "own" + this.n; } }) : new Z; for (let j = 0; j < i; j++) o["p" + j] = j; o.x = i; o.n = i; return o; };
const all = [0, 1, 2, 3, 4, 5].map(mk), say = t => out.push(t + " " + all.map(o => { try { return get(o) + "/" + call(o); } catch (e) { return e.name; } }).join(" "));
for (let r = 0; r < 4000; r++) { const o = all[r % 4]; get(o); call(o); put(o, r % 4); loose(o, r % 4); }
say("met"); Z.prototype.m = function () { return "new" + this.n; }; say("method"); Object.getPrototypeOf(all[1]).m = () => "arrow"; say("own method"); delete Object.getPrototypeOf(all[1]).m; say("deleted");
Object.defineProperty(all[2], "x", { get() { return "got"; }, configurable: true }); say("getter"); out.push(put(all[2], 9), loose(all[2], 9)); Object.defineProperty(all[2], "x", { set(v) { this.n = v; }, configurable: true }); out.push(put(all[2], "set"), loose(all[2], "set2")); say("setter"); Object.defineProperty(all[2], "x", { value: 2, writable: true });
delete all[3].x; say("no x"); Z.prototype.x = "up"; say("up x"); out.push(put(all[3], 33)); say("shadow"); delete all[3].x; Object.defineProperty(Z.prototype, "x", { value: "fixed", writable: false }); out.push(put(all[3], 34), loose(all[3], 34)); say("fixed"); delete Z.prototype.x;
Object.freeze(all[0]); out.push(put(all[0], 1), loose(all[0], 1)); Object.setPrototypeOf(all[1], { m() { return "swap"; } }); say("swapped"); Object.setPrototypeOf(all[1], null); say("null proto");
for (let i = 0; i < 1200; i++) all[2]["d" + i] = i; say("wide"); all[2].x = "wide x"; say("wide put"); Object.setPrototypeOf(Z.prototype, { x: "far", q: 1 }); say("far"); all.push([], "text", 5, null, () => 1, new Proxy({ x: "proxy", m: () => "pm" }, {})); say("others"); out.push(all.slice(6).map((o, i) => { try { return put(o, i); } catch (e) { return e.name; } }).join());
Object.prototype.x = "root"; say("root"); delete Object.prototype.x; say("end");
console.log(out.join("\n"));
