// A hot top-level loop runs as a region that calls its callee's body by its entry. A step that body
// makes through a helper (`instanceof` here) reads the callee's registers, not the loop's (TOD-2708).
function P(a) { this.a = a; }
function isA(p, C) { return p instanceof C; }
var c = 0, o = new P(1);
for (var k = 0; k < 50000; k++) { if (isA(o, P)) c++ }
console.log(c);
