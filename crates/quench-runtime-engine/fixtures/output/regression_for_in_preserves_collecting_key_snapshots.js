
            function source() {return new Proxy({first:1,later:2}, {
                getOwnPropertyDescriptor(object,key) {$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},
                getPrototypeOf() {$262.gc();return new Proxy({inherited:3}, {
                    getOwnPropertyDescriptor(object,key) {$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},
                    getPrototypeOf() {$262.gc();return null;}
                });}
            });}
            var keys=[];for(var key in source()) {$262.gc();keys.push(key);}print(keys.join(','));
            var object=Object.create({hidden:1,inherited:2});
            Object.defineProperty(object,'hidden',{value:3,enumerable:false});object.first=4;
            keys=[];for(var key in object) {keys.push(key);}print(keys.join(','));
            keys=[];for(var key in 'ab') {keys.push(key);}print(keys.join(','));
            keys=[];for(var key in null) {keys.push(key);}for(var key in undefined) {keys.push(key);}print(keys.length);
            
// expect: first,later,inherited
// expect: first,inherited
// expect: 0,1
// expect: 0
