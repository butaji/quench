// Walks over arrays: holes, inherited indices, changes made by the callback, and identity search.
var log = [];
function say(x) { log.push(JSON.stringify(x)); }
var o = {}, h = [1, , 3, undefined, o, "a", NaN, 1.5, 0, -0];
say(h.indexOf(o)); say(h.indexOf(undefined)); say(h.indexOf(NaN)); say(h.includes(NaN)); say(h.includes(undefined));
say(h.indexOf(0)); say(h.indexOf(-0)); say(h.indexOf(1.5)); say(h.indexOf("a")); say(h.indexOf(3, -9)); say(h.indexOf(3, 3));
say(h.lastIndexOf(0)); say([1, , 2].includes(undefined)); say([1, , 2].indexOf(undefined)); say([].indexOf(o)); say([1.0].indexOf(1));
var seen = []; h.forEach(function (v, k) { seen.push(k); }); say(seen);
say([1, , 3].map(function (x) { return x * 2; }).hasOwnProperty(1));
say([1, , 3].filter(function () { return true; })); say([1, , 3].reduce(function (a, b) { return a + b; }));
say([1, , 3].reduceRight(function (a, b) { return a + "-" + b; })); say([[1, , 2], , [3]].flat().length);
var g = [1, 2, 3, 4, 5]; seen = []; g.forEach(function (v, k) { seen.push(v); if (k === 1) g.length = 3; }); say(seen);
g = [1, 2, 3, 4]; seen = []; g.forEach(function (v, k) { seen.push(v); if (k === 0) { delete g[2]; g.push(9); } }); say(seen);
g = [1, 2, 3]; say(g.map(function (v, k) { if (k === 0) g[1] = 7; return v; }));
var short = [o, 1]; short.length = 5; say(short.indexOf(o)); say(short.indexOf(undefined)); say(short.includes(undefined));
Array.prototype[1] = o;
say([1, , 3].indexOf(o)); say([1, , 3].includes(o)); seen = []; [1, , 3].forEach(function (v, k) { seen.push(k); }); say(seen);
var put = []; put[0] = 1; say(put.length); put[1] = 5; say(put[1]);
delete Array.prototype[1];
say([1, , 3].indexOf(o)); say([1, , 3].map(function (v) { return v; }).length);
var like = { length: 3, 0: "x", 2: o }; say(Array.prototype.indexOf.call(like, o)); say(Array.prototype.indexOf.call("abc", "c"));
var get = [1, 2, 3]; Object.defineProperty(get, 1, { get: function () { return 42; }, configurable: true }); say(get.indexOf(42)); say(get.map(function (x) { return x; }));
console.log(log.join(" "));
