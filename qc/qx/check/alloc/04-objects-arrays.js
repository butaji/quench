// => 11 2 3 pt pt undefined\n4 21 40 undefined\n43
var p = { x: 1, y: 2, name: "pt" }; p.z = p.x + p.y; p.x += 10;
print(p.x, p.y, p.z, p.name, p["name"], p.missing);
var a = [10, 20, 30]; a[1] = 21; a.push(40); print(a.length, a[1], a[3], a[5]);
var q = { inner: { deep: 42 } }; q.inner.deep++; print(q.inner.deep);
