
            var foreign = $262.createRealm();
            foreign.evalScript('globalThis.kinds = [Function, (async function() {}).constructor, (function*() {}).constructor, (async function*() {}).constructor]; globalThis.Target = function Target() {};');
            var constructors = [Function, (async function() {}).constructor, (function*() {}).constructor, (async function*() {}).constructor];
            var prototypes = foreign.global.kinds.map(function(Constructor) {return Constructor.prototype;});
            var reads = 0;
            for (var name of ['Function', 'AsyncFunction', 'GeneratorFunction', 'AsyncGeneratorFunction']) {
                Object.defineProperty(foreign.global, name, {configurable: true, get() {reads++; $262.gc(); return {prototype: {}};}});
            }
            for (var index = 0; index < constructors.length; index++) {
                var targetReads = 0;
                var target = new Proxy(foreign.global.Target, {get(object, key, receiver) {
                    if (key === 'prototype') {targetReads++; $262.gc(); return null;}
                    return Reflect.get(object, key, receiver);
                }});
                var result = Reflect.construct(constructors[index], ['return 42'], target);
                print(Object.getPrototypeOf(result) === prototypes[index]);
                print(targetReads);
            }
            print(reads);
            for (var Constructor of constructors) {
                var marker = {};
                var target = new Proxy(function Target() {}, {get(object, key, receiver) {
                    if (key === 'prototype') {$262.gc(); throw marker;}
                    return Reflect.get(object, key, receiver);
                }});
                try {Reflect.construct(Constructor, ['return 42'], target); print(false);}
                catch (error) {print(error === marker);}
            }
            
// expect: true
// expect: 1
// expect: true
// expect: 1
// expect: true
// expect: 1
// expect: true
// expect: 1
// expect: 0
// expect: true
// expect: true
// expect: true
// expect: true
