// An index far past the end, known when the program is compiled, costs no more to compile than a near one.
let ok = 0;
let p = [1, 2]; p[2147483647] = undefined;
if (p.length === 2147483648 && p[1] === 2 && !(5 in p) && 2147483647 in p) ok++;
let q = {}; q[2147483647] = 1; q[4294967295] = 2;
if (q[2147483647] === 1 && q[4294967295] === 2 && q[7] === undefined) ok++;
function last(a) { a[4294967294] = 7; return a.length; }
if (last([1]) === 4294967295) ok++;
let r = [1]; r[2000000] = 2; r[0] = 3;
if (r[0] === 3 && r[2000000] === 2 && r[1999999] === undefined && r.length === 2000001) ok++;
let s = new Array(5000000); s[4999999] = "e"; s[3] = "t";
if (s[4999999] === "e" && s[3] === "t" && s[4] === undefined && s.length === 5000000) ok++;
console.log(ok === 5 ? "js far index ok" : "js far index: " + ok + " of 5");
if (ok !== 5) throw new Error("a far index was lost");
