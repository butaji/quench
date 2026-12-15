
var target = new Int32Array(1); $262.detachArrayBuffer(target.buffer);
try { target.set(null, {valueOf(){throw 'offset';}}); } catch(e){print(e);}
try { target.set([], -1); } catch(e){print(e instanceof RangeError);}
try { target.set([], Infinity); } catch(e){print(e instanceof TypeError);}
var target = new Int32Array(1), order=[];
try { target.set({get length(){order.push('length');throw 'source';}}, Infinity); } catch(e){print(e);}
print(order.join(','));
var source = new Int32Array(0); $262.detachArrayBuffer(source.buffer);
try { new Int32Array(1).set(source, Infinity); } catch(e){print(e instanceof TypeError);}
var target = new Int32Array(2), order=[];
target.set({get length(){$262.detachArrayBuffer(target.buffer);return 2;}, get 0(){order.push('get0');return {valueOf(){order.push('convert0');return 1;}};}, get 1(){order.push('get1');return {valueOf(){order.push('convert1');return 2;}};}});
print(order.join(','));
var target = new Int32Array(1);
try {target.set(null, {valueOf(){$262.gc();return 0;}});} catch(e){print(e instanceof TypeError);}
var target = new Uint8Array(3);
target.set(Object.create({get length(){$262.gc();return 2;}, get 0(){$262.gc();return 7;}, get 1(){$262.gc();return 8;}}), {valueOf(){$262.gc();return 1;}});
print(target.join(','));
try {Uint8Array.prototype.set.call({}, [], {valueOf(){throw 'offset';}});} catch(e){print(e instanceof TypeError);}
var source = new Int32Array(1), target=new Int32Array(1);
try {target.set(source, {valueOf(){$262.detachArrayBuffer(source.buffer);return -1;}});} catch(e){print(e instanceof RangeError);}
var target = new Int32Array(1);
try {target.set({get length(){throw 'length';}}, {valueOf(){$262.detachArrayBuffer(target.buffer);return 0;}});} catch(e){print(e instanceof TypeError);}
var target = new Uint8Array(new ArrayBuffer(2).transferToImmutable()), order=[];
try {target.set({get length(){order.push('length');return 0;}}, {valueOf(){order.push('offset');return 0;}});} catch(e){print(e instanceof TypeError);}
print(order.length);
// expect: offset
// expect: true
// expect: true
// expect: source
// expect: length
// expect: true
// expect: get0,convert0,get1,convert1
// expect: true
// expect: 0,7,8
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
