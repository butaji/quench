function B(){ this.prototype=undefined; this.toString=undefined; this.hasOwnProperty=undefined; this.seven=7; this['constructor'] = undefined; this["4x"]=undefined }
function show(b){ for(var k in b) console.log(k, typeof b[k]); console.log(typeof b.toString, typeof b.hasOwnProperty, 'toString' in b, Object.keys(b).length); }
show(new B());show(new B());show(new B());
var b=new B(); b.toString=5; console.log(b.toString);
var o={valueOf:undefined,x:undefined}; console.log(typeof o.valueOf, typeof o['valueOf'], Object.keys(o).length);
function P(a){ this.z=undefined; if(a) this.y=a }; P.prototype.z=1; P.prototype.y=2; P.prototype.m=function(){ return this.z };
for(var i=0;i<30;i++){ var p=new P(i%3); if(p.z!==undefined||p.m()!==undefined||p.y!==(i%3||2)) console.log('wrong',i) }
class Q{ constructor(){ this.run=undefined } run(){ return 1 } } class R extends Q{ constructor(){ super() } } console.log(new Q().run, new R().run, new R().constructor===R);
console.log(new B().constructor);
