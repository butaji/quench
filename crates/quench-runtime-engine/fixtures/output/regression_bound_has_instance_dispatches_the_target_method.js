
            function C() {}
            var calls = 0, value = {tag:42};
            Object.defineProperty(C, Symbol.hasInstance, {configurable:true, value:function(v) {
                $262.gc(); calls++; return this===C && v===value;
            }});
            var bound = C.bind(null).bind(null);
            print(value instanceof bound);
            print(Function.prototype[Symbol.hasInstance].call(bound,value));
            print(calls);
            Object.defineProperty(C, Symbol.hasInstance, {get:function() {$262.gc(); throw value;}});
            try {value instanceof bound; print(false);} catch (error) {print(error===value);}
            
// expect: true
// expect: true
// expect: 2
// expect: true
