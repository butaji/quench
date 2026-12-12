const N = Number(process.argv[2] || 0);
const a=[]; for (let i=1;i<=N;i++) a.push(i); let s=0; for (let i=0;i<N;i++) s=(s+a[i])%65536; console.log(s)
