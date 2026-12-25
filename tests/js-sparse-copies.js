// slice, concat and splice of an array with far elements follow the elements it holds, in index order, and still see getters, inherited indexes and code that runs between them.
const out = [], show = (n, a) => out.push(n + " " + a.length + " " + Object.keys(a).map(k => k + "=" + String(a[k])).join());
const far = () => { const a = [1, , 3]; a[30000] = "z"; a[1700] = "m"; a[200] = "c"; a[29999] = undefined; a.name = "n"; return a; };
show("slice", far().slice()); show("part", far().slice(1, 1701)); show("after", far().slice(201)); show("before", far().slice(-30000, 201)); show("empty", far().slice(300, 1600));
show("concat", far().concat([7, , 9], far(), 5)); show("onto", [0, 1].concat(far())); show("splice", far().splice(1, 1701)); show("shift", (() => { const a = far(); a.splice(0, 2); return a.slice(0, 2000); })());
const getter = far(); Object.defineProperty(getter, 150, { get() { this[250] = "added"; delete this[1700]; return "got"; }, enumerable: true, configurable: true }); show("getter", getter.slice(0, 2000));
Array.prototype[180] = "up"; show("inherited", far().slice(0, 300)); delete Array.prototype[180]; show("gone", far().slice(0, 300));
Object.prototype[190] = "root"; show("root", [].concat(far()).slice(0, 300)); delete Object.prototype[190]; show("root gone", far().slice());
Object.defineProperty(Array.prototype, 195, { get() { return "acc"; }, configurable: true }); show("inherited getter", far().slice(0, 300)); delete Array.prototype[195]; show("back", far().slice(0, 300));
class Sub extends Array { } const sub = Sub.from([1, 2]); sub[1900] = "s"; show("sub", sub.slice(1)); out.push(sub.slice(1) instanceof Sub);
const log = []; class Seen extends Array { static get [Symbol.species]() { return function () { return new Proxy([], { defineProperty(t, k, d) { log.push(k); return Reflect.defineProperty(t, k, d); } }); }; } }
const seen = new Seen; seen[5] = 1; seen[2000] = 2; show("species", seen.slice()); out.push(log.join()); const frozen = Object.freeze(far()); show("frozen", frozen.slice(100)); const same = far(); show("self", same.concat(same).slice(29990, 30010));
const wide = []; for (let i = 99; i >= 0; i--) wide[i * 41 + 5000000] = i; const w = wide.slice(4999000); out.push(w.length, Object.keys(w).length, w[1000], w[1000 + 41 * 99], w.concat(wide).length);
console.log(out.join("\n"));
