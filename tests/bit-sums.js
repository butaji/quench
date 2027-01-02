// sums that only operations on bits hear, and calls with more values than go in registers
function B(){ this.n=1; }
B.prototype.seven=function(a,b,c,d,e,f){ var t=0; for(var i=0;i<2;i++){ t=a+b+c; t=(t&0xffff)+d+(e|0); t=t|0; } return [this.n,t,f].join(":"); };
B.prototype.more=function(a,b,c,d,e,f,g,h){ return [this.n,a,b,c,d,e,f,g,h,arguments.length].join(","); };
B.prototype.rest=function(a,b,c,d,e,f,...r){ return [this.n,a,f,r.length,r].join("|"); };
var log=[], o={valueOf:function(){ log.push("v"); return 5.5; }}, p={toString:function(){ log.push("s"); return "12"; }};
function f(x,y){ var r=(x+y)|0; var s=(x+y)>>>3; var t=(x+y)&0xff; var u=~(x+y); return r+" "+s+" "+t+" "+u; }
function g(x,y,z){ var l; for(var i=0;i<3;i++){ l=x+y+z; z=(l>>28)+(l&0xfffffff); } return z; }
var W=[0,1,-1,2147483647,-2147483648,4294967295,140737488355327,-140737488355328,140737488355328,281474976710655,9007199254740991,9007199254740993,0.5,-0.5,1.5,-1.9,NaN,Infinity,-Infinity,-0,1e20,undefined,null,true,false,"3","x","",[4],o,p];
var b=new B(), out=[];
for(var i=0;i<W.length;i++){ var line=[]; for(var j=0;j<W.length;j++) line.push(f(W[i],W[j]),g(W[i],W[j],j),b.seven(W[i],W[j],i,j,1.5,2)); out.push(line.join(";")); }
var h=0,s=out.join("\n"); for(var i=0;i<s.length;i++) h=(h*31+s.charCodeAt(i))|0;
console.log(h, log.length);
console.log(b.seven(1,2,3,4,5,6), b.seven(1,2), b.more(1,2,3,4,5,6,7,8), b.more(1,2,3,4,5,6,7), b.rest(1,2,3,4,5,6,7,8,9), b.rest(1));
function two(x){ return x>1?b.more:b.rest; }
for(var i=0;i<4;i++) console.log(two(i).call(b,i,2,3,4,5,6,7,8));
var k=null; try { k.more(1,2,3,4,5,6,7); } catch(e) { console.log(e instanceof TypeError); }
try { b.none(1,2,3,4,5,6,7); } catch(e) { console.log(e instanceof TypeError); }
