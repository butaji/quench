
            for (var mode of ['construct', 'from']) {
                for (var Constructor of [Uint8Array, BigInt64Array, BigUint64Array]) {
                    var bigint = Constructor !== Uint8Array;
                    var source = {[Symbol.iterator]() {
                        var index = 0;
                        return {next() {
                            $262.gc();
                            if (index === 3) return {done: true};
                            var rank = ++index;
                            return {get done() {$262.gc(); return false;}, get value() {
                                return {valueOf() {$262.gc(); return bigint ? BigInt(rank) : rank;}};
                            }};
                        }};
                    }};
                    var result = mode === 'construct' ? new Constructor(source) : Constructor.from(source);
                    print(result.join(','));
                }
            }
            for (var mode of ['construct', 'from']) {
                var log = [];
                var marker = {};
                var source = {[Symbol.iterator]() {return {
                    next() {throw marker;},
                    return() {log.push('close'); return {};}
                };}};
                try {if (mode === 'construct') new Uint8Array(source); else Uint8Array.from(source);}
                catch (error) {print(error === marker);}
                print(log.length);
            }
            
// expect: 1,2,3
// expect: 1,2,3
// expect: 1,2,3
// expect: 1,2,3
// expect: 1,2,3
// expect: 1,2,3
// expect: true
// expect: 0
// expect: true
// expect: 0
