// A list built from its head on takes no stack per item, compiled or not: a hot sort of 300,000 items ends.
const n = 300000, a = [];
for (let i = 0; i < n; i++) a.push((i * 7919) % n);
let good = true;
for (let k = 0; k < 3; k++) { const s = a.slice().sort((x, y) => x - y); good = good && s[0] === 0 && s[9] === 9 && s[n - 1] === n - 1; }
print(good ? "ok" : "bad");
