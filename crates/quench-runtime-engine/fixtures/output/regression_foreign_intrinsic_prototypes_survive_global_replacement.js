
            var foreign = $262.createRealm();
            var objectPrototype = foreign.global.Object.prototype;
            var arrayPrototype = foreign.global.Array.prototype;
            var regexpPrototype = foreign.global.RegExp.prototype;
            var functionPrototype = foreign.global.Function.prototype;
            foreign.evalScript('globalThis.Target = function Target() {}; Target.prototype = null;');
            var Target = foreign.global.Target;
            var reads = 0;
            for (var name of ['Object', 'Array', 'RegExp', 'Function']) {
                Object.defineProperty(foreign.global, name, {configurable: true, get() {reads++; $262.gc(); return {prototype: {}};}});
            }
            $262.gc();
            print(Object.getPrototypeOf(new Target()) === objectPrototype);
            print(Object.getPrototypeOf(Reflect.construct(Array, [], Target)) === arrayPrototype);
            print(Object.getPrototypeOf(Reflect.construct(RegExp, [], Target)) === regexpPrototype);
            foreign.evalScript('globalThis.fresh = function fresh() {};');
            print(Object.getPrototypeOf(foreign.global.fresh) === functionPrototype);
            print(Object.getPrototypeOf(foreign.global.fresh.prototype) === objectPrototype);
            print(reads);
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
