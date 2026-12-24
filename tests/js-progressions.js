// Keep these script-level loops closed so the numeric compiler sees their bounds.
let even = 7;
for (let i = 2; i <= 11; i += 3) even += i;
if (even !== 33) throw "even progression";
let odd = 4;
for (let i = 3; i < 18; i += 3) odd = i + odd;
if (odd !== 49) throw "odd progression";
let diff = 5;
for (let i = 1; i < 9; i += 2) { diff -= i; diff += 1; }
if (diff !== -7) throw "two updates";
let none = 17;
for (let i = 18; i <= 17; i++) none += i;
if (none !== 17) throw "empty interval";
let end = 0;
for (let i = 140737488355325; i < 140737488355327; i += 2) end += i;
if (end !== 140737488355325) throw "integer endpoint";
let wide = 140737488355327;
for (let i = 0; i < 3; i++) wide += 1;
if (wide !== 140737488355330) throw "wide result";
let changed = 0;
for (let i = 0; i < 6; i++) { i++; changed += i; }
if (changed !== 9) throw "counter written twice";
let reversed = 1;
for (let i = 2; i < 7; i++) reversed = i - reversed;
if (reversed !== 3) throw "noncommutative update";
let fraction = 0;
for (let i = 1; i <= 4; i += 1.5) fraction += i;
if (fraction !== 7.5) throw "noninteger stride";
let signed = -0;
for (let i = 1; i < 1; i++) signed += i;
if (1 / signed !== -1 / 0) throw "negative zero";
console.log("progressions ok");
