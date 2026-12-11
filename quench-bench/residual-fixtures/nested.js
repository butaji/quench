// Two objects stored into a third, all three in the frame of the function that makes them (frame_objects holders).
function V(x, y) { this.x = x; this.y = y; }
function R(p, d) { this.p = p; this.d = d; }
function dot(r) { return r.p.x * r.d.x + r.p.y * r.d.y; }
function f(i) { var p = new V(i, 1); var d = new V(1, i); var r = new R(p, d); return dot(r); }
var s = 0;
for (var i = 0; i < 100000; i++) s = (s + f(i)) | 0;
console.log("nested " + s);
