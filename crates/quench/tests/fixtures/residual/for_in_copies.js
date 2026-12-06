var extend = function (destination, source) {
  for (var property in source) {
    destination[property] = source[property];
  }
  return destination;
};
var n = process.argv.length > 2 ? 3 : 2;
var base = extend({ a: 1, b: 2 }, { b: n, c: 4 });
var methods = extend({ k: 10 }, { twice: function (x) { return x * 2; }, k: n * 5 });
var sum = 0;
for (var i = 0; i < 3; i++) sum += base.a + base.b + base.c + methods.twice(i) + methods.k;
console.log(sum);
