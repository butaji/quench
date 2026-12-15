
            var live = new Proxy(function() {return 42;}, {}), target = {};
            Object.prototype.__defineGetter__.call(target,'live',live); print(target.live);
            var revoked = Proxy.revocable(function() {}, {}); revoked.revoke();
            Object.prototype.__defineGetter__.call(target,'revoked',revoked.proxy);
            print(Object.getOwnPropertyDescriptor(target,'revoked').get === revoked.proxy);
            try {target.revoked; print(false);} catch (error) {print(error instanceof TypeError);}
            print([].map(revoked.proxy).length);
            try {JSON.parse('1',revoked.proxy); print(false);} catch (error) {print(error instanceof TypeError);}
            new Map([['entry',1]]).forEach(new Proxy(function(value) {$262.gc(); print(value);}, {}));
            new Set([2]).forEach(new Proxy(function(value) {$262.gc(); print(value);}, {}));
            print(new WeakMap().getOrInsertComputed({},new Proxy(function() {$262.gc(); return {rank:3};},{})).rank);
            var nested = function() {};
            for (var index = 0; index < 5000; index++) nested = new Proxy(nested, {});
            $262.gc(); Object.prototype.__defineSetter__.call(target,'nested',nested);
            print(Object.getOwnPropertyDescriptor(target,'nested').set === nested);
            
// expect: 42
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: 1
// expect: 2
// expect: 3
// expect: true
