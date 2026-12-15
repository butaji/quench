
                function collision() {
                    var readers = [];
                    for (let i = 0; i < 2; i++) readers.push(() => eval('i'));
                    eval('var i = 9');
                    return readers;
                }
                var readers = collision();
                print(readers[0]()); print(readers[1]());
            
// expect: 0
// expect: 1
