const N = Number(process.argv[2] || 0);
class A{constructor(v){this.v=v} run(){return this.v+1}} class B{constructor(v){this.v=v} run(){return this.v+2}} class C{constructor(v){this.v=v} run(){return this.v+3}} class D{constructor(v){this.v=v} run(){return this.v+4}}
const os=[new A(1),new B(2),new C(3),new D(4)]; let s=0; for (let i=1;i<=N;i++) s=(s+os[i%4].run())%65536; console.log(s)
