
            class Constructor extends Promise {static resolve() {throw {rank:42};}}
            for (var name of ['all', 'allSettled', 'any', 'race']) {
                var iterable = {[Symbol.iterator]() {return {
                    next() {return {done:false, value:1};},
                    return() {$262.gc(); throw {rank:99};}
                };}};
                (function(name) {Promise[name].call(Constructor, iterable).catch(function(error) {print(name + ':' + error.rank);});})(name);
            }
            
// expect: all:42
// expect: allSettled:42
// expect: any:42
// expect: race:42
