
            var OriginalObject = Object, OriginalArray = Array, OriginalRegExp = RegExp;
            var objectPrototype = Object.prototype, arrayPrototype = Array.prototype, regexpPrototype = RegExp.prototype;
            var reads = 0;
            for (var name of ['Object', 'Array', 'RegExp']) {
                OriginalObject.defineProperty(globalThis, name, {configurable: true, get() {reads++; $262.gc(); return {prototype: {}};}});
            }
            function Target() {}
            Target.prototype = null;
            print(OriginalObject.getPrototypeOf(new Target()) === objectPrototype);
            print(OriginalObject.getPrototypeOf(Reflect.construct(OriginalArray, [], Target)) === arrayPrototype);
            print(OriginalObject.getPrototypeOf(Reflect.construct(OriginalRegExp, [], Target)) === regexpPrototype);
            print(OriginalObject.getPrototypeOf(new AggregateError([]).errors) === arrayPrototype);
            print(reads);
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
