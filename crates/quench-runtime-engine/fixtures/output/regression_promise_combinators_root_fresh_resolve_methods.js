
            class Constructor extends Promise {
                static get resolve() {return function(value) {print(this === Constructor); return Promise.resolve(value);};}
            }
            function iterable() {
                return {get [Symbol.iterator]() {$262.gc(); return function() {
                    var complete = false;
                    return {next() {$262.gc(); if (complete) return {done:true}; complete = true; return {done:false, value:42};}};
                };}};
            }
            for (var name of ['all', 'allSettled', 'any', 'race']) {
                (function(name) {Promise[name].call(Constructor, iterable()).then(function(value) {
                    print(name + ':' + JSON.stringify(value));
                }, function(error) {print(name + ':rejected:' + error.name);});})(name);
            }
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: all:[42]
// expect: allSettled:[{"status":"fulfilled","value":42}]
// expect: any:42
// expect: race:42
