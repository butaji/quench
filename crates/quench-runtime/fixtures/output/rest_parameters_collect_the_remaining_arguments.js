// A rest parameter is a fresh, ordinary array of the arguments past the named ones, empty
// when there are none, and not counted in the function's `length`.
function r(a, ...rest) { rest.push(a); return rest; }
function r2(...rest) { rest[5] = 1; return rest.length + ":" + Array.isArray(rest) + ":" + rest.join(); }
function r3(a, ...rest) { return rest.length + ":" + r3.length + ":" + JSON.stringify(rest); }
print([JSON.stringify(r(1)), JSON.stringify(r(1, 2, 3)), JSON.stringify(r()), r2(), r2(1, 2), r(1, 2).length, Object.getPrototypeOf(r(1, 2)) === Array.prototype].join(" "));
print([r3(), r3(1), r3(1, 2), r3(1, 2, 3, 4, 5), r3(1, undefined)].join(" "));
const a = r3.bind(null, 0); print(a(7, 8));
let first = null; function keep(...rest) { if (!first) first = rest; return rest; } keep(1); print(keep(2) !== first ? "fresh " + JSON.stringify(first) : "shared");
// expect: [1] [2,3,1] [null] 6:true:,,,,,1 6:true:1,2,,,,1 2 true
// expect: 0:1:[] 0:1:[] 1:1:[2] 4:1:[2,3,4,5] 1:1:[null]
// expect: 2:1:[7,8]
// expect: fresh [1]
