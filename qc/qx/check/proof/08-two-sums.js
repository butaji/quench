let a = 0, b = 0;
for (let i = 1; i <= 20000; i++) { b = b + a; a = a + i; }
console.log(b);
