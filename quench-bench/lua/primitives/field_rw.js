const N = Number(process.argv[2] || 0);
const o={x:0}; for (let i=1;i<=N;i++) o.x=(o.x+1)%65536; console.log(o.x)
