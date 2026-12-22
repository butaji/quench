let n=0;for(let i=0;i<4;i++)n+=eval("'"+"x".repeat(1000000)+"'").length;print(n===4000000?"ok":n)
