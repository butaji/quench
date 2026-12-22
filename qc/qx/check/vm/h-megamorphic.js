let a=[];for(let i=0;i<1000;i++){let o={};o["p"+i]=1;o.v=1;a.push(o)}let n=0;for(let r=0;r<200;r++)for(let i=0;i<1000;i++)n+=a[i].v;print(n===200000?"ok":n)
