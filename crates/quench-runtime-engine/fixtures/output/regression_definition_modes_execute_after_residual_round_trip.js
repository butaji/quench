// forms: BinaryRoundTrip

            var calls = 0, savedDefine = Object.defineProperty;
            Object.defineProperty = function() {calls++; throw 'guest define';};
            var instance, literal;
            try {
                class Encoded {
                    #privateMethod() {return 41;}
                    method() {return this.#privateMethod() + 1;}
                    get value() {return this.stored;}
                    set value(next) {this.stored = next;}
                }
                instance = new Encoded(); instance.value = 43;
                literal = {get value() {return this.stored;}, set value(next) {this.stored = next;}};
                literal.value = 44;
            } finally {Object.defineProperty = savedDefine;}
            print(calls); print(instance.method()); print(instance.value); print(literal.value);
            var prototype = Object.getPrototypeOf(instance);
            var method = Object.getOwnPropertyDescriptor(prototype,'method');
            var accessor = Object.getOwnPropertyDescriptor(prototype,'value');
            var own = Object.getOwnPropertyDescriptor(literal,'value');
            print(method.writable); print(method.enumerable); print(method.configurable);
            print(typeof accessor.get); print(typeof accessor.set); print(accessor.enumerable);
            print(typeof own.get); print(typeof own.set); print(own.enumerable);
        
// expect: 0
// expect: 42
// expect: 43
// expect: 44
// expect: true
// expect: false
// expect: true
// expect: function
// expect: function
// expect: false
// expect: function
// expect: function
// expect: true
