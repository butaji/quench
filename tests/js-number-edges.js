let xs=[0,-0,1.5,-1.5,NaN,Infinity,-Infinity,2**47,2**47-1,-(2**47),-(2**47)-1,2**53,2**63,2**64,-(2**63),1e300,5e-324,0.1+0.2];
function h(x){return x*1.0;} let out=[];
for (const x of xs){const y=h(x); out.push(Object.is(y,x), 1/y, y%7, y|0);}
console.log(out.join() === "true,Infinity,0,0,true,-Infinity,0,0,true,0.6666666666666666,1.5,1,true,-0.6666666666666666,-1.5,-1,true,NaN,NaN,0,true,0,NaN,0,true,0,NaN,0,true,7.105427357601002e-15,4,0,true,7.105427357601052e-15,3,-1,true,-7.105427357601002e-15,-4,0,true,-7.105427357600951e-15,-5,-1,true,1.1102230246251565e-16,4,0,true,1.0842021724855044e-19,1,0,true,5.421010862427522e-20,2,0,true,-1.0842021724855044e-19,-1,0,true,1e-300,1,0,true,Infinity,5e-324,0,true,3.333333333333333,0.30000000000000004,0" ? "ok" : out.join());
