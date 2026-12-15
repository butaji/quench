
            for (var Constructor of [BigInt64Array, BigUint64Array]) {
                for (var method of ['sort', 'toSorted']) {
                    var source = new Constructor([3n, 1n, 2n, 4n]);
                    var result = source[method]((left, right) => {
                        $262.gc();
                        return {valueOf() {
                            $262.gc();
                            return left < right ? -1 : left > right ? 1 : 0;
                        }};
                    });
                    print(result.join(','));
                    print(result === source);
                }
            }
            var numeric = new Float64Array([NaN, 0, -0, 2, -1]).toSorted();
            print(numeric[0]);
            print(Object.is(numeric[1], -0));
            print(Object.is(numeric[2], 0));
            print(numeric[3]);
            print(Number.isNaN(numeric[4]));
            
// expect: 1,2,3,4
// expect: true
// expect: 1,2,3,4
// expect: false
// expect: 1,2,3,4
// expect: true
// expect: 1,2,3,4
// expect: false
// expect: -1
// expect: true
// expect: true
// expect: 2
// expect: true
