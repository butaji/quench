// forms: Specialized
// A store site whose receiver lives outside the object records (a RegExp's or a
// function's cell) moves to the general cached write (`lane_set_field_miss`); stores
// there must still honour read-only and frozen receivers. Expected output is Node's (v22).

const out = [];
const re = /a/y, fn = function () {}, arr = [1, 2];
const targets = [re, fn, arr, {}, new Map(), Object.create(null)];
function put(o, v) { o.lastIndex = v; o.tag = v; }
for (let r = 0; r < 40; r++) for (const t of targets) put(t, r);
for (const t of targets) out.push(t.lastIndex, t.tag);
Object.defineProperty(re, "lastIndex", { writable: false });
try { (function () { "use strict"; re.lastIndex = 5; })(); } catch (e) { out.push(e.constructor.name); }
re.lastIndex = 6; out.push(re.lastIndex);
Object.freeze(fn); put(fn, 99); out.push(fn.lastIndex, fn.tag);
const re2 = /b/g; for (let i = 0; i < 30; i++) { re2.lastIndex = i; out.push(re2.lastIndex === i); }
print(JSON.stringify(out));

// expect: [39,39,39,39,39,39,39,39,39,39,39,39,"TypeError",39,39,39,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true]
