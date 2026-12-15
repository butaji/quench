
            function throws(read) { try { read(); print(false); } catch(e) { print(e instanceof TypeError); } }
            var object = {method() {}, get value() {}, set value(x) {}, async asyncMethod() {}, *generatorMethod() {}};
            var descriptor = Object.getOwnPropertyDescriptor(object, 'value');
            var functions = [object.method, descriptor.get, descriptor.set, object.asyncMethod, object.generatorMethod,
              () => {}, async function() {}, function*() {}, class {}, function() {}.bind(),
              Function, Array, Function.prototype.bind, Object.getOwnPropertyDescriptor];
            for (var f of functions) { throws(() => f.caller); throws(() => f.arguments); }
            var home = object.method;
            Object.setPrototypeOf(home, {get caller() { print(this === home); return 7; }});
            print(home.caller);
            var native = Object.getOwnPropertyDescriptor;
            Object.setPrototypeOf(native, {caller: 11}); print(native.caller);
            Object.defineProperty(object.generatorMethod, 'caller', {value: 13}); print(object.generatorMethod.caller);
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 7
// expect: 11
// expect: 13
