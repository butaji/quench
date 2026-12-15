// forms: Specialized
// Chains of thousands of terms (as generated code has) stay within the transition budget
// and walk once, not once per level.

let sum = "1", text = '"x"', mixed = '"p"';
for (let i = 0; i < 3000; i++) { sum += "+" + i; text += '+"y"'; mixed += "+v"; }
const v = 1;
print([eval(sum), eval(text).length, eval(mixed).length].join());
// expect: 4498501,3001,3001
