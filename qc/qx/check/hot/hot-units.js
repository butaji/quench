var pad = [];
for (var i = 0; i < 2000; i++) pad.push("var pad" + i + " = [" + i + ", 'filler text to make the source large', {k: " + i + "}];");
var fns = [];
for (var i = 0; i < 50; i++) fns.push("function f" + i + "(n) { var o = {a: n, b: [n, n + " + i + "]}; return o.b[1] - o.a; }");
eval(pad.join("\n") + "\n" + fns.join("\n") + "\nvar all = [" + fns.map(function (_, i) { return "f" + i; }).join(",") + "];");
var s = 0;
for (var r = 0; r < 2100; r++) for (var i = 0; i < all.length; i++) s += all[i](r);
print(s === 2100 * (0 + 49) * 25 ? "ok" : "wrong " + s);
