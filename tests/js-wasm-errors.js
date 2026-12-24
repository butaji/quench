const got=[],said=x=>got.push(String(x));
// hand-assembled: types ()->(), ()->i32, (i32 i32 i32 i32 i64 f64)->f64
const leb=n=>{const o=[];do{let b=n&127;n>>=7;o.push(n?b|128:b)}while(n);return o}, sec=(id,b)=>[id,...leb(b.length),...b], str=s=>[s.length,...[...s].map(c=>c.charCodeAt(0))];
const body=b=>[...leb(b.length+1),0,...b];
const bytes=new Uint8Array([0,97,115,109,1,0,0,0,
 ...sec(1,[4, 96,0,0, 96,0,1,127, 96,6,127,127,127,127,126,124,1,124, 96,0,2,127,126]),
 ...sec(2,[1,...str('m'),...str('f'),0,0]),
 ...sec(3,[7,0,0,1,2,0,3,1]),
 ...sec(7,[7,...str('trap'),0,1,...str('deep'),0,2,...str('one'),0,3,...str('six'),0,4,...str('host'),0,5,...str('two'),0,6,...str('caught'),0,7]),
 ...sec(10,[7,...body([0,11]),...body([16,2,11]),...body([65,7,11]),...body([32,0,32,1,106,32,2,106,32,3,106,183,32,4,185,160,32,5,160,11]),...body([16,0,11]),...body([65,3,66,5,11]),
   ...body([2,64,31,64,1,2,0,16,0,11,65,1,15,11,65,42,11])])]);
let what=()=>{throw new TypeError('from js')};
const e=new WebAssembly.Instance(new WebAssembly.Module(bytes),{m:{f:()=>what()}}).exports;
const t=f=>{try{return f()}catch(x){return [x.constructor.name,x instanceof WebAssembly.RuntimeError,x instanceof RangeError,x.message].map(String).join(' ')}finally{t.n=(t.n|0)+1}};
said(t(()=>e.trap())); said(t(()=>e.deep())); said(t(()=>e.one()));
said(t(()=>e.six(1,2.7,'3',-4,5n,.5))); said(t(()=>e.six(1,2,3,4,5,.5)).split(' ')[0]); said(t(()=>e.six(1,2)).split(' ')[0]);
said(t(()=>e.host())); said(t(()=>e.two()).map(String).join()); said(t(()=>e.caught()));
what=()=>{throw 5}; said(t(()=>e.host())); what=()=>e.trap(); said(t(()=>e.host())); what=()=>{const f=()=>f()+1;f()}; said(t(()=>e.host()));
said(t(()=>{const f=()=>f()+1;return f()}));
function*g(){try{yield 1;e.trap()}catch(x){yield x.name}} said([...g()].join());
const want=["RuntimeError true false unreachable", "RangeError false true Maximum call stack size exceeded", "7", "7.5", "TypeError", "TypeError", "TypeError false false from js", "3,5", "42", "Number false false undefined", "RuntimeError true false unreachable", "RangeError false true Maximum call stack size exceeded", "RangeError false true Maximum call stack size exceeded", "1,RuntimeError"];
if(got.join('|')!==want.join('|')){console.log(got.join('\n'));throw new Error('js-wasm-errors')}
console.log('ok');
