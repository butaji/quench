function hex(n) { return "x" + n.toString(16); }
function sum(s) { var t = 0; for (var i = 0; i < s.length; i++) t += s.charCodeAt(i); return t; }
function dots(s) { var r = ""; for (var i = 0; i < s.length; i++) r += s.charAt(i) + "."; return r; }
function show(s) { console.log(s, s.length, sum(s), dots(s)); }
show(hex(255)); show(hex(4096)); show(hex(123456789)); show("é" + hex(7));
