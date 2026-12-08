// A sum computed into a call's argument window is read by the call, not truncated: its value past int32 is passed whole.
function id(v) { return v; }
function f(k) { return id(k + k); }
var k = process.argv.length > 5 ? 3 : 0x40000000;
console.log(f(k));
