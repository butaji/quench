let x = 1.0;
for (let i = 0; i < 200000; i++) x = 0.5 * (x + 2.0 / x);
console.log(Math.floor(1000.0 * x));
