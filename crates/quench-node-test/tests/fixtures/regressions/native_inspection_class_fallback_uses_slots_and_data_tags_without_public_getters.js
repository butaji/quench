// flags: --expose-internals --no-warnings
const {getConstructorName}=require('internal/test/binding').internalBinding('util'),out=[];let calls=0;
const plain=Object.create(null),tagged=Object.create(null),accessor=Object.create(null),ownConstructor={};
Object.defineProperty(tagged,Symbol.toStringTag,{value:'Tagged'});Object.defineProperty(accessor,Symbol.toStringTag,{get(){calls++;throw Error('tag getter')}});
Object.defineProperty(ownConstructor,'constructor',{get(){calls++;throw Error('constructor getter')}});
const array=[],map=new Map(),typed=new Uint16Array(1);for(const v of [array,map,typed])Object.setPrototypeOf(v,null);
const original=globalThis.Symbol;globalThis.Symbol=function(){throw Error('public Symbol')};
try{for(const v of [plain,tagged,accessor,ownConstructor,array,map,typed])out.push(getConstructorName(v))}finally{globalThis.Symbol=original}
out.push(calls);console.log(JSON.stringify(out));
