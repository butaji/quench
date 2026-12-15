
            for (var Constructor of [Uint8Array, BigInt64Array, BigUint64Array]) {
                var log = [];
                var converted = false;
                var source = {
                    get [Symbol.iterator]() {$262.gc(); return undefined;},
                    get length() {$262.gc(); return 2;},
                    get 0() {log.push('get0'); return {valueOf() {$262.gc(); log.push('convert0'); converted = true; return '7';}};},
                    get 1() {log.push('get1'); return {valueOf() {$262.gc(); log.push('convert1'); return converted ? '8' : '0';}};}
                };
                print(new Constructor(source).join(','));
                print(log.join(','));
                print(new Constructor({length: -1}).length);
                try {new Constructor({length: Number.MAX_SAFE_INTEGER + 1});}
                catch (error) {print(error instanceof RangeError);}
            }
            
// expect: 7,8
// expect: get0,convert0,get1,convert1
// expect: 0
// expect: true
// expect: 7,8
// expect: get0,convert0,get1,convert1
// expect: 0
// expect: true
// expect: 7,8
// expect: get0,convert0,get1,convert1
// expect: 0
// expect: true
