
            var target = {};
            var proxy = new Proxy(target, {get defineProperty() {
                $262.gc(); return function(target, key, descriptor) {
                    $262.gc(); print(Reflect.ownKeys(descriptor).join(','));
                    print(descriptor.value.rank);
                    print(typeof key === 'symbol');
                    Object.defineProperty(target, key, descriptor);
                    return true;
                };
            }});
            print(Reflect.defineProperty(proxy, {[Symbol.toPrimitive]() {$262.gc(); return Symbol('entry');}},
                {enumerable:true, configurable:true, get value() {$262.gc(); return {rank:45};},
                    get writable() {$262.gc(); return true;}}));
            print(target[Object.getOwnPropertySymbols(target)[0]].rank);
            var realm = $262.createRealm();
            var descriptor = realm.global.Object.getOwnPropertyDescriptor({answer:46}, 'answer');
            print(Object.getPrototypeOf(descriptor) === realm.global.Object.prototype);
            print(descriptor.value);
            var revocable = Proxy.revocable({rank:47}, {get defineProperty() {
                revocable.revoke(); $262.gc(); return function(target, key, descriptor) {
                    $262.gc(); print(target.rank); print(descriptor.value.rank); return true;
                };
            }});
            print(Reflect.defineProperty(revocable.proxy, 'entry', {configurable:true,
                get value() {$262.gc(); return {rank:48};}, get writable() {$262.gc(); return true;}}));
            
// expect: value,writable,enumerable,configurable
// expect: 45
// expect: true
// expect: true
// expect: 45
// expect: true
// expect: 46
// expect: 47
// expect: 48
// expect: true
