
            var log=[];
            function matcherFactory() {var index=0;return {
                get exec() {$262.gc();log.push('exec:get');return execute;},
                get lastIndex() {$262.gc();log.push('index:get');return {[Symbol.toPrimitive](hint) {$262.gc();log.push('index:'+hint);return index;}};},
                set lastIndex(value) {$262.gc();log.push('index:set:'+value);index=value;}
            };}
            function execute(input) {$262.gc();log.push('exec:'+input.charCodeAt(0));return resultFactory(input);}
            function resultFactory(input) {return {tag:42,input:input,get 0() {$262.gc();log.push('match:get');return {[Symbol.toPrimitive](hint) {$262.gc();log.push('match:'+hint);return '';}};}};}
            function speciesFactory() {return function Species(receiver,flags) {$262.gc();log.push('construct:'+flags.charCodeAt(0));return matcherFactory();};}
            var receiver={
                get constructor() {$262.gc();log.push('constructor');return {get [Symbol.species]() {$262.gc();log.push('species');return speciesFactory();}};},
                get flags() {$262.gc();log.push('flags:get');return {[Symbol.toPrimitive](hint) {$262.gc();log.push('flags:'+hint);return String.fromCharCode(55296)+'g';}};},
                get lastIndex() {$262.gc();log.push('lastIndex:get');return {[Symbol.toPrimitive](hint) {$262.gc();log.push('lastIndex:'+hint);return 0;}};}
            };
            var input={[Symbol.toPrimitive](hint) {$262.gc();log.push('input:'+hint);return String.fromCharCode(55296,97);}};
            var iterator=RegExp.prototype[Symbol.matchAll].call(receiver,input);
            var result=iterator.next();
            print(result.value.tag);
            print(result.value.input.charCodeAt(0));
            print(log.join(','));
            
// expect: 42
// expect: 55296
// expect: input:string,constructor,species,flags:get,flags:string,construct:55296,lastIndex:get,lastIndex:number,index:set:0,exec:get,exec:55296,match:get,match:string,index:get,index:number,index:set:1
