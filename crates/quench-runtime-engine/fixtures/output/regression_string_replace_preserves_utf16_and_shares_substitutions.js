
            function units(value){var result=[];for(var i=0;i<value.length;i++)result.push(value.charCodeAt(i));return result.join(',');}
            for(var name of ['replace','replaceAll']){
                var input=String.fromCharCode(55296,97,55297,97),search=String.fromCharCode(55296),replacement=String.fromCharCode(56320);
                print(units(String.prototype[name].call(input,search,replacement)));
                print(units(String.prototype[name].call(String.fromCharCode(55296,97),String.fromCharCode(65533),'X')));
                var input=String.fromCharCode(55296,97,55297),template=String.fromCharCode(56320)+'$$$&$`'+"$'"+'$1$<x>';
                print(units(String.prototype[name].call(input,'a',template)));
                print(String.prototype[name].call('ab','',"[$`][$&][$']$$$1"));
                var log=[],proxy=new Proxy(function(){},{apply(target,thisArg,args){$262.gc();log.push(args[0].charCodeAt(0)+':'+args[1]+':'+args[2].charCodeAt(0)+':'+(thisArg===undefined));return {[Symbol.toPrimitive](hint){$262.gc();log.push(hint);return String.fromCharCode(57343);}};}});
                var input=String.fromCodePoint(128512)+'x'+String.fromCodePoint(128512);
                print(units(String.prototype[name].call(input,String.fromCharCode(55357),proxy)));print(log.join(','));
            }
        
// expect: 56320,97,55297,97
// expect: 55296,97
// expect: 55296,56320,36,97,55296,55297,36,49,36,60,120,62,55297
// expect: [][][ab]$$1ab
// expect: 57343,56832,120,55357,56832
// expect: 55357:0:55357:true,string
// expect: 56320,97,55297,97
// expect: 55296,97
// expect: 55296,56320,36,97,55296,55297,36,49,36,60,120,62,55297
// expect: [][][ab]$$1a[a][][b]$$1b[ab][][]$$1
// expect: 57343,56832,120,57343,56832
// expect: 55357:0:55357:true,string,55357:3:55357:true,string
