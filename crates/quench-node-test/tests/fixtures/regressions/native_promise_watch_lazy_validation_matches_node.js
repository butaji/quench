const fs=require('fs/promises'),assert=require('assert');
(async()=>{const result=[];
for(const [file,options] of [[1,{}],['.',1],['.',null],['.',[]],['.',{persistent:1}],['.',{recursive:1}],['.',{encoding:1}],['.',{signal:1}],['.',{maxQueue:'silly'}],['.',{maxQueue:1.5}],['.',{maxQueue:Infinity}],['.',{maxQueue:9007199254740992}],['.',{overflow:1}],['.',{overflow:'bad'}],['.',{ignore:123}],['.',{ignore:''}]]){
let iterator;assert.doesNotThrow(()=>{iterator=fs.watch(file,options);});try{await iterator.next();assert.fail('expected error');}catch(error){result.push([error.name,error.code,error.message]);}}
console.log(JSON.stringify(result));})();
