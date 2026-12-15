
            for (var mode of ['spread', 'aggregate']) {
                var nextReads = 0;
                var source = {[Symbol.iterator]() {
                    var index = 0;
                    return {get next() {
                        nextReads++;
                        $262.gc();
                        return function() {
                            $262.gc();
                            if (index === 3) return {done: true};
                            return {get done() {$262.gc(); return false;}, value: {rank: ++index}};
                        };
                    }};
                }};
                var result = mode === 'spread' ? [...source] : new AggregateError(source).errors;
                print(result.length);
                print(result.map(value => value.rank).join(','));
                print(nextReads);
            }
            var cause = {marker: 7};
            var error = new AggregateError([{rank: 1}], {toString() {$262.gc(); return 'message';}}, {
                get cause() {$262.gc(); return cause;}
            });
            print(error.message);
            print(error.cause === cause);
            print(error.errors[0].rank);
            print(Object.getOwnPropertyDescriptor(error, 'errors').enumerable);
            
// expect: 3
// expect: 1,2,3
// expect: 1
// expect: 3
// expect: 1,2,3
// expect: 1
// expect: message
// expect: true
// expect: 1
// expect: false
