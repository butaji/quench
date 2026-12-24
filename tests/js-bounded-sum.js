let total = 17;
for (let i = 3; i <= 130; i += 3) total += i;
if (total !== 2855) throw new Error("non-unit increment");

let wide = 140737488355320;
for (let i = 1; i <= 10; i++) wide += i;
if (wide !== 140737488355375) throw new Error("lost wide sum");

let root = 1;
for (let i = 0; i < 200000; i++) root = (root + 2 / root) * 0.5;
if (root !== 1.414213562373095) throw new Error("stable recurrence");

let short = 1;
for (let i = 0; i < 2; i++) short = (short + 2 / short) * 0.5;
if (short !== 1.4166666666666665) throw new Error("short recurrence");

let oscillates = 0;
for (let i = 0; i < 10; i++) oscillates = oscillates * -1;
if (1 / oscillates !== Infinity) throw new Error("signed zero cycle");

let infinite = 1;
for (let i = 0; i < 2; i++) infinite /= 0;
if (infinite !== Infinity) throw new Error("infinite result");

let invalid = 0;
for (let i = 0; i < 2; i++) invalid /= 0;
if (!Number.isNaN(invalid)) throw new Error("NaN result");

let growing = 1;
for (let i = 1; i <= 11; i++) growing *= i;
if (growing !== 39916800) throw new Error("counter dependence");

let sequence = 1;
for (let i = 0; i < 12; i++) { sequence *= 2; sequence += 1; }
if (sequence !== 8191) throw new Error("unfinished recurrence");

let fixed = 3;
for (let i = 1; i <= 400; i += 3) { fixed *= 0; fixed += 5; }
if (fixed !== 5) throw new Error("full turn");
console.log("bounded sums passed");
