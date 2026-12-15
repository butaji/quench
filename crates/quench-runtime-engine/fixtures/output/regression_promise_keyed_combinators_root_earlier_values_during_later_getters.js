
            var symbol = Symbol('entry');
            for (var name of ['allKeyed', 'allSettledKeyed']) {
                var source = {
                    get first() {return {rank:42};},
                    get [symbol]() {$262.gc(); return {rank:43};},
                    get last() {$262.gc(); return {rank:44};}
                };
                (function(name) {Promise[name](source).then(function(result) {
                    print(name === 'allKeyed' ? result.first.rank : result.first.value.rank);
                    print(name === 'allKeyed' ? result[symbol].rank : result[symbol].value.rank);
                    print(name === 'allKeyed' ? result.last.rank : result.last.value.rank);
                });})(name);
            }
            
// expect: 42
// expect: 43
// expect: 44
// expect: 42
// expect: 43
// expect: 44
