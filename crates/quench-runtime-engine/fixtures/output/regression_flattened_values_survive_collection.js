
            var source = [0, 1];
            Object.defineProperty(source, '0', {get() { return [{answer: 42}]; }});
            Object.defineProperty(source, '1', {get() { $262.gc(); return [{answer: 43}]; }});
            print(source.flat().map(value => value.answer).join(','));
            print([0, 1].flatMap(value => {
                $262.gc();
                return [{answer: 44 + value}];
            }).map(value => value.answer).join(','));
            
// expect: 42,43
// expect: 44,45
