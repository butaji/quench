let s="ab,".repeat(20000),n=0,i=0;while((i=s.indexOf(",",i))>=0){n++;i++}print(n===20000?"ok":n)
