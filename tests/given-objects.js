const say=(n,f)=>{try{console.log(n,f())}catch(e){console.log(n,String(e))}};
say('obj',()=>{class C{constructor(){return {a:1}}};class D extends C{constructor(){super();this.b=2}};const d=new D;return d.a+d.b});
say('objdef',()=>{class C{constructor(){return {a:1}}};class D extends C{};const d=new D;return d.a});
say('objfield',()=>{class C{constructor(){return {a:1}}};class D extends C{q=5;constructor(){const f=()=>super();f()}};const d=new D;return d.a+d.q});
say('value',()=>{class C{constructor(){return {a:1}}};class D extends C{constructor(){console.log(super().a)}};const d=new D;return d.a});
say('setf',()=>{class P{m(){return 1}};const f=function(){return 2};Object.setPrototypeOf(f,P.prototype);return f()+' '+f.m()+(f instanceof P)+(Object.getPrototypeOf(f)===P.prototype)});
say('fn',()=>{function C(){const f=()=>3;return f};class D extends C{z(){return 1}};const d=new D;return d()});
say('fnproto',()=>{const f=()=>2;const g=()=>1;Object.setPrototypeOf(f,g);g.k=7;return f.k});
say('back',()=>{const f=()=>2;Object.setPrototypeOf(f,null);return f.call===undefined});
const Callable = class { constructor() { let closure = function (...args) { return closure._call(...args) }; return Object.setPrototypeOf(closure, new.target.prototype) } _call(...args) { throw Error('no') } };
class T extends Callable { constructor(x) { super(); this.x = x } _call(a) { return a + this.x } }
const t = new T(4); console.log(typeof t, t(3), t instanceof T, t.x);
class U extends T { constructor(x) { super(x); this.y = 1 } get z() { return 5 } _call(a) { return super._call(a) * 2 } }
const u = new U(1); console.log(u(3), u.z, u.constructor === U);
// A `return` in such a constructor, also out of a `try`, and what a parent that gives a plain value does
class Gives { constructor(o) { return o } }
class Early extends Gives { constructor(o, n) { super(o); this.n = n; if (n > 1) return; try { if (n > 0) return } finally { this.f = 1 } } }
const o = { k: 1 }; console.log(new Early(o, 2) === o, new Early(o, 1) === o, new Early(o, 0) === o, o.n, o.f);
console.log(new Early(undefined, 3) instanceof Early, new Early(7, 3).n);
class Other extends Gives { constructor() { super({ x: 1 }); return { y: 2 } } }
console.log(new Other().x, new Other().y);
