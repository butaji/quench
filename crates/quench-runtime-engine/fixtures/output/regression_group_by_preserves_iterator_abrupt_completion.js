
            for (var group of [Map.groupBy, Object.groupBy]) {
                for (var phase of ['next', 'done', 'value', 'callback']) {
                    var closes = 0;
                    var source = {[Symbol.iterator]() {return {
                        next() {
                            $262.gc();
                            if (phase === 'next') throw {kind: phase};
                            return {get done() {$262.gc(); if (phase === 'done') throw {kind: phase}; return false;},
                                get value() {$262.gc(); if (phase === 'value') throw {kind: phase}; return 1;}};
                        },
                        get return() {closes++; $262.gc(); return function() {$262.gc(); throw {kind: 'close'};};}
                    };}};
                    try {group(source, function() {$262.gc(); throw {kind: phase};}); print(false);}
                    catch (error) {print(error.kind);}
                    print(closes);
                }
            }
            var closes = 0;
            var source = {[Symbol.iterator]() {return {next() {return {value: 1, done: false};},
                get return() {closes++; $262.gc(); throw {kind: 'close'};}};}};
            try {Object.groupBy(source, function() {return {[Symbol.toPrimitive]() {$262.gc(); throw {kind: 'key'};}};}); print(false);}
            catch (error) {print(error.kind);}
            print(closes);
            var result = Object.groupBy([{rank: 42}], function() {return {[Symbol.toPrimitive]() {$262.gc(); return '__proto__';}};});
            print(Object.getPrototypeOf(result) === null);
            print(result.__proto__[0].rank);
            var descriptor = Object.getOwnPropertyDescriptor(result, '__proto__');
            print(descriptor.writable && descriptor.enumerable && descriptor.configurable);
            
// expect: next
// expect: 0
// expect: done
// expect: 0
// expect: value
// expect: 0
// expect: callback
// expect: 1
// expect: next
// expect: 0
// expect: done
// expect: 0
// expect: value
// expect: 0
// expect: callback
// expect: 1
// expect: key
// expect: 1
// expect: true
// expect: 42
// expect: true
