
            for (var Constructor of [BigInt64Array, BigUint64Array]) {
                for (var bound of ['start', 'end']) {
                    var log = [];
                    var source = new Constructor([1n, 2n, 3n]);
                    var value = {valueOf() {log.push('value'); return 7n;}};
                    var index = {valueOf() {log.push(bound); $262.gc(); return bound === 'start' ? 1 : 2;}};
                    var result = bound === 'start' ? source.fill(value, index) : source.fill(value, 0, index);
                    print(source.join(','));
                    print(result === source);
                    print(log.join(','));
                }
            }
            for (var phase of ['value', 'start', 'end']) {
                var source = new BigInt64Array(3);
                var log = [];
                function step(name, result) {
                    return {valueOf() {
                        log.push(name);
                        if (phase === name) { $262.detachArrayBuffer(source.buffer); $262.gc(); }
                        return result;
                    }};
                }
                try { source.fill(step('value', 7n), step('start', 0), step('end', 2)); }
                catch (error) {print(error instanceof TypeError);}
                print(log.join(','));
            }
            
// expect: 1,7,7
// expect: true
// expect: value,start
// expect: 7,7,3
// expect: true
// expect: value,end
// expect: 1,7,7
// expect: true
// expect: value,start
// expect: 7,7,3
// expect: true
// expect: value,end
// expect: true
// expect: value,start,end
// expect: true
// expect: value,start,end
// expect: true
// expect: value,start,end
