const N = Number(process.argv[2] || 0);
class C{constructor(){this.count=0} tick(x){this.count=(this.count+x)%65536; return this}} const o=new C(); for (let i=1;i<=N;i++) o.tick(i); console.log(o.count)
