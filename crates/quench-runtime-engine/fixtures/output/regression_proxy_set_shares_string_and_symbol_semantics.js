
            function outcome(action) {
                try {return String(action());} catch (error) {return error instanceof TypeError ? 'TypeError' : 'other error';}
            }
            for (var key of ['entry', Symbol('entry')]) {
                var denied = new Proxy({}, {set() {return false;}});
                print(outcome(function() {return Reflect.set(denied, key, 42);}));
                print(outcome(function() {denied[key] = 42; return 'sloppy';}));
                print(outcome(function() {'use strict'; denied[key] = 42;}));
                print(outcome(function() {return Reflect.set(new Proxy({}, {set: 1}), key, 42);}));
                for (var pair of [[42, 43], [NaN, NaN], [0, -0]]) {
                    var target = {}; Object.defineProperty(target, key, {value:pair[0]});
                    print(outcome(function() {return Reflect.set(new Proxy(target, {set() {return true;}}), key, pair[1]);}));
                }
                var accessor = {}; Object.defineProperty(accessor, key, {get() {return 99;}});
                print(outcome(function() {return Reflect.set(new Proxy(accessor, {set() {return true;}}), key, 42);}));
                var receiver = {rank:43}, events = [];
                var target = {}; Object.defineProperty(target, key, {set(value) {
                    $262.gc(); events.push(this === receiver); events.push(value.rank);
                }});
                print(Reflect.set(new Proxy(target, {set:null}), key, {rank:42}, receiver));
                print(events.join(','));
                var writes = 0, target = {};
                var forwarded = new Proxy(target, {defineProperty(object, observed, descriptor) {
                    $262.gc(); writes++; print(observed === key); print(Object.keys(descriptor).join(','));
                    return Reflect.defineProperty(object, observed, descriptor);
                }});
                print(Reflect.set(forwarded, key, 44)); print(target[key]); print(writes);
                print(Reflect.set(forwarded, key, 45)); print(target[key]); print(writes);
                var revoked = Proxy.revocable({}, {}); revoked.revoke();
                print(outcome(function() {return Reflect.set(revoked.proxy, key, 42);}));
            }
            
// expect: false
// expect: sloppy
// repeat: 3 TypeError
// expect: true
// expect: TypeError
// expect: TypeError
// expect: true
// expect: true,42
// expect: true
// expect: value,writable,enumerable,configurable
// expect: true
// expect: 44
// expect: 1
// expect: true
// expect: value
// expect: true
// expect: 45
// expect: 2
// expect: TypeError
// expect: false
// expect: sloppy
// repeat: 3 TypeError
// expect: true
// expect: TypeError
// expect: TypeError
// expect: true
// expect: true,42
// expect: true
// expect: value,writable,enumerable,configurable
// expect: true
// expect: 44
// expect: 1
// expect: true
// expect: value
// expect: true
// expect: 45
// expect: 2
// expect: TypeError
