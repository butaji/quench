
                function setLength(array, value) {'use strict'; array.length = value;}
                for (var initial of [0, 3]) {
                    var array = Object.preventExtensions(Array(initial));
                    setLength(array, initial); print(array.length);
                    setLength(array, 0); print(array.length);
                    setLength(array, 5); print(array.length);
                    print(Object.hasOwn(array, 'length'));
                    print(Object.getOwnPropertyDescriptor(array, 'length').configurable);
                }
                var array = Object.freeze([]), conversions = 0;
                try {setLength(array, 0);} catch (error) {print(error instanceof TypeError);}
                try {setLength(array, {valueOf() {conversions++; return 0;}});}
                catch (error) {print(error instanceof TypeError);}
                print(conversions); print(Reflect.set(array, 'length', 0));
                print(Reflect.defineProperty(array, 'length', {value: 0}));
                var prototype = Object.freeze([]), child = [];
                Object.setPrototypeOf(child, prototype);
                setLength(child, 2); print(child.length); print(Reflect.set(child, 'length', 3));
                print(child.length);
                var sealed = Object.seal([1, 2, 3]);
                setLength(sealed, 5); print(sealed.length);
                try {setLength(sealed, 0);} catch (error) {print(error instanceof TypeError);}
                print(sealed.length); print(sealed[2]);
                function args() {var value = arguments; Object.preventExtensions(value); setLength(value, 0); print(value.length);}
                args(1, 2);
            
// expect: 0
// expect: 0
// expect: 5
// expect: true
// expect: false
// expect: 3
// expect: 0
// expect: 5
// expect: true
// expect: false
// expect: true
// expect: true
// expect: 0
// expect: false
// expect: true
// expect: 2
// expect: true
// expect: 3
// expect: 5
// expect: true
// expect: 3
// expect: 3
// expect: 0
