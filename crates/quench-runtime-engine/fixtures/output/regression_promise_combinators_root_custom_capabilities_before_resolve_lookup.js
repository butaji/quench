
            function Constructor(executor) {
                executor(function(value) {$262.gc(); print(value.length);}, function(error) {print(error.name);});
                return {rank:42};
            }
            Object.defineProperty(Constructor, 'resolve', {get() {$262.gc(); return function(value) {return value;};}});
            print(Promise.all.call(Constructor, []).rank);
            
// expect: 0
// expect: 42
