var N=50;let s="ab,".repeat(N),r=/,/g,n=0;while(r.exec(s))n++;print(n===N?"ok":n)
