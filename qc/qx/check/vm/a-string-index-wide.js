let s="abcdefghi\u00e9".repeat(2000),n=0;for(let i=0;i<s.length;i++)n+=s.charCodeAt(i);print(n===2284000?"ok":n)
