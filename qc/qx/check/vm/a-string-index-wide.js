var N=40;let s="abcdefghi\u00e9".repeat(N),n=0;for(let i=0;i<s.length;i++)n+=s.charCodeAt(i);print(n===1142*N?"ok":n)
