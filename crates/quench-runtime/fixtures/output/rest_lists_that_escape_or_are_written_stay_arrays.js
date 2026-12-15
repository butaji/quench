function escape(...a) { return a; }
function write(...a) { a[0] = 9; return a[0] + a.length; }
function capture(...a) { return () => a.length; }
function shadow(...a) { return arguments.length + a.length; }
function late(...a) { const g = (...x) => x.length; const n = g(...a); return n + a.length; }
print(Array.isArray(escape(1, 2)) + ',' + escape(1, 2).length);
print(write(1, 2));
print(capture(1, 2, 3)());
print(shadow(1, 2));
print(late(1, 2));
print(escape.length + ',' + write.length);
// expect: true,2
// expect: 11
// expect: 3
// expect: 4
// expect: 4
// expect: 0,0
