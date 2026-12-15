const savedStringify=JSON.stringify;
for(const [owner,key] of [[Array.prototype,'slice'],[Array.prototype,'shift'],[Array.prototype,'unshift'],[Array.prototype,'push'],[Array.prototype,'map'],[Object,'hasOwn'],[Object,'entries'],[Reflect,'apply'],[String.prototype,'charAt'],[String.prototype,'startsWith'],[String.prototype,'includes'],[String.prototype,'indexOf'],[String.prototype,'slice']]){
Object.defineProperty(owner,key,{value(){throw Error('guest intrinsic '+key)},configurable:false,writable:false});
}
const parse=require('node:util').parseArgs;
const result=parse({args:['-abx','--no-flag','--','pos'],options:{alpha:{type:'boolean',short:'a'},beta:{type:'string',short:'b'},flag:{type:'boolean'}},allowNegative:true,allowPositionals:true,tokens:true});
process.stdout.write(savedStringify({name:parse.name,length:parse.length,prototype:Object.hasOwnProperty.call(parse,'prototype'),result})+'\n');
