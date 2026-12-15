
            var reads = 0;
            var Current = class First {};
            Object.defineProperty(globalThis, 'Parent', {configurable: true, get() {reads++; $262.gc(); return Current;}});
            var factory = Function('return class Derived extends Parent {field = 42; static value = 7;}');
            print(reads);
            Current = class Second {};
            var Derived = factory();
            print(reads);
            print(Object.getPrototypeOf(Derived) === Current);
            print(new Derived().field);
            print(Derived.value);
            print(Derived.name);
            try {Derived(); print(false);} catch (error) {print(error instanceof TypeError);}
            var Missing = Function('return class Derived extends MissingParent {}');
            print(typeof Missing);
            try {Missing(); print(false);} catch (error) {print(error instanceof ReferenceError);}
            try {Function('return class Derived extends Object { missing('); print(false);}
            catch (error) {print(error instanceof SyntaxError);}
            
// expect: 0
// expect: 1
// expect: true
// expect: 42
// expect: 7
// expect: Derived
// expect: true
// expect: function
// expect: true
// expect: true
