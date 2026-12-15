
            function* syncGenerator() {
                eval('var retained = { value: 42 }');
                yield 0;
                eval('var afterResume = 1');
                $262.gc();
                print(retained.value);
            }
            var iterator = syncGenerator();
            iterator.next();
            $262.gc();
            iterator.next();
            async function asyncFunction() {
                eval('var retained = { value: 43 }');
                await 0;
                eval('var afterResume = 1');
                $262.gc();
                print(retained.value);
            }
            asyncFunction();
            async function* asyncGenerator() {
                eval('var retained = { value: 44 }');
                yield 0;
                await 0;
                eval('var afterResume = 1');
                $262.gc();
                print(retained.value);
            }
            var asyncIterator = asyncGenerator();
            asyncIterator.next().then(function () {
                $262.gc();
                return asyncIterator.next();
            });
            
// expect: 42
// expect: 43
// expect: 44
