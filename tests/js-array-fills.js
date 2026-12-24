// A write to a new place of an array: holes, fixed lengths, frozen arrays, inherited indexes, setters and proxies on the way.
const out=[],put=(a,k,v)=>{"use strict";try{a[k]=v}catch(e){return e.name}return a.length+":"+a[k]};
for(let r=0;r<3000;r++){const a=[];for(let k=0;k<20;k++)a[k]=k;a.length=5;a[7]=1;if(r==2999)out.push(a.join(),a.length);}
const h=new Array(8);out.push(put(h,3,1),put(h,3,2),put(h,-1,3),put(h,7,4),put(h,8,5),put(h,900,6),Object.keys(h).join());
class S extends Array{} const s=new S(6);out.push(put(s,2,"s"),s instanceof S);const f=Object.freeze([1,,3]);out.push(put(f,1,9));const pe=Object.preventExtensions([1,,3]);out.push(put(pe,1,9),put(pe,0,9));
const nl=[1,,3];Object.defineProperty(nl,"length",{writable:false});out.push(put(nl,1,9),put(nl,5,9));
Array.prototype[4]="p";const g=new Array(8);out.push(put(g,4,"own"),put(g,5,1));delete Array.prototype[4];
Object.defineProperty(Object.prototype,"6",{set(v){out.push("set "+v)},get(){return"get"},configurable:true});out.push(put(new Array(8),6,"x"));delete Object.prototype[6];out.push(put(new Array(8),6,"y"));
const np=new Array(4);Object.setPrototypeOf(np,null);out.push(put(np,1,"n"));const pp=new Array(4);Object.setPrototypeOf(pp,new Proxy([],{set(t,k,v,r){out.push("trap "+k);return Reflect.set(t,k,v,r)}}));out.push(put(pp,1,"q"));console.log(out.join("\n"));
