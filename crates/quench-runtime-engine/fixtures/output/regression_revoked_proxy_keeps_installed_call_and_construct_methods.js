
            for (var target of [{},()=>42,function(){},class C{},async()=>42,BigInt,Symbol,Function.prototype]) {
                var r=Proxy.revocable(target,{});r.revoke();$262.gc();
                print(typeof r.proxy);
                var outer=new Proxy(r.proxy,{apply() {return 43;},construct() {return {rank:44};}});
                try {print(Reflect.apply(outer,null,[]));}catch(error) {print(error instanceof TypeError);}
                try {print(Reflect.construct(outer,[]).rank);}catch(error) {print(error instanceof TypeError);}
            }
            var events=[],r=Proxy.revocable(function(){},{});r.revoke();
            var list={get length() {events.push('length');$262.gc();return 0;}};
            var ctor=new Proxy(function(){},{construct(target,args,newTarget) {events.push('trap');print(newTarget===r.proxy);return {rank:45};}});
            print(Reflect.construct(ctor,list,r.proxy).rank);print(events.join(','));
            events=[];try {Reflect.apply(r.proxy,null,list);}catch(error) {print(error instanceof TypeError);}print(events.join(','));
            
// expect: object
// expect: true
// expect: true
// expect: function
// expect: 43
// expect: true
// expect: function
// expect: 43
// expect: 44
// expect: function
// expect: 43
// expect: 44
// expect: function
// expect: 43
// expect: true
// expect: function
// expect: 43
// expect: 44
// expect: function
// expect: 43
// expect: 44
// expect: function
// expect: 43
// expect: true
// expect: true
// expect: 45
// expect: length,trap
// expect: true
// expect: length
