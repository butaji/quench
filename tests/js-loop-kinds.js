function joined(n,s,k){for(let i=1;i<=n;i++){if(i%2===0)k=i;else k=k+1;s=s+k}return [s,k]}
function j3(n,s,k){for(let i=n;i>=-n;i--){let r=i%3;if(r===0)k=i;else if(r===1)k=k*2;else k=k-1;s=s+k;if(Object.is(r,-0))s=s+0.5}return [s,k]}
for(let r=0;r<60;r++)joined(500,0,0),j3(300,0,1);
const M=2**47-300,vals=[0,-0,1.5,M,-M,2**53,-1e300,NaN,Infinity,'x',true,null,undefined];
for(const a of vals)for(const b of vals)for(const n of [1,2,7,300,901])console.log(JSON.stringify(joined(n,a,b).map(x=>typeof x+':'+String(x).slice(0,60)+':'+Object.is(x,-0))),j3(Math.min(n,40),typeof a=='string'?1:a,b).map(x=>String(x)+Object.is(x,-0)).join());
