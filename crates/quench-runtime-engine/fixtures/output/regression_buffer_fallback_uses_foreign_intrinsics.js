
            var foreign = $262.createRealm();
            var names = ['ArrayBuffer', 'SharedArrayBuffer', 'DataView'];
            var constructors = [ArrayBuffer, SharedArrayBuffer, DataView];
            var prototypes = names.map(function(name) {return foreign.global[name].prototype;});
            foreign.evalScript('globalThis.Target = function Target() {}; Target.prototype = null;');
            var buffer = new ArrayBuffer(8);
            var reads = 0;
            for (var name of names) {
                Object.defineProperty(foreign.global, name, {configurable: true, get() {reads++; $262.gc(); throw 'foreign getter';}});
            }
            $262.gc();
            for (var index = 0; index < constructors.length; index++) {
                var result = Reflect.construct(constructors[index], index === 2 ? [buffer] : [8], foreign.global.Target);
                print(Object.getPrototypeOf(result) === prototypes[index]);
                print(result.byteLength);
            }
            print(reads);
            
// expect: true
// expect: 8
// expect: true
// expect: 8
// expect: true
// expect: 8
// expect: 0
