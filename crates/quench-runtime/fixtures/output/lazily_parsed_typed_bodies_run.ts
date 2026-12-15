function sum(xs: number[]): number { let t: number = 0; for (const x of xs) t += x; return t; }
function outer(k: string): string { const join = (s: string): string => s + k; return join("!"); }
function typed(p: { x: number }): number { const local: number = p.x * 2; return local; }
console.log(String(sum([1, 2, 3])) + " " + outer("a") + " " + typed({ x: 4 }));
// expect: 6 !a 8
