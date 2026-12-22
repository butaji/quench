let r=new FinalizationRegistry(()=>{});for(let i=0;i<300000;i++)r.register({},0);print("ok")
