// forms: Specialized, Unspecialized, BinaryRoundTrip
var hook=Date.prototype[Symbol.toPrimitive], d=new Date(123), seen=[];
Object.defineProperty(d,Symbol.toPrimitive,{configurable:true,value:function(h){seen.push(h);$262.gc();return h==='default'?7:h==='number'?11:'text';}});
print(0+d===7);print(d==7);print(Number(d)===11);print(String(d)==='text');print(seen.join('|')==='default|default|number|string');
delete d[Symbol.toPrimitive];print(0+d==='0'+d.toString());print(Number(d)===123);
for(var absent of [undefined,null]){
 Object.defineProperty(d,Symbol.toPrimitive,{configurable:true,value:absent});
 var log=[];d.valueOf=function(){log.push('valueOf');$262.gc();return 17;};d.toString=function(){log.push('toString');$262.gc();return 'text';};
 print(0+d===17 && log.join('|')==='valueOf');log=[];print(String(d)==='text' && log.join('|')==='toString');
 d.valueOf=function(){log.push('valueOf');$262.gc();return {};};log=[];print(0+d==='0text' && log.join('|')==='valueOf|toString');
}
delete d[Symbol.toPrimitive];delete d.valueOf;delete d.toString;delete Date.prototype[Symbol.toPrimitive];
print(0+d===123);print(d==123);print(String(d)===d.toString());print(0+new Date(NaN)!==0+new Date(NaN));
var log=[], object={valueOf(){log.push('valueOf');$262.gc();return 19;},toString(){log.push('toString');$262.gc();return 'text';}};
print(hook.call(object,'default')==='text' && log.join('|')==='toString');log=[];print(hook.call(object,'number')===19 && log.join('|')==='valueOf');
object[Symbol.toPrimitive]=function(){throw 'must not be used';};log=[];print(hook.call(object,'string')==='text' && log.join('|')==='toString');
for(var hint of [undefined,null,1,{},'invalid']){try{hook.call(object,hint);print(false);}catch(e){print(e instanceof TypeError);}}
for(var receiver of [undefined,null,1,'text',true]){try{hook.call(receiver,'default');print(false);}catch(e){print(e instanceof TypeError);}}
var log=[], proxy=new Proxy(Object.create(null),{get(t,k,r){log.push(k);$262.gc();return undefined;}});
try{0+proxy;print(false);}catch(e){print(e instanceof TypeError && log.length===3 && log[0]===Symbol.toPrimitive && log[1]==='valueOf' && log[2]==='toString');}
var log=[], reason={}, date=new Date(0);Object.defineProperty(date,Symbol.toPrimitive,{get(){log.push('hook');$262.gc();throw reason;}});
try{0+date;print(false);}catch(e){print(e===reason && log.join('|')==='hook');}

// repeat: 32 true
