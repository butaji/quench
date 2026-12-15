
            var events=[];
            var target=new Proxy({}, {
                getOwnPropertyDescriptor() {events.push('target-desc');$262.gc();return undefined;},
                isExtensible() {events.push('extensible');$262.gc();return true;}
            });
            var source=new Proxy(target, {get getOwnPropertyDescriptor() {events.push('get-trap');$262.gc();return function() {
                events.push('trap');return {get enumerable() {events.push('enumerable');$262.gc();return true;},configurable:true,
                    get value() {events.push('value');$262.gc();return {rank:44};},writable:true};
            };}});
            var key={toString() {events.push('key');$262.gc();return 'entry';}};
            var result=Object.getOwnPropertyDescriptor(source,key);print(result.value.rank);print(events.join(','));
            events=[];result=Reflect.getOwnPropertyDescriptor(source,key);print(result.value.rank);print(events.join(','));
            events=[];
            source=new Proxy(target,{getOwnPropertyDescriptor() {events.push('trap');return undefined;}});
            print(Object.getOwnPropertyDescriptor(source,'missing'));print(events.join(','));
            
// expect: 44
// expect: key,get-trap,trap,target-desc,extensible,enumerable,value
// expect: 44
// expect: key,get-trap,trap,target-desc,extensible,enumerable,value
// expect: undefined
// expect: trap,target-desc
