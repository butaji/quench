const N = Number(process.argv[2] || 0);
class C{constructor(){this.v=1} get(){return this.v}} const o=new C(); let s=0; for (let i=1;i<=N;i++) s=s+o.get(); console.log(s)
