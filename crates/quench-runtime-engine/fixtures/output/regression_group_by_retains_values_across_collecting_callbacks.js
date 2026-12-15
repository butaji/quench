
            for (var group of [Map.groupBy, Object.groupBy]) {
                var nextReads = 0;
                var source = {[Symbol.iterator]() {
                    var index = 0;
                    return {get next() {
                        nextReads++; $262.gc();
                        return function() {
                            $262.gc();
                            if (index === 3) return {done: true};
                            return {get done() {$262.gc(); return false;}, get value() {$262.gc(); return {rank: ++index};}};
                        };
                    }};
                }};
                var result = group(source, function(value, index) {$262.gc(); return value.rank % 2;});
                var odd = group === Map.groupBy ? result.get(1) : result[1];
                var even = group === Map.groupBy ? result.get(0) : result[0];
                print(odd.map(value => value.rank).join(','));
                print(even[0].rank);
                print(nextReads);
            }
            var grouped = Map.groupBy([1, 2], function(value) {$262.gc(); return {rank: value};});
            print(Array.from(grouped.keys()).map(key => key.rank).join(','));
            print(Map.groupBy([1], () => -0).keys().next().value === 0);
            print(Object.is(Map.groupBy([1], () => -0).keys().next().value, -0));
            
// expect: 1,3
// expect: 2
// expect: 1
// expect: 1,3
// expect: 2
// expect: 1
// expect: 1,2
// expect: true
// expect: false
