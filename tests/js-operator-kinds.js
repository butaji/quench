// Every pair of kinds through each operator that has a short path for integers (cx-op, cx-count in qc/kernel/js-expr.qc).
// The count and the hash of the results, with their types, are what Node gives.
var a=[1,-1,0,2147483647,1.5,NaN,"3","x",null,undefined,true,[2],{valueOf(){return 7}},140737488355327];
var o=[]; for (var i=0;i<a.length;i++) for (var j=0;j<a.length;j++){ var x=a[i],y=a[j]; o.push(x+y,x-y,x<y,x<=y,x>y,x&y,x^y,x===y); }
for (var i=0;i<a.length;i++){ var x=a[i]; o.push(x+3,x-3,x<3,x>3,x===3,x&3,x^3,x<=3); var c=x,d=x,e=x,f=x; o.push(c++,d--,++e,--f,c,d,e,f); }
var b=5n; o.push(b+2n,b<6,b>4,b&3n,b^1n,b===5n); var r=5n; o.push(r++,r,--r); try{b+1}catch(e){o.push(e.name)} try{b&1}catch(e){o.push(e.name)}
var h = 0, s = o.map(function (v) { return Object.is(v, -0) ? "-0" : typeof v + String(v); }).join("|");
for (var i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0;
console.log(o.length === 1803 && h === 2047939744 ? "ok" : "wrong " + o.length + " " + h);
