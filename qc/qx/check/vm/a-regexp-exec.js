let s="ab,".repeat(10000),r=/,/g,n=0;while(r.exec(s))n++;print(n===10000?"ok":n)
