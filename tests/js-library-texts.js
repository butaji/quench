// Texts of numbers, dates and JSON are read and written in place; the plan of a shape is kept between calls of JSON.stringify.
let p=x=>{console.log(Object.is(x,-0)?'-0':String(x))};
for(let s of ['','  ','0','00','007','0.5','-0','+0','0x','0xff','0XfF ','0b101','0b2','0o17','0o8','0xg',' 12 ','1e3','e5','E5','-e5','Infinity','+Infinity','-Infinity','Infinit','+Inf','-Infinityx','infinity','inf','nan','NaN','+','-','.','.5','5.','+.5','-5.e-3','1_000','12345678901234567890','0x1fffffffffffffffff','1e400','-1e400','1e-400','0e5','08.5','0.1.2','++1','+-1','\u00a012\ufeff','0x-1','-0x10','+0x10','1n','0b','0o','4.9e-324','123456789012345.678','Ix','-I','+I','0 1','٣'])p(Number(s));
for(let t of [0,-1,951782400000,253402300800000,-62198755200000,-62135596800000,8.64e15,-8.64e15,-1e13,1e12+7,1e12+70,1e12+700]){let d=new Date(t);console.log(d.toISOString(),d.toUTCString(),d.toJSON())}
let A=(a,b)=>({a,b});let o1=A(1,2),o2=A('x"\n',undefined),o3=A(()=>1,3);
for(let i=0;i<3;i++)console.log(JSON.stringify([o1,o2,o3,{b:1,a:2},{},{'q"k':1,'\ud800':2}]));
delete o1.a;console.log(JSON.stringify(o1));o1.a=5;console.log(JSON.stringify(o1));
Object.defineProperty(o3,'b',{enumerable:false,value:3});console.log(JSON.stringify(o3),JSON.stringify(A(1,2)));
for(let n=0;n<60;n++){let o={};for(let k=0;k<n%7+1;k++)o['k'+n+'_'+k]=k;let a=JSON.stringify(o);if(JSON.stringify(o)!==a||JSON.stringify(JSON.parse(a))!==a)console.log('bad',a)}
let g={get a(){return this.b},b:7};console.log(JSON.stringify(g),JSON.stringify(g));
class C{constructor(){this.z=1;this.y=[1.5,-2e-7,1e21]}toJSON(k){return {k,z:this.z}}};console.log(JSON.stringify({c:new C}),JSON.stringify(new C));
let sh={u:1,get v(){delete sh.w;return 2},w:3};console.log(JSON.stringify(sh));
console.log(JSON.stringify([1.5,-0,1e-7,123456789012345680000,NaN]), JSON.stringify(JSON.parse('[1.5,-0.25e+2,0,1E3,100000000000000000000]')));
