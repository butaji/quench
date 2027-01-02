// Library functions are strict: called without a receiver they get none, not the global object.
const show = Date.prototype.getTime;
try { console.log(typeof show()); } catch (e) { console.log(e instanceof TypeError); }
console.log(new Int32Array([1, 2, 3]).map(x => x * 2).join());
const d = new Date(0);
console.log(d.toISOString(), `${new Date(5).getTime()}`);
// `Function` behind a name that only the run puts together.
const name = 'constr' + (d.getTime() === 0 ? 'uctor' : '');
console.log((function () { return 3; })[name]('a', 'return a + 1')(4));
