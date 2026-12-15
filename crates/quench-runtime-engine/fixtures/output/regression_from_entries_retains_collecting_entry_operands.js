
            var reads = 0;
            var symbol = Symbol('entry');
            var events = [];
            var source = {[Symbol.iterator]() {var index = 0; return {get next() {
                reads++; $262.gc(); return function() {
                    $262.gc(); if (index === 2) return {done:true};
                    var rank = ++index;
                    return {get done() {$262.gc(); return false;}, get value() {
                        $262.gc(); return {get 0() {
                            events.push('key'); $262.gc();
                            return {[Symbol.toPrimitive]() {events.push('convert'); $262.gc(); return rank === 1 ? '__proto__' : symbol;}};
                        }, get 1() {events.push('value'); $262.gc(); return {rank:rank};}};
                    }};
                };
            }};}};
            var result = Object.fromEntries(source);
            print(reads);
            print(events.join(','));
            print(Object.getPrototypeOf(result) === Object.prototype);
            print(result.__proto__.rank);
            print(result[symbol].rank);
            var descriptor = Object.getOwnPropertyDescriptor(result, '__proto__');
            print(descriptor.writable && descriptor.enumerable && descriptor.configurable);
            print(Reflect.ownKeys(result).length);
            var realm = $262.createRealm();
            var foreignObject = realm.global.Object;
            var fromEntries = foreignObject.fromEntries;
            var prototype = foreignObject.prototype;
            Object.defineProperty(realm.global, 'Object', {configurable:true, get() {$262.gc(); throw 'global-read';}});
            var foreign = fromEntries([['answer', 42]]);
            print(Object.getPrototypeOf(foreign) === prototype);
            print(foreign.answer);
            
// expect: 1
// expect: key,value,convert,key,value,convert
// expect: true
// expect: 1
// expect: 2
// expect: true
// expect: 2
// expect: true
// expect: 42
