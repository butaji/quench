
            for (var freeze of [false, true]) {
                var target = {alpha:42, beta:43};
                Object.defineProperty(target, 'alpha', {configurable:false, writable:!freeze});
                Object.preventExtensions(target);
                var trace = [];
                var proxy = new Proxy(target, {
                    isExtensible(t) {$262.gc(); trace.push('extensible'); return Reflect.isExtensible(t);},
                    ownKeys(t) {$262.gc(); trace.push('keys'); return Reflect.ownKeys(t);},
                    getOwnPropertyDescriptor(t,k) {$262.gc(); trace.push(k); delete t.beta; return Reflect.getOwnPropertyDescriptor(t,k);}
                });
                print(freeze ? Object.isFrozen(proxy) : Object.isSealed(proxy));
                print(trace.join(','));
                target = {alpha:42, beta:43};
                trace = [];
                proxy = new Proxy(target, {
                    defineProperty(t,k,d) {$262.gc(); trace.push(k); delete t.beta; return Reflect.defineProperty(t,k,d);}
                });
                try {print((freeze ? Object.freeze(proxy) : Object.seal(proxy)) === proxy);}
                catch (error) {print(error instanceof TypeError);}
                print(trace.join(','));
                print(Object.isExtensible(target));
                print(Object.getOwnPropertyDescriptor(target, 'alpha').configurable);
                print('beta' in target);
            }
            var extensible = new Proxy({}, {ownKeys() {throw 'unexpected ownKeys';}});
            print(Object.isFrozen(extensible));
            print(Object.isSealed(extensible));
            
// expect: true
// expect: extensible,keys,alpha,beta
// expect: true
// expect: alpha,beta
// expect: false
// expect: false
// expect: false
// expect: true
// expect: extensible,keys,alpha,beta
// expect: true
// expect: alpha
// expect: false
// expect: false
// expect: false
// expect: false
// expect: false
