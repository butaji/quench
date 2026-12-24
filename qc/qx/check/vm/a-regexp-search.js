const N=4000,B=" ".repeat(N),X="x".repeat(N),A="ab".repeat(N/2)
let bad=0
if((B+"x").replace(/\s+$/,"").length!==N+1)bad++
if(/x.*y/.test(X))bad++
if(/x.*?y/.test(X))bad++
if(/(a|b)+$/.test(A+"c"))bad++
if(/(?:ab)+$/.test(A+"c"))bad++
if(/a+b+c/.test("a".repeat(N)+"b".repeat(N)))bad++
if(/\s+$/.exec(B+"x  ").index!==N+1)bad++
print(bad?"bad":"ok")
