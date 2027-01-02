class A extends Array { constructor(n){ if (arguments.length===1 && Number.isInteger(n)) super(n); else { super(); for (const x of arguments) this.push(x) } } sum(){ let s=0; for (const x of this) s+=x; return s } }
const a=new A(3,4,5);
console.log(Array.isArray(a), a.length, a.sum(), a instanceof A, a instanceof Array, a.constructor===A);
a[3]=6; console.log(a.length, a[3]); a[9]=1; console.log(a.length); a.length=2; console.log(a.length, a[2], a.join('-'));
console.log(JSON.stringify(a), JSON.stringify({a}), Object.keys(a).join(), String(a));
const e=new A(4); console.log(e.length, 0 in e, e.sum());
for (const k in a) console.log(k);
console.log([0].concat(a,[9]).length, [a,[1,[2]]].flat().join(), Array.from(a).join(), [...a].length);
const m=a.map(x=>x*2); console.log(m instanceof A, m.length, m.join(), m.sum());
const f=a.filter(x=>x>3); console.log(f instanceof A, f.length, f.join());
const s=a.slice(1); console.log(s instanceof A, s.length, s.join());
class B extends A { constructor(r){ super(); this.r=r; for (let i=0;i<r;i++) this.push(new Array(2)); } get rows(){ return this.length } at2(i,j){ return this[i][j] } }
const b=new B(3); b[1][1]=7; console.log(b.rows, b.at2(1,1), b.length, Array.isArray(b), Object.keys(b).join());
class S extends Array {} const t=S.from([1,2,3]); console.log(t instanceof S, t.length, t.join(), S.of(7,8).length, S.of(7) instanceof S);
const u=new S(1,2,3); u.push(4); console.log(u.length, u.pop(), u.length, u.shift(), u.length, u.reverse().join(), u.indexOf(2), u.splice(0,1).join(), u.length);
console.log(Object.prototype.toString.call(u), typeof u, u.toString());
const {length}=u; console.log(length); const [x0]=u; console.log(x0);
{
class A extends Object {} class B extends A { constructor(){ super() } } class C extends B{}
console.log(new A().constructor===A, new B().constructor===B, new C().constructor===C, new C() instanceof C);
class D extends Array {} console.log(new D().constructor===D);
class T1 extends B { constructor(x){ super(x) } get(){ return 1 } } console.log(new T1(1).constructor===T1);
class T2 { constructor(x){ this.x=x } get(){ return 1 } } console.log(new T2(1).constructor===T2, new T2(1).constructor.name);
class T3 { set(){ return 1 } } console.log(new T3(1).constructor===T3);
class T4 { static get q(){ return 1 } } console.log(new T4(1).constructor===T4, T4.q); class T5 extends T4{} console.log(new T5(1).constructor===T5,T5.q);
const S=Object; class T6 extends S{}; class T7 extends T6{}; console.log(new T6().constructor===T6,new T7().constructor===T7);
}
