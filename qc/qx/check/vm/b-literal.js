var N=20000;let n=0;for(let i=0;i<4;i++)n+=eval("'"+"x".repeat(N)+"'").length;print(n===4*N?"ok":n)
