
            function units(text){var result=[];for(var i=0;i<text.length;i++)result.push(text.charCodeAt(i));return result.join(',');}
            var log=[];function text(name,value){return {[Symbol.toPrimitive](hint){$262.gc();log.push(name+':'+hint);return value;}};}
            var template={get raw(){$262.gc();log.push('raw');return {get length(){$262.gc();log.push('length');return {[Symbol.toPrimitive](hint){$262.gc();log.push('length:'+hint);return 3.9;}};},get 0(){$262.gc();log.push('0');return text('0','\ud800');},get 1(){$262.gc();log.push('1');return text('1','a');},get 2(){$262.gc();log.push('2');return text('2','\udc00');}};}};
            print(units(String.raw(template,text('sub0','\ud801'),text('sub1','\udc01'))));print(log.join(','));
            var calls=0,extra={[Symbol.toPrimitive](){calls++;throw 'unused';}};
            print(String.raw({raw:{length:1,0:'a'}},extra));print(calls);
            print(String.raw({raw:{length:-1,get 0(){throw 'segment';}}},extra));print(calls);
            print(String.raw({raw:['a','b','c']}));print(String.raw({raw:['a','b']},undefined));
            print(String.raw({raw:'abc'},text('boxed0','X'),text('boxed1','Y')));
            for(var length of [1n,Symbol()]){try{String.raw({raw:{length:length,get 0(){throw 'segment';}}},extra);}catch(error){print(error instanceof TypeError);}}
        
// expect: 55296,55297,97,56321,56320
// expect: raw,length,length:number,0,0:string,sub0:string,1,1:string,sub1:string,2,2:string
// expect: a
// expect: 0
// expect: 
// expect: 0
// expect: abc
// expect: aundefinedb
// expect: aXbYc
// expect: true
// expect: true
