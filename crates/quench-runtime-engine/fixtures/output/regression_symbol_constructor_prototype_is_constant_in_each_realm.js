// forms: Specialized, Unspecialized, BinaryRoundTrip
var foreign=$262.createRealm().global;
for(var global of [globalThis,foreign]){
 var C=global.Symbol,proto=C.prototype,d=Object.getOwnPropertyDescriptor(C,'prototype');
 print(d.value===proto && !d.writable && !d.enumerable && !d.configurable);
 var g=Object.getOwnPropertyDescriptor(global,'Symbol');print(g.value===C && g.writable && !g.enumerable && g.configurable);
 var d=Object.getOwnPropertyDescriptor(proto,'constructor');print(d.value===C && d.writable && !d.enumerable && d.configurable);
 var replacement={};C.prototype=replacement;print(C.prototype===proto);
 try{(function(){'use strict';C.prototype=replacement;})();print(false);}catch(e){print(e instanceof TypeError);}
 print(Reflect.set(C,'prototype',replacement)===false && C.prototype===proto);
 print(Reflect.deleteProperty(C,'prototype')===false && C.prototype===proto);
 print(Reflect.defineProperty(C,'prototype',{value:proto})===true);
 for(var desc of [{value:replacement},{writable:true},{configurable:true},{enumerable:true},{get(){return proto;}}]){
  print(Reflect.defineProperty(C,'prototype',desc)===false);
  try{Object.defineProperty(C,'prototype',desc);print(false);}catch(e){print(e instanceof TypeError);}
 }
 var proxy=new Proxy(C,{get(){return replacement;}});try{proxy.prototype;print(false);}catch(e){print(e instanceof TypeError);}
 var proxy=new Proxy(C,{defineProperty(){return true;}});try{Reflect.defineProperty(proxy,'prototype',{value:replacement});print(false);}catch(e){print(e instanceof TypeError);}
 var sym=C('value'),wrapped=Object(sym);$262.gc();print(proto.valueOf.call(wrapped)===sym);
 proto.extra=17;print(proto.extra===17 && Object.isExtensible(proto));delete proto.extra;
 print(C.iterator===Symbol.iterator && C.toPrimitive===Symbol.toPrimitive);
}
print(Symbol.prototype!==foreign.Symbol.prototype && Symbol!==foreign.Symbol);

// repeat: 47 true
