
            class Base {constructor(value) {this.value = value;}}
            var factory = Function('Parent', 'return class Derived extends Parent { constructor(value) {super(value); this.extra = 1;} #private = 8; get twice() {return this.value * 2;} getPrivate() {return this.#private;} static marker() {return 42;} }');
            var Derived = factory(Base);
            var value = new Derived(21);
            print(value.twice);
            print(value.extra);
            print(value.getPrivate());
            print(Derived.marker());
            print(Derived.name);
            print(Object.getPrototypeOf(Derived) === Base);
            print(value instanceof Base);
            var Generator = (function*() {}).constructor;
            var generatorFactory = Generator('Parent', 'return class Derived extends Parent {field = 42;}');
            var Generated = generatorFactory(Base).next().value;
            print(new Generated().field);
            var Async = (async function() {}).constructor;
            Async('Parent', 'return class Derived extends Parent {field = 43;}')(Base).then(function(Generated) {print(new Generated().field);});
            var AsyncGenerator = (async function*() {}).constructor;
            AsyncGenerator('Parent', 'return class Derived extends Parent {field = 44;}')(Base).next().then(function(step) {print(new step.value().field);});
            
// expect: 42
// expect: 1
// expect: 8
// expect: 42
// expect: Derived
// expect: true
// expect: true
// expect: 42
// expect: 43
// expect: 44
