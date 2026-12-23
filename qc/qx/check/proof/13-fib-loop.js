let a = 0, b = 1;
for (let i = 1; i <= 80; i++) { const t = a + b; a = b; b = t; }
console.log(a);
