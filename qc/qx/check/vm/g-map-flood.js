var N=200, U=(1n<<64n)-1n, b=new BigUint64Array(1), f=new Float64Array(b.buffer), m=new Map();
function key(h){h^=h>>33n;h=h*0x9cb4b2f8129337dbn&U;h^=h>>33n;h=h*0x4f74430c22a54005n&U;b[0]=h^(h>>33n);return f[0]}
for(var i=1;i<=N;i++)m.set(key(BigInt(i)<<20n),i);
print(m.get(key(5n<<20n))===5?"ok":"bad")
