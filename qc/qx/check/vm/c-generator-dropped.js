function* g(){yield 1}let n=0;for(let i=0;i<100000;i++)n+=g().next().value;print(n===100000?"ok":n)
