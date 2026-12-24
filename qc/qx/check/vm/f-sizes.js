const name=f=>{try{f();return "none"}catch(e){return e.name}}
const big=2n**80n
const made=[()=>"ab".repeat(2**30),()=>"a".padEnd(2**31,"bc"),()=>Array(2**31).join(),()=>"a".repeat(2**20).replaceAll("a","b".repeat(2**20)),()=>{let s="abcdefgh";for(;;)s+=s},()=>2n**(2n**40n),()=>3n**big,()=>1n<<big,()=>1n<<(1n<<40n),()=>Math.max.apply(null,{length:2**33}),()=>new ArrayBuffer(2**45)].map(name)
const kept=1n**big===1n&&(-1n)**(big+1n)===-1n&&0n<<big===0n&&10n>>big===0n&&-10n>>big===-1n&&(2n**100n)**3n===1n<<300n
print(made.every(n=>n==="RangeError")&&kept?"ok":made.join()+kept)
