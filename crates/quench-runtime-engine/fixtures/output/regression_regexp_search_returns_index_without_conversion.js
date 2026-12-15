
            var reads=0,coercions=0;
            var object={valueOf(){coercions++;throw 'converted';},[Symbol.toPrimitive](){coercions++;throw 'converted';}};
            for(var index of [undefined,'index',-1.5,NaN,-0,Symbol(),1n,object,null]) {
                var receiver={lastIndex:0,exec(){return {get index(){reads++;return index;}};}};
                var actual=RegExp.prototype[Symbol.search].call(receiver,'a');
                print(Object.is(actual,index));
            }
            print(reads);print(coercions);
        
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 9
// expect: 0
