// A product of small integers stays exact, keeps -0, and hands over to floats where it grows.
function is(got, want) { if (!Object.is(got, want)) throw new Error("got " + got + ", want " + want); }
var xs = [0, 1, -1, 3, 8388607, 8388608, -8388608, -8388609, 67108863, 2147483647, -2147483648, 9007199254740991, -0];
function mul(a, b) { return a * b; }
function exact(a, b) { var r = Number(BigInt(a) * BigInt(b)); return r === 0 && (a < 0 || Object.is(a, -0)) !== (b < 0 || Object.is(b, -0)) ? -0 : r; }
for (var r = 0; r < 300; r++)
  for (var i = 0; i < xs.length; i++)
    for (var j = 0; j < xs.length; j++)
      is(mul(xs[i], xs[j]), exact(xs[i], xs[j]));
is(mul(0.5, 4), 2); is(mul(1.5, 1.5), 2.25);
console.log("js int product ok");
