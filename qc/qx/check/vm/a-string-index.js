let s="abcdefghij".repeat(10000),n=0;for(let i=0;i<s.length;i++)n+=s.charCodeAt(i);print(n===10150000?"ok":n)
