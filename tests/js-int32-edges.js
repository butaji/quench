// answers must match Node: float to int32, products, division by powers of two
function i32(v){let h=0;for(let i=0;i<2;i++)h=v|0;return h}
function bits(a,b){return [a|0,a&b,a^b,a<<b,a>>b,a>>>b,~a]}
function mul(a,b){let r=0;for(let i=0;i<2;i++)r=a*b;return r}
function div(a,k){let r=[];for(let i=0;i<1;i++)r=[a/2,a/4,a/0.5,a/1024,a/3,a/-2,(a/2)|0,(a/3)|0];return r}
function show(x){return Object.is(x,-0)?'-0':String(x)}
const vs=[0,-0,1,-1,0.5,-0.5,1.5,-1.5,7,2147483647,2147483648,-2147483648,-2147483649,4294967295,4294967296,4294967297.5,
 140737488355327,140737488355328,-140737488355328,9007199254740991,9007199254740993,1e15,-1e15,4611686018427387904,4611686018427387000,9223372036854775807,
 9223372036854775808,-9223372036854775808,1.8446744073709552e19,1e19,-1e19,3.7e20,1e300,-1e300,5e-324,1.7976931348623157e308,NaN,Infinity,-Infinity,65535,65536,46341,-46341,3037000500];
let out=[];
for(let n=0;n<60;n++){out=[];
for(const a of vs){out.push(show(i32(a)));out.push(div(a).map(show).join());
 for(const b of [0,-0,3,-7,31,33,2147483648,-65536,0.1,1e10,46341])out.push(show(mul(a,b)),bits(a,b).map(show).join());}}
let h=0;const s=out.join(' ');for(let i=0;i<s.length;i++)h=(h*31+s.charCodeAt(i))|0;
console.log(h===-1085346789&&s.length===26040?'js int32 edges ok':h+' '+s.length);
