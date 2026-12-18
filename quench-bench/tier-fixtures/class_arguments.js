const o=[];
class A{ constructor(u){ o.push(arguments.length+":"+arguments[0]+":"+arguments[1]); } }
class B{ constructor(){ o.push([...arguments].join(",")); } }
class C{ constructor(u){ o.push(Array.prototype.slice.call(arguments).join(",")); } }
class D{ constructor(...a){ o.push(a.length+":"+a[1]); } }
class E{ constructor(u){ const f=()=>u; o.push(arguments.length+":"+f()+":"+arguments[1]); } }
class P{ constructor(){ this.n=arguments.length; } } class Q extends P{ constructor(x){ super(x,x,x); } }
function F(u){ "use strict"; o.push(arguments.length+":"+arguments[1]); }
for(let i=0;i<6;i++){ for(const K of [A,B,C,D,E,F]){ new K("x"); new K("y","z"); } o.push(new Q(1).n); }
try { A("x"); } catch(e){ o.push(e.constructor.name); }
console.log(o.join(" "));
