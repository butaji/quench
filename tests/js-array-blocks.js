// Plain arrays move as blocks: holes, inherited indexes, own species, subclasses and changed iterators must behave as before.
const o=[];const show=x=>o.push(JSON.stringify(x)+':'+x.length+':'+Object.keys(x).join());
const h=[1,,3,,5];show(h.slice(0,4));show(h.concat([6,,8],9,[[1]]));show(Array.from(h));show([...h]);show([1,,3,4].reverse());show([,2,3].reverse());show([1,2,3].reverse());
const big=[];for(let i=0;i<300;i++)big.push(i);show(big.slice(-3));show(big.slice(290,1000));show(big.slice(5,2));o.push(big.concat(big,big).length);let g=[];for(let i=0;i<50;i++)g=g.concat([i,i]);o.push(g.length,g[99]);
show(big.slice(0,4).splice(1,2));const s=[1,2,3];show(s.slice().concat());s.length=5;show(s.slice());show(s.concat([1]));
class A extends Array{};const a=A.from([1,2,3]);o.push(a instanceof A,a.length,a.slice(1) instanceof A,a.concat([4,5]).length);
class F extends Array{static get [Symbol.species](){return function(n){return Object.freeze([1])}}};try{F.from([1,2]).slice(0,2);o.push('no')}catch(e){o.push(e.name)}
const d={length:3,0:'a',2:'c'};show(Array.prototype.slice.call(d));show(Array.prototype.concat.call([],d,d).length?[1]:[]);show(Array.from(d));
Array.prototype[1]='P';show(h.slice(0,3));show([1,,3].reverse());show(h.concat(h));show(Array.from([1,,3]));delete Array.prototype[1];
const w=[1,2,3];w[Symbol.iterator]=function*(){yield 9};show(Array.from(w));show([...w]);
const it=Array.prototype[Symbol.iterator];Array.prototype[Symbol.iterator]=function*(){yield 7;yield 8};show(Array.from([1]));show([...[1]]);Array.prototype[Symbol.iterator]=it;show(Array.from([1]));show(Array.from([1,2],x=>x*2));
const fz=Object.freeze([3,2,1]);show(fz.slice());try{fz.reverse();o.push('no')}catch(e){o.push(e.name)}const m=[1,2,3];m.x=1;show(m.slice(1));show(m.reverse());const sp=[];sp[5000000]=1;o.push(sp.slice(4999999).length,sp.concat([1]).length);const self=[1,2];show(self.concat(self,self));
for(const x of [0.1,1234.5,1e21,1e-7,1.5e-7,123456789012345680000,0.000001,5e-324,1.7976931348623157e308,100.25,4.35,0.1+0.2,2/3,1e15,1e14+0.5,123456789.125,-0.5,-1e-9,4503599627370497.5,9007199254740993,1.005,1e22,33.33,1e100])o.push(String(x),x.toExponential(),JSON.stringify(x));
console.log(o.join('\n'));
