// What splice puts under numbers behind the list leaves `length` at the place that the program knows.
var l = [50, 58]
function r() { l.length = 5; l.splice(0, 0); s() }
function s() { console.log(l.length) }
r()
for (var i = 6; i < 50; i++) l[i * 7] = i
s()
console.log(l[42], l.indexOf(49))
