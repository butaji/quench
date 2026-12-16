const N = Number(process.argv[2] || 0);
class C {}
let s = 0;
for (let i = 1; i <= N; i++) { const o = new C(); o.a = i; o.b = i; o.c = s; s = (s + o.b + o.c) % 65536; }
console.log(s);
