
            for (var freeze of [false, true]) {
                var trace = [];
                var target = {alpha:42, beta:43};
                var proxy = new Proxy(target, {
                    preventExtensions(t) {$262.gc(); return Reflect.preventExtensions(t);},
                    ownKeys() {return ['al' + 'pha', 'be' + 'ta'];},
                    getOwnPropertyDescriptor(t,k) {$262.gc(); return Reflect.getOwnPropertyDescriptor(t,k);},
                    defineProperty(t,k,d) {$262.gc(); trace.push(k); return Reflect.defineProperty(t,k,d);}
                });
                print((freeze ? Object.freeze(proxy) : Object.seal(proxy)) === proxy);
                print(trace.join(','));
                print(freeze ? Object.isFrozen(proxy) : Object.isSealed(proxy));
                print(target.alpha + target.beta);
            }
            
// expect: true
// expect: alpha,beta
// expect: true
// expect: 85
// expect: true
// expect: alpha,beta
// expect: true
// expect: 85
