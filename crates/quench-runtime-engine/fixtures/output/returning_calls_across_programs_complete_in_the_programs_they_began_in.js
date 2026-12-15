// forms: Specialized
var out = [];
function say() { out.push(Array.prototype.join.call(arguments, ' ')); }

// Returning calls (`return f(x)`) through chains that cross programs and stay within one.
(0, eval)("function c3(x) { return x + 3; } function c3b(x) { return c3(x) * 2; }");
(0, eval)("function b2(x) { return c3(x + 2); } function b2b(x) { return c3b(x + 2); }");
(0, eval)("function a1(x) { return b2(x + 1); } function a1b(x) { return b2b(x + 1) + 1; }");
var local = function (x) { return a1(x) + a1b(x); };
var tail = function (x) { return local(x); };
var nested = function (x) { return tail(x) + tail(x + 1); };

var t = 0;
for (var i = 0; i < 60; i++) t += nested(i) + a1(i) + (function (v) { return b2b(v); })(i);
say('chains', t);

(0, eval)("function thrower(x) { if (x === 3) throw new Error('t3'); return x; } function viaTail(x) { return thrower(x); } function viaTry(x) { try { return viaTail(x); } finally { fin++; } }");
var fin = 0, results = [];
for (var i = 0; i < 6; i++) {
  try { results.push(viaTry(i)); } catch (e) { results.push(e.message); }
}
say('exceptions', results.join(','), fin);

(0, eval)("function* g1(n) { for (var i = 0; i < n; i++) yield tailAdd(i); } function tailAdd(x) { return addTwo(x); } function addTwo(x) { return x + 2; }");
var gs = [];
for (var v of g1(4)) gs.push(v);
say('generator', gs.join(','));

(0, eval)("async function af(x) { return await tailAsync(x); } function tailAsync(x) { return Promise.resolve(x + 1); }");
var asyncOut = [];
af(1).then(function (v) { asyncOut.push(v); return af(v); }).then(function (v) {
  asyncOut.push(v);
  say('async', asyncOut.join(','));
  out.forEach(function (line) { print(line); });
});

(0, eval)("function deepTail(n) { return n === 0 ? 'bottom' : deepTail2(n - 1); } function deepTail2(n) { return deepTail(n); }");
say('deep', deepTail(2000));

(0, eval)("function sorter(a, b) { return cmp2(a, b); } function cmp2(a, b) { return a - b; }");
say('callbacks', [5, 3, 9, 1].sort(sorter).join(','), [1, 2, 3].map(function (x) { return tailAdd(x); }).join(','));
// expect: chains 19350
// expect: exceptions 0,1,2,t3,4,5 6
// expect: generator 2,3,4,5
// expect: deep bottom
// expect: callbacks 1,3,5,9 3,4,5
// expect: async 2,3
