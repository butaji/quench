const N = Number(process.argv[2] || 0);
function f(x){return x} let s=0; for (let i=1;i<=N;i++) s=(s+f(i))%65536; console.log(s)
