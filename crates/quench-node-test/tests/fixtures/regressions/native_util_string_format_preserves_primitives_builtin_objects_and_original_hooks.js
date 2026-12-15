'use strict';
const u=require('util'),out=[],hooks=[];
class Custom{toString(){hooks.push('custom');return 'custom-string'}}
globalThis.Custom=Custom;
const values=[undefined,null,true,false,0,-0,NaN,Infinity,1n,Symbol('x'),'str',{},[],[1,[2]],new Date(0),/abc/,new Number(3),new String('abc'),new Custom(),{[Symbol.toPrimitive](hint){hooks.push(hint);return 'primitive'}},{[Symbol.for('nodejs.util.inspect.custom')](){hooks.push('inspect');return 'inspected'}}];
for(const value of values)try{out.push(u.format('%s',value))}catch(e){out.push([e.name,e.message])}
for(const value of [new Date(0),new Date(NaN),new Number(3),new String('abc'),new Boolean(false),Object(2n),Object(Symbol('boxed'))]){
 value.extra={nested:1};Object.defineProperty(value,'hidden',{value:7});
 out.push(u.format('%s',value));
}
out.push(hooks);console.log(JSON.stringify(out));
