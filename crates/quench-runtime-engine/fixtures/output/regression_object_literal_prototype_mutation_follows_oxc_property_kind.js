// forms: Specialized, Unspecialized, BinaryRoundTrip
var __proto__='shorthand';
var values=[{__proto__(){}},{'__proto__'(){}},{*__proto__(){}},{async __proto__(){}},{async *__proto__(){}},{['__proto__'](){}},{*['__proto__'](){}},{__proto__},{['__proto__']:null},{__proto__:null},{'__proto__':null},{__proto__:17}];
for(var i=0;i<values.length;i++){var o=values[i],own=i<9;print(Object.getPrototypeOf(o)===(i===9 || i===10?null:Object.prototype) && Object.hasOwn(o,'__proto__')===own);}
for(var i=0;i<7;i++){var f=values[i].__proto__,d=Object.getOwnPropertyDescriptor(values[i],'__proto__');print(f.name==='__proto__' && d.writable && d.enumerable && d.configurable);try{new f;print(false);}catch(e){print(e instanceof TypeError);}}
var o={__proto__:null,__proto__(){return 13;},extra:17};print(Object.getPrototypeOf(o)===null && o.__proto__()===13 && o.extra===17);
var o={__proto__(){return 19;},__proto__:null};print(Object.getPrototypeOf(o)===null && o.__proto__()===19);
var o={get __proto__(){return 23;},set __proto__(v){this.value=v;},__proto__:null};var d=Object.getOwnPropertyDescriptor(o,'__proto__');o.__proto__=29;print(Object.getPrototypeOf(o)===null && o.__proto__===23 && o.value===29 && typeof d.get==='function' && typeof d.set==='function');
var o={['__proto__']:null,extra:17};print(Object.getPrototypeOf(o)===Object.prototype && Object.hasOwn(o,'__proto__') && o.__proto__===null && o.extra===17);
var o={__proto__,extra:19};print(Object.getPrototypeOf(o)===Object.prototype && o.__proto__==='shorthand' && o.extra===19);
var prototype={value:31}, o={__proto__:prototype,__proto__(){return super.value;}};print(o.__proto__()===31 && Object.getPrototypeOf(o)===prototype);Object.setPrototypeOf(o,{value:37});print(o.__proto__()===37);
var log=[],key={toString(){log.push('key');$262.gc();return '__proto__';}};var o={[key]:(log.push('value'),$262.gc(),41),__proto__:(log.push('prototype'),null)};print(log.join('|')==='key|value|prototype' && o.__proto__===41 && Object.getPrototypeOf(o)===null);
var o={...{['__proto__']:43}};print(Object.getPrototypeOf(o)===Object.prototype && o.__proto__===43 && Object.hasOwn(o,'__proto__'));
var o=JSON.parse('{"__proto__":47}');print(Object.getPrototypeOf(o)===Object.prototype && o.__proto__===47);
for(var source of ['({__proto__(){return 53;},__proto__:null})','({__proto__:null,*__proto__(){yield 59;}})']){var o=eval(source),f=Function('return '+source)();print(Object.getPrototypeOf(o)===null && Object.getPrototypeOf(f)===null && Object.hasOwn(o,'__proto__') && Object.hasOwn(f,'__proto__'));}
try{Function('return {__proto__:null,"__proto__":null}');print(false);}catch(e){print(e instanceof SyntaxError);}

// repeat: 39 true
