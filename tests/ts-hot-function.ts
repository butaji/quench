function id<T>(x: T): T { return x; }
function f(n: number): number { let s: number = 0; for (let i: number = 0; i < n; i++) { s += id<number>(i); } return s; }
let t = 0; for (let k = 0; k < 30000; k++) t += f(10);
if (t !== 1350000) throw new Error("wrong sum " + t);
console.log("ts hot function ok");
