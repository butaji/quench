var N=40;let s="abcdefghij".repeat(N),n=0;for(let i=0;i<s.length;i++)n+=s.charCodeAt(i);print(n===1015*N?"ok":n)
