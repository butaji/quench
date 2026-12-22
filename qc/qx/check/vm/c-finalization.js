var N=40000;let r=new FinalizationRegistry(()=>{});(async()=>{for(let i=0;i<N;i++){r.register({},0);await 0}print("ok")})()
