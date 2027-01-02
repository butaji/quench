(function () {
for(const k in [5,6])console.log(typeof k,k+1)
})();
(function () {
const o={b:1,2:3,a:4,1:5}; for(const k in o)console.log(k)
})();
(function () {
const e=new Error("x"); for(const k in e)console.log(k)
})();
(function () {
const a=[5,6]; console.log(a["0"],a["1"],a["x"]); let k="1"; console.log(a[k]); k="01"; console.log(a[k]); const o={}; o["3"]=7; console.log(o[3],o["3"]); k="3"; console.log(o[k],k in o,o.hasOwnProperty("3"),o.hasOwnProperty(3)); delete o[k]; console.log(o[3])
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[b?a.length-1:b]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[b?a.length-1:b])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[b&&c]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[b&&c])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[b||c]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[b||c])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[n??c]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[n??c])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[z||c]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[z||c])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[z&&c]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[z&&c])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[b?2:b]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[b?2:b])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log((z||c)+(c=5)) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log((z||c)+(c=5))}
})();
(function () {
function g(a,b,c,z,f,n){ console.log((c?z:b)+(b=7)) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log((c?z:b)+(b=7))}
})();
(function () {
function g(a,b,c,z,f,n){ console.log((b&&c)+(c=9)) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log((b&&c)+(c=9))}
})();
(function () {
function g(a,b,c,z,f,n){ console.log((n??c)+(c=9)) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log((n??c)+(c=9))}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[z?.x??c]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[z?.x??c])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(f(b&&c,c=4)) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(f(b&&c,c=4))}
})();
(function () {
function g(a,b,c,z,f,n){ console.log([b?c:z,c=8][0]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log([b?c:z,c=8][0])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log((a||z)[c||z]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log((a||z)[c||z])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log((z||a)[c&&z]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log((z||a)[c&&z])}
})();
(function () {
function g(a,b,c,z,f,n){ console.log(a[c?z?b:c:b]) } g([3,1,2],-1,1,0,(x,y)=>x);{let a=[3,1,2],b=-1,c=1,z=0,f=(x,y)=>x,n; console.log(a[c?z?b:c:b])}
})();
