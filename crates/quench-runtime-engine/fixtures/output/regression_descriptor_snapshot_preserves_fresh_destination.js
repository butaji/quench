
            var symbol=Symbol('entry'), events=[];
            var source=new Proxy({first:42,later:43,[symbol]:44}, {
                getOwnPropertyDescriptor(object,key) {events.push(typeof key==='symbol' ? 'symbol' : key);$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);}
            });
            var result=Object.getOwnPropertyDescriptors(source);
            print(result.first.value); print(result.later.value); print(result[symbol].value);print(events.join(','));
            print(Object.keys(result).join(','));
            var attributes=Object.getOwnPropertyDescriptor(result,'first');print(attributes.writable && attributes.enumerable && attributes.configurable);
            print(Object.getOwnPropertyDescriptors('ab')[0].value);
            
// expect: 42
// expect: 43
// expect: 44
// expect: first,later,symbol
// expect: first,later
// expect: true
// expect: a
