
            var trace = [];
            var target = {answer:42};
            var sealed = new Proxy(target, {
                preventExtensions(t) {trace.push('prevent'); return Reflect.preventExtensions(t);},
                ownKeys(t) {trace.push('keys'); return Reflect.ownKeys(t);},
                getOwnPropertyDescriptor() {throw 'unexpected descriptor read';},
                defineProperty(t, k, d) {trace.push('define:' + k + ':' + Object.keys(d)); Object.setPrototypeOf(d, null); return Reflect.defineProperty(t, k, d);}
            });
            print(Object.seal(sealed) === sealed);
            print(trace.join(';'));
            trace = [];
            target = {answer:43, get accessor() {return 44;}};
            var frozen = new Proxy(target, {
                preventExtensions(t) {trace.push('prevent'); return Reflect.preventExtensions(t);},
                ownKeys(t) {trace.push('keys'); return Reflect.ownKeys(t);},
                getOwnPropertyDescriptor(t, k) {trace.push('get:' + k); var d = Reflect.getOwnPropertyDescriptor(t, k); Object.setPrototypeOf(d, null); return d;},
                defineProperty(t, k, d) {trace.push('define:' + k + ':' + Object.keys(d)); Object.setPrototypeOf(d, null); return Reflect.defineProperty(t, k, d);}
            });
            var poisonValue = {get() {throw 'inherited descriptor value';}, configurable:true};
            var poisonGet = {get() {throw 'inherited descriptor getter';}, configurable:true};
            Object.setPrototypeOf(poisonGet, null);
            Object.defineProperty(Object.prototype, 'value', poisonValue);
            Object.defineProperty(Object.prototype, 'get', poisonGet);
            print(Object.freeze(frozen) === frozen);
            delete Object.prototype.value;
            delete Object.prototype.get;
            print(trace.join(';'));
            print(target.answer);
            print(target.accessor);
            print(Object.isFrozen(target));
            
// expect: true
// expect: prevent;keys;define:answer:configurable
// expect: true
// expect: prevent;keys;get:answer;define:answer:writable,configurable;get:accessor;define:accessor:configurable
// expect: 43
// expect: 44
// expect: true
