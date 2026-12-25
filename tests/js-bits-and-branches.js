// Bit operations at the edges of 32 and 48 bits, and variables set in one branch that a function made earlier reads.
const out=[];
const V=[0,1,-1,2,-2,255,65535,65536,2**31-1,2**31,-(2**31),2**32-1,2**32,2**47-1,2**47,2**48+5,-(2**47),2**53-1,-(2**53),0.5,-1.5,NaN,1e20];
function ops(a,b){return [a|b,a&b,a^b,a&255,a|1,~a,(a|0)&(b|0),((a&65535)|(b<<16))^a,a>>>1,a>>1,a<<3,(a&b)===0,((a|b)&-1)]}
let h=0;
for(let r=0;r<300;r++)for(const a of V)for(const b of V)for(const x of ops(a,b))h=((h*31)|0)^(x|0);
for(const a of V)for(const b of V)out.push(ops(a,b).join());
const B=[0n,1n,-1n,2n**47n,-(2n**47n),2n**63n,2n**64n-1n,2n**100n];
for(const a of B)for(const b of B)out.push([a|b,a&b,a^b].join());
function late(k){let a='-',b,c;const g=()=>b+a+c;if(k&1){b='o';a='A'}else if(k&2)b='t';else{b='z';c=k}c=c??'n';const f=n=>n?f(n-1)+a:g();if(k>3){a+='!';b=f(1)}return g()+f(2)+typeof c}
for(let r=0;r<400;r++)for(let k=0;k<8;k++)if(r==399)out.push(late(k));else late(k);
function sw(x,cb){let e=x,n;switch(typeof x){case'number':n=x;e='num';break;case'string':n=x.length;break;default:if(!cb)return e;n=-1}try{if(n<0)throw n;e+=n}catch(z){e=z}finally{n=cb}return[e,n].join()}
for(let r=0;r<400;r++)for(const x of[1,'ab',null,-3])for(const c of[0,1])if(r==399)out.push(sw(x,c));else sw(x,c);
console.log(h);console.log(out.join('\n'));
