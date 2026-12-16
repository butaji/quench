const N = Number(process.argv[2] || 0);
class P{constructor(a,b){this.a=a;this.b=b;this.link=null}} let o; for (let i=1;i<=N;i++){o=new P(i,o); o.link=null} console.log(o ? o.a : 0)
