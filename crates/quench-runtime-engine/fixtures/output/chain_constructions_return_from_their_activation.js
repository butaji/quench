// forms: Specialized
// prelude: super_chain
 class N {} class E extends N { constructor(o) { super(); this.o = o; } } class V { visit(o) { return new E(o); } } async function a(o) { return new E(o); } function* g() { for (let i = 0; i < 3; i++) yield new E(i); } const v = new V(); let s = 0; for (let i = 0; i < 100000; i++) s += v.visit(i).o; const f = (o) => new E(o); for (let i = 0; i < 1000; i++) s += f(i).o; function tail(o) { try { return new E(o); } finally { s++; } } for (let i = 0; i < 1000; i++) s += tail(i).o; a(5).then(x => print([s, x.o, x instanceof E, [...g()].map(e => e.o).join()].join(" "))); 
// expect: 5000949000 5 true 0,1,2
