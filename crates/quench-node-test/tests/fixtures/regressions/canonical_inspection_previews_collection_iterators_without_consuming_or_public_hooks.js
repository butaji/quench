// flags: --expose-internals --no-warnings
const inspect=require('node:util').inspect,{previewEntries}=require('internal/test/binding').internalBinding('util'),out=[];
const map=new Map([['a',1],['b',2],['c',3]]),set=new Set(['a','b','c']);
for(const value of [map,set,map.keys(),map.values(),map.entries(),set.values(),set.entries()]){
 if(typeof value.next==='function')value.next();
 const first=previewEntries(value),second=previewEntries(value,undefined);out.push([first,second,inspect(value)]);
 if(typeof value.next==='function')out.push(value.next());
}
const iterator=map.entries();iterator.next();map.delete('b');map.set('d',4);out.push(previewEntries(iterator),iterator.next());
map.clear();map.set('z',9);out.push(previewEntries(iterator),iterator.next(),iterator.next(),previewEntries(iterator,true));
const key={k:1},value={v:2},wm=new WeakMap([[key,value]]),ws=new WeakSet([key]);out.push(previewEntries(wm),previewEntries(ws),inspect(wm,{showHidden:true}),inspect(ws,{showHidden:true}));
for(const value of [undefined,null,{},[],[1].values(),new Proxy(map,{})])out.push(previewEntries(value,true)===undefined);
const original=Map.prototype.entries;Map.prototype.entries=()=>{throw Error('public entries')};try{out.push(previewEntries(map),inspect(map))}finally{Map.prototype.entries=original}
console.log(JSON.stringify(out));
