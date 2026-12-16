const N = Number(process.argv[2] || 0);
const P={get(){return this.a}};
let s=0; for (let i=1;i<=N;i++) { const o=Object.setPrototypeOf({a:i,b:s},P); s=(s+o.get())%65536 } console.log(s)
