var bad=0; function is(w,a,b){a=JSON.stringify(a);b=JSON.stringify(b); if(a!==b){bad++;console.log(w,a,b)}}
function fi(o){var r=[];for(var k in o)r.push(k);return r}
for (var q=0;q<3;q++){
var s=Symbol("s"), o={b:1,a:2,[s]:3}; is("plain",fi(o),["b","a"]); is("keys",Object.keys(o),["b","a"]);
is("assign sym",Object.assign({},o)[s],3); is("spread sym",({...o})[s],3); is("syms",Object.getOwnPropertySymbols(o).length,1);
Object.defineProperty(o,"h",{value:1,enumerable:false,configurable:true}); is("hidden",fi(o),["b","a"]); is("names",Object.getOwnPropertyNames(o),["b","a","h"]);
var p=Object.create({h:5,z:6,b:7}); Object.defineProperty(p,"h",{value:1,enumerable:false}); p.own=1; is("shadow",fi(p),["own","z","b"]);
var d={x:1,y:2,z:3},r=[]; for(var k in d){r.push(k); if(k==="x"){delete d.y; d.w=1}} is("deleted while looping",r,["x","z"]);
var e={1:1,b:2,0:3}; is("ints",fi(e),["0","1","b"]); is("ints keys",Object.keys(e),["0","1","b"]);
class A{constructor(){this.f=1} m(){}} class B extends A{constructor(){super();this.g=2}} is("class",fi(new B),["f","g"]);
is("array",fi([4,5]),["0","1"]); is("string",fi("ab"),["0","1"]);
var wide={}; for(var i=0;i<100;i++) wide["k"+i]=i; is("wide",fi(wide).length,100); is("wide k",Object.keys(wide)[99],"k99");
Object.prototype.leak=1; is("leak",fi({a:1}),["a","leak"]); delete Object.prototype.leak; is("unleak",fi({a:1}),["a"]);
var pr=new Proxy({a:1,b:2},{}); is("proxy",fi(pr),["a","b"]); is("values",Object.values(o),[1,2]); is("entries",Object.entries(o),[["b",1],["a",2]]);
var t={a:1,b:2}; r=[]; for(var k in t){r.push(k); Object.defineProperty(t,"b",{enumerable:false})} is("hidden while looping",r,["a"]);
}
console.log(bad?"keys bad "+bad:"keys ok");
