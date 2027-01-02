// What goes wrong in the engine is an error like one that a program makes.
function told(f) { try { f(); console.log('fine'); } catch (e) { console.log(e instanceof TypeError, e instanceof RangeError, e.constructor.name === undefined || e instanceof Error, e.name, String(e)); } }
function kind(f) { try { f(); console.log('fine'); } catch (e) { console.log(e instanceof TypeError, e instanceof RangeError, e.name, typeof e.message); } }
told(() => undefined.x); told(() => null.x); told(() => { let o = {}; o.a.b(); });
told(() => { null.y = 1; }); told(() => { let a = []; a[0].z; }); told(() => { let a = null; a[0]; }); told(() => { let o = {}; o.p.q = 3; });
told(() => { undefined[Symbol('k')]; });
kind(() => { let o = {}; o.f(); }); kind(() => { let q; q(); }); kind(() => { let q = 5; new q(); });
kind(() => { let o = { a: {} }; o.a.g(1, 2, 3, 4, 5, 6, 7); }); kind(() => { let [a] = 5; }); kind(() => { null[{}]; });
function deeper(n) { return deeper(n + 1) + 1; }
told(() => deeper(0)); told(() => deeper(0)); told(() => new Array(-1)); kind(() => 'a'.repeat(-1));
function later(name, p) { p.then(() => console.log(name, 'fine'), e => console.log(name, e instanceof TypeError, e.message)); }
later('then', Promise.reject(1).catch(e => { null.x; }));
later('async', (async function () { let a; a.b.c; })());
function* g() { let a; a(); }
kind(() => [...g()]);
class Mine extends RangeError { }
let a = new Mine('q'); console.log(a instanceof RangeError, a instanceof Mine, a.message, a.name, RangeError('y').message);
