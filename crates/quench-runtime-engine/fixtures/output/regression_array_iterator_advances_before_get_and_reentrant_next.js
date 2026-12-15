
            for (var method of ['values','entries']) {
                var reads=0,iterator;
                var source={length:2,get 0() {$262.gc();reads++;if (reads===1) throw 'item';return 10;},1:20};
                iterator=Array.prototype[method].call(source);
                try {iterator.next();} catch (error) {print(error);}
                var value=iterator.next().value;
                print(method==='entries'?value[0]+':'+value[1]:value);
                print(reads);
                var nested,entered=false;
                source={length:2,get 0() {$262.gc();if (!entered) {entered=true;nested=iterator.next().value;}return 10;},1:20};
                iterator=Array.prototype[method].call(source);
                value=iterator.next().value;
                print(method==='entries'?value[0]+':'+value[1]:value);
                print(method==='entries'?nested[0]+':'+nested[1]:nested);
                print(iterator.next().done);
            }
            
// expect: item
// expect: 20
// expect: 1
// expect: 10
// expect: 20
// expect: true
// expect: item
// expect: 1:20
// expect: 1
// expect: 0:10
// expect: 1:20
// expect: true
