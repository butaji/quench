// Keys that are powers of two: an object doesn't become an array of that length for them.
var made = [];
for (var k = 0; k < 40; k++) {
  var o = {}, b = new Map(), a = [];
  for (var i = 0; i < 30; i++) { o[1 << i] = i; a[1 << i] = i }
  for (i = 0; i < 30; i++) if (o[1 << i] !== i || a[1 << i] !== i) console.log("lost", i);
  made.push(o, a);
}
console.log(Object.keys(made[0]).join(), made[1].length, 3 in made[1]);
var near = []; for (i = 0; i < 400; i += 7) near[i] = i;
console.log(near.length, Object.keys(near).length, near[7], near[8], near[399]);
