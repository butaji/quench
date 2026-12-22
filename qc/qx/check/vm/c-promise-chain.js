var N=25000;(async()=>{let x=0;for(let i=0;i<N;i++)x=await Promise.resolve(x).then(x=>x+1);print(x===N?"ok":x)})()
