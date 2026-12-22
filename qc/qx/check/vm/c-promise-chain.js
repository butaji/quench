let p=Promise.resolve(0);for(let i=0;i<100000;i++)p=p.then(x=>x+1);p.then(x=>print(x===100000?"ok":x))
