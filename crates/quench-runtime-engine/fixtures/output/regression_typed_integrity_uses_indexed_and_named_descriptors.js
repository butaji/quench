
for(var op of ['seal','freeze']) for(var length of [0,1]) {
 var t=new Int32Array(length), symbol=Symbol();t.extra=1;t[symbol]=2;
 var result='ok';try{Object[op](t);}catch(e){result=e.name;}
 var d=Object.getOwnPropertyDescriptor(t,'extra'), s=Object.getOwnPropertyDescriptor(t,symbol);
 print([op,length,result,Object.isExtensible(t),Object.isSealed(t),Object.isFrozen(t),d.configurable,d.writable,s.configurable].join(','));
 if(length) print(Object.getOwnPropertyDescriptor(t,'0').configurable);
}
for(var op of ['seal','freeze']){
 var t=new Int32Array(new ArrayBuffer(0,{maxByteLength:8}));
 try{Object[op](t);}catch(e){print(e instanceof TypeError);}
 print(Object.isExtensible(t));print(Reflect.preventExtensions(t));
}
var t=new Int32Array(1);t.extra=3;$262.detachArrayBuffer(t.buffer);Object.freeze(t);
print(Object.isFrozen(t));print(Object.isSealed(t));print(Object.getOwnPropertyDescriptor(t,'extra').writable);
var t=new Int32Array(0), symbol=Symbol(); t[symbol]=4;Object.seal(t);
print(Object.getOwnPropertyDescriptor(t,symbol).configurable);print(Object.isFrozen(t));
Object.freeze(t);print(Object.getOwnPropertyDescriptor(t,symbol).writable);print(Object.isFrozen(t));

// expect: seal,0,ok,false,true,false,false,true,false
// expect: seal,1,TypeError,false,false,false,true,true,true
// expect: true
// expect: freeze,0,ok,false,true,true,false,false,false
// expect: freeze,1,TypeError,false,false,false,true,true,true
// repeat: 3 true
// expect: false
// expect: true
// expect: true
// expect: false
// expect: true
// expect: true
// repeat: 4 false
// expect: true
