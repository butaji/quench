// Sums of sums grow beyond every whole number in a few rounds, and are rounded as fractions are.
console.log("begin")
var a = 1, b = 1, c = 1, o = { x: 3, y: 5 }
for (var i = 0; i < 100; i++) a = a + a
console.log(a)
for (i = 0; i < 100; i++) { var t = b + c; b = c; c = t }
console.log(b, c)
function step(o) { o.x = o.x - o.y; o.y = o.y - o.x }
for (i = 0; i < 100; i++) step(o)
console.log(o.x, o.y)
var k = 1
for (i = 0; i < 62; i++) k += k
console.log(k)
