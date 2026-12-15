
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var events = [];
                var input = {enumerable:true, configurable:true,
                    get value() {events.push('value'); $262.gc(); return {rank:42};},
                    get writable() {events.push('writable'); $262.gc(); return true;}};
                var target = {};
                var proxy = new Proxy(target, {get defineProperty() {events.push('trap-getter'); $262.gc();
                    return function(target, key, descriptor) {
                        events.push('trap'); $262.gc(); print(descriptor === input);
                        print(Reflect.ownKeys(descriptor).join(','));
                        Object.defineProperty(target, key, descriptor); return true;
                    };
                }});
                define(proxy, {[Symbol.toPrimitive]() {events.push('key'); $262.gc(); return 'answer';}}, input);
                print(events.join(','));
                print(target.answer.rank);
            }
            
// expect: false
// expect: value,writable,enumerable,configurable
// expect: key,value,writable,trap-getter,trap
// expect: 42
// expect: false
// expect: value,writable,enumerable,configurable
// expect: key,value,writable,trap-getter,trap
// expect: 42
