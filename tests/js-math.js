function h(f){const s=[];for(let i=0;i<60;i++)s.push(f((i*i*0.37-70)/7));return s.join()}
for(const k of ['tan','atan','exp','log'])console.log(k,h(x=>Math[k](x)));
console.log(h(x=>Math.asin((x%10)/10)),h(x=>Math.acos((x%10)/10)),h(x=>Math.hypot(x,3,-x/7)));
console.log([0.5,1,2,3,10,100].map(Math.sin).join(),[0.5,1,2,3,10,100].map(Math.cos).join());
const sp=[0,-0,1,-1,Infinity,-Infinity,NaN,2,-2,0.5,1e308,5e-324,-3,1e-310,-1e300,9007199254740993];
for(const a of sp)console.log(a,sp.map(b=>{const v=Math.pow(a,b);return Object.is(v,-0)?'-0':v}).join());
console.log(typeof Math['log2'],['sqrt','abs','cbrt'].map(k=>Math[k](64)).join());
