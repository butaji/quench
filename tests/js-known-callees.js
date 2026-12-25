// Built-ins called by name in compiled code: every kind of argument, a replaced method, a method of another object.
var out=[];const f=(m,x,y)=>m.max(x,y);const abs=x=>Math.abs(x);const g=(x,y)=>Math.max(x,y);
for(let i=0;i<60000;i++){abs(i);g(i,3);}
out.push(abs(-0),Object.is(abs(-0),0),abs(-2147483648),abs("-5"),abs(null),abs(undefined),abs({valueOf(){return -9;}}),abs(NaN),abs(-Infinity),abs([]),abs([-2]));
try{abs(3n)}catch(e){out.push(e.name)} try{abs(Symbol())}catch(e){out.push(e.name)}
out.push(g(NaN,1),g(1,NaN),Object.is(g(-0,0),0),Object.is(g(-0,-0),-0),g("7",3),g(undefined,1));
let log="";g({valueOf(){log+="a";return 1;}},{valueOf(){log+="b";return 2;}});out.push(log);
const m1=(...a)=>Math.max(...a);const h=()=>Math.max();const k3=(a,b,c,d)=>Math.min(a,b,c,d);for(let i=0;i<60000;i++){h();k3(i,2,3,1);}out.push(h(),k3(5,4,3,NaN),k3(4,3,2,-1),m1(1,5,3));
const old=Math.abs;Math.abs=x=>"new"+x;out.push(abs(-4));Math.abs=Math.floor;out.push(abs(-4.5));Math.abs=old;out.push(abs(-4.5));
const o={max:Math.max,min:(a,b)=>"mine"};const p=q=>q.max(1,2);for(let i=0;i<60000;i++)p(Math);out.push(p(o),p({max:()=>"own"}));
try{new Math.max(1)}catch(e){out.push(e.name)} out.push(typeof Math.max,Math.max.name,Math.max.length,Object.getOwnPropertyNames(Math.max).join(),Reflect.apply(Math.max,null,[3,9]),[1.5,-2.5].map(Math.floor).join(),Math.floor.call(null,2.7));
const fl=x=>Math.floor(x),ce=x=>Math.ceil(x),ro=x=>Math.round(x),tr=x=>Math.trunc(x),sq=x=>Math.sqrt(x);for(let i=0;i<60000;i++){fl(i/7);ce(i/7);ro(i/7);tr(i/7);sq(i);}
for(const x of[0.5,-0.5,1.5,-1.5,2.5,-0,0,1e300,-1e300,NaN,Infinity,-Infinity,4503599627370495.5,0.49999999999999994,"3.7",null,-0.2])out.push([fl(x),ce(x),ro(x),tr(x),sq(x)].map(v=>Object.is(v,-0)?"-0":String(v)).join("/"));
console.log(out.join("\n"));
