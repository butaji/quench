
            var constructorSetter = Object.getOwnPropertyDescriptor(Iterator.prototype,'constructor').set;
            var tagSetter = Object.getOwnPropertyDescriptor(Iterator.prototype,Symbol.toStringTag).set;
            var symbol = Symbol('field'), ordinary, derived, iterator = {}, binding;
            Object.defineProperty(Object.prototype,'get',{configurable:true,get() {$262.gc(); throw 'inherited get';}});
            try {
                class Ordinary {[symbol] = {rank:42}; plain = 43;}
                ordinary = new Ordinary();
                class Base {constructor() {return new Proxy({}, {defineProperty(object,key,descriptor) {
                    $262.gc(); object[key] = descriptor.value; return true;
                }});}}
                class Derived extends Base {entry = {rank:44};}
                derived = new Derived();
                constructorSetter.call(iterator,{rank:45}); tagSetter.call(iterator,'custom');
                (0,eval)('var internalRecordBinding = 46;'); binding = internalRecordBinding;
            } finally {delete Object.prototype.get; delete globalThis.internalRecordBinding;}
            print(ordinary[symbol].rank); print(ordinary.plain); print(derived.entry.rank);
            print(iterator.constructor.rank); print(iterator[Symbol.toStringTag]); print(binding);
            var descriptor = Object.getOwnPropertyDescriptor(iterator,'constructor');
            print(descriptor.writable); print(descriptor.enumerable); print(descriptor.configurable);
            
// expect: 42
// expect: 43
// expect: 44
// expect: 45
// expect: custom
// expect: 46
// expect: true
// expect: true
// expect: true
