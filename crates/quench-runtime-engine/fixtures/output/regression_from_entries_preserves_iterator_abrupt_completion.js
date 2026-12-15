
            for (var phase of ['next-getter', 'next', 'done', 'value', 'entry', 'key', 'entry-value', 'convert']) {
                var closes = 0;
                var source = {[Symbol.iterator]() {return {
                    get next() {$262.gc(); if (phase === 'next-getter') throw {kind:phase}; return function() {
                        $262.gc(); if (phase === 'next') throw {kind:phase};
                        return {get done() {$262.gc(); if (phase === 'done') throw {kind:phase}; return false;},
                            get value() {$262.gc(); if (phase === 'value') throw {kind:phase}; if (phase === 'entry') return 1;
                                return {get 0() {$262.gc(); if (phase === 'key') throw {kind:phase};
                                    return {[Symbol.toPrimitive]() {$262.gc(); throw {kind:phase};}};},
                                    get 1() {$262.gc(); if (phase === 'entry-value') throw {kind:phase}; return {rank:42};}};}}
                    ;};},
                    get return() {closes++; $262.gc(); return function() {$262.gc(); throw {kind:'close'};};}
                };}};
                try {Object.fromEntries(source); print(false);}
                catch (error) {print(phase === 'entry' ? error instanceof TypeError : error.kind === phase);}
                print(closes);
            }
            
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 1
// expect: true
// expect: 1
// expect: true
// expect: 1
// expect: true
// expect: 1
