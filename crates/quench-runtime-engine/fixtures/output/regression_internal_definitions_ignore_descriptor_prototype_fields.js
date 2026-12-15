
            Object.defineProperty(Object.prototype, 'get', {configurable:true, get() {$262.gc(); throw 'inherited-get';}});
            var reflected, mapped, flattened, from;
            try {
                var descriptor = Object.create(null); descriptor.value = {rank:42}; descriptor.configurable = true;
                reflected = {}; print(Reflect.defineProperty(reflected, 'answer', descriptor));
                mapped = [1,2].map(value => value + 1);
                flattened = [[1],[2]].flat();
                from = Array.from([1,2], value => value + 2);
            } finally {delete Object.prototype.get;}
            print(reflected.answer.rank); print(mapped.join(',')); print(flattened.join(',')); print(from.join(','));
            
// expect: true
// expect: 42
// expect: 2,3
// expect: 1,2
// expect: 3,4
