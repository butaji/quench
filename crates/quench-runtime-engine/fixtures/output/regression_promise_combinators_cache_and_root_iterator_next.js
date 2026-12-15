
            function source() {
                return {[Symbol.iterator]() {
                    var reads = 0, complete = false;
                    return {get next() {
                        print('next:' + ++reads);
                        return function() {
                            $262.gc();
                            Object.defineProperty(this, 'next', {value:function() {throw 'replacement';}});
                            if (complete) return {done:true};
                            complete = true;
                            return {done:false, value:42};
                        };
                    }};
                }};
            }
            for (var name of ['all', 'allSettled', 'any', 'race']) {
                (function(name) {Promise[name](source()).then(function(result) {
                    print(name + ':' + JSON.stringify(result));
                }, function(error) {print('rejected:' + error);});})(name);
            }
            
// expect: next:1
// expect: next:1
// expect: next:1
// expect: next:1
// expect: all:[42]
// expect: allSettled:[{"status":"fulfilled","value":42}]
// expect: any:42
// expect: race:42
