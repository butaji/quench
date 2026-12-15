
            var source = {get first() {return {answer: 42};}, get second() {$262.gc(); return 7;}};
            print([source.first, source.second][0].answer);
            print(({first: source.first, second: source.second}).first.answer);
            function first(left, right) {return left.answer;}
            print(first(source.first, source.second));
            
// expect: 42
// expect: 42
// expect: 42
