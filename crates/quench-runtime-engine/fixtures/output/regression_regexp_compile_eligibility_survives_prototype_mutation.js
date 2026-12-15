
            var value=/a/;Object.setPrototypeOf(value,{});$262.gc();print(RegExp.prototype.compile.call(value,'b')===value);
            var value=new(class extends RegExp {})('a');Object.setPrototypeOf(value,RegExp.prototype);$262.gc();try{value.compile('b');print(false);}catch(error){print(error instanceof TypeError);}
            var target=new Proxy(function(){},{get(object,key,receiver){if(key==='prototype')return RegExp.prototype;return Reflect.get(object,key,receiver);}});
            var value=Reflect.construct(RegExp,['a'],target);$262.gc();try{value.compile('b');print(false);}catch(error){print(error instanceof TypeError);}
        
// expect: true
// expect: true
// expect: true
