let n=0;for(let i=0;i<10000;i++)n+=eval("(function(){return "+i+"})()");print(n===49995000?"ok":n)
