
            var stringify = Function.prototype.toString;
            for (var constructor of [Number, String]) {
                print(constructor.name);
                print(constructor.prototype.constructor === constructor);
                var descriptor = Object.getOwnPropertyDescriptor(constructor, 'name');
                print(!descriptor.writable && !descriptor.enumerable && descriptor.configurable);
                var source = stringify.call(constructor);
                Object.defineProperty(constructor, 'name', {get() { throw 'must not read name'; }});
                print(stringify.call(constructor) === source);
            }
            
// expect: Number
// expect: true
// expect: true
// expect: true
// expect: String
// expect: true
// expect: true
// expect: true
