// script
// Math.pow and ** are one operation: the same bits for every pair, and exact for whole numbers.
let apart = 0;
for (let i = 1; i < 1200; i++) {
  const x = i * 0.37 - 100, y = (i % 50) * 0.5 - 9;
  if (!Object.is(Math.pow(x, y), x ** y)) apart++;
}
for (let i = -12; i < 40; i++) for (let j = -20; j < 40; j += 3) if (!Object.is(Math.pow(i, j), i ** j)) apart++;
print(apart);
print(Math.pow(2, 10), Math.pow(7, 0), Math.pow(-3, 3), Math.pow(2, 52), Math.pow(3, 33), Math.pow(10, 22));
print(Math.pow(2, 0.5), Math.pow(1.5, 3), Math.pow(9, -0.5), Math.pow(2, -1074), Math.pow(2, 1024));
print(Math.pow(NaN, 0), Math.pow(1, Infinity), Math.pow(-1, -Infinity), Math.pow(1, NaN), Math.pow(-8, 1 / 3));
print(1 / Math.pow(-0, 3), 1 / Math.pow(-0, 2), Math.pow(-0, -3), Math.pow(0, -1), Math.pow(-Infinity, 3), 1 / Math.pow(-Infinity, -3));
print(Math.pow("2", { valueOf() { return 5; } }), Math.pow(), Math.pow(3), Math.pow.length);
try { Math.pow(2n, 2); } catch (e) { print(e.name); }
// toFixed rounds the exact value of the number.
print((1.005).toFixed(2), (1.45).toFixed(1), (8.345).toFixed(2), (0.5).toFixed(0), (1.5).toFixed(0), (2.5).toFixed(0), (-2.5).toFixed(0));
print((0).toFixed(2), (-0).toFixed(2), (-0.0000001).toFixed(2), (0.000001).toFixed(7), (123.456).toFixed(), (999.995).toFixed(2), (999.9951).toFixed(2));
print((1e21).toFixed(2), (1.23e20).toFixed(2), (123456789012.345).toFixed(3), (0.1).toFixed(20), (0.1).toFixed(25), (5e-324).toFixed(3), (4.35).toFixed(1));
let sum = 0;
for (let i = 0; i < 3000; i++) { const t = (i * 0.0125 - 7).toFixed(i % 5); for (let k = 0; k < t.length; k++) sum = (sum * 31 + t.charCodeAt(k)) | 0; }
print(sum);
