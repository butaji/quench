let total = 17;
for (let i = 3; i <= 130; i += 3) total += i;
if (total !== 2855) throw new Error("non-unit increment");

let wide = 140737488355320;
for (let i = 1; i <= 10; i++) wide += i;
if (wide !== 140737488355375) throw new Error("lost wide sum");
console.log("bounded sums passed");
