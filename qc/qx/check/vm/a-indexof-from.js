var N=100;let s="ab,".repeat(N),n=0,i=0;while((i=s.indexOf(",",i))>=0){n++;i++}print(n===N?"ok":n)
