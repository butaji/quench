
            var foreign = $262.createRealm().global;
            var home = foreign.Promise, local = Promise;
            var foreignThen = home.prototype.then, localThen = local.prototype.then;
            home.prototype.constructor = function Poison() {throw 'prototype constructor';};
            foreign.Promise = function Poison() {throw 'global constructor';};
            globalThis.Promise = function Poison() {throw 'local global constructor';};
            for (var constructor of [undefined, {[Symbol.species]: null}, {get [Symbol.species]() {$262.gc(); return undefined;}}]) {
                var source = local.resolve(42); source.constructor = constructor;
                var result = foreignThen.call(source);
                print(Object.getPrototypeOf(result) === home.prototype);
                var other = home.resolve(43); other.constructor = constructor;
                print(Object.getPrototypeOf(localThen.call(other)) === local.prototype);
            }
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
