
            var reads = 0;
            var result = Object.create(null, {
                first: {get value() {reads++; return {rank:42};}},
                second: {get get() {reads++; $262.gc(); return function() {return 43;};}},
                third: {get value() {$262.gc(); return 44;}}
            });
            print(Object.getPrototypeOf(result) === null); print(result.first.rank);
            print(result.second); print(result.third); print(reads);
            var target = {};
            var marker = {rank:45};
            try {Object.defineProperties(target, {first:{value:42}, get second() {$262.gc(); throw marker;}});}
            catch (error) {print(error === marker);}
            print(Object.hasOwn(target,'first'));
            
// expect: true
// expect: 42
// expect: 43
// expect: 44
// expect: 2
// expect: true
// expect: false
