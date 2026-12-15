// forms: Specialized, Unspecialized, BinaryRoundTrip
var log=[], symbol=Symbol('slot'), key={ [Symbol.toPrimitive]() {log.push('key');return 'computed';} }; class Base {static base=7;}
class C extends Base {
 static before=log.push('before');
 static accessor x=(log.push('x'),11);
 static accessor empty;
 static accessor [key]=(log.push('computed'),super.base);
 static accessor [symbol]=19;
 static accessor #private=23;
 static accessor evaluated=eval('super.base + this.x');
 static read(){return this.#private;} static write(v){this.#private=v;}
 static {log.push(this.x+this.computed+this.read());}
 static after=log.push('after');
}

print(log.join('|'));
print(C.x === 11); print(C.empty === undefined); print(C.computed === 7); print(C[symbol] === 19); print(C.read() === 23); print(C.evaluated === 18);
C.x=31; C.write(37); print(C.x===31); print(C.read()===37);
var descriptor=Object.getOwnPropertyDescriptor(C,'x');
print(descriptor.enumerable===false); print(descriptor.configurable===true); print(descriptor.get.name==='get x'); print(descriptor.set.name==='set x'); print(descriptor.get.length===0); print(descriptor.set.length===1);
try {descriptor.get.call({});print(false);}catch(e){print(e instanceof TypeError);}
try {descriptor.set.call({},1);print(false);}catch(e){print(e instanceof TypeError);}
class D extends C {};
try {D.x;print(false);}catch(e){print(e instanceof TypeError);}
print(Object.getOwnPropertyNames(C).includes('private')===false);
var classes=[];
for(var i=0;i<2;i++) { class Local { static accessor value=i; } classes.push(Local); }
$262.gc(); print(classes[0].value===0); print(classes[1].value===1); classes[0].value=41; print(classes[1].value===1);
class Names {
 static accessor plain=function(){};
 static accessor [symbol]=()=>{};
 static accessor #secret=function(){};
 static read(){return this.#secret.name;}
 accessor [symbol]=function(){};
}
print(Names.plain.name==='plain'); print(Names[symbol].name==='[slot]'); print(Names.read()==='#secret'); print(new Names()[symbol].name==='[slot]');

// expect: key|before|x|computed|41|after
// repeat: 25 true
