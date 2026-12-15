
            var constructors = [ArrayBuffer, SharedArrayBuffer, DataView];
            var prototypes = constructors.map(function(Constructor) {return Constructor.prototype;});
            var buffer = new ArrayBuffer(8);
            var reads = 0;
            for (var name of ['ArrayBuffer', 'SharedArrayBuffer', 'DataView']) {
                Object.defineProperty(globalThis, name, {configurable: true, get() {reads++; $262.gc(); throw 'global getter';}});
            }
            function Target() {}
            Target.prototype = null;
            for (var index = 0; index < constructors.length; index++) {
                var args = index === 2 ? [buffer] : [8];
                var result = Reflect.construct(constructors[index], args, Target);
                print(Object.getPrototypeOf(result) === prototypes[index]);
                print(result.byteLength);
            }
            print(new constructors[2](buffer).byteLength);
            print(reads);
            
// expect: true
// expect: 8
// expect: true
// expect: 8
// expect: true
// expect: 8
// expect: 8
// expect: 0
