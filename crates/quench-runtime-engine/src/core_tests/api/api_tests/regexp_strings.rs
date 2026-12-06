//! Embedding API regressions: regexp strings.

use super::*;

#[test]
fn regression_string_replace_preserves_utf16_and_shares_substitutions() {
    assert_output_in_execution_modes(
        r#"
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
        "#,
        &[
            "56320,97,55297,97",
            "55296,97",
            "55296,56320,36,97,55296,55297,36,49,36,60,120,62,55297",
            "[][][ab]$$1ab",
            "57343,56832,120,55357,56832",
            "55357:0:55357:true,string",
            "56320,97,55297,97",
            "55296,97",
            "55296,56320,36,97,55296,55297,36,49,36,60,120,62,55297",
            "[][][ab]$$1a[a][][b]$$1b[ab][][]$$1",
            "57343,56832,120,57343,56832",
            "55357:0:55357:true,string,55357:3:55357:true,string",
        ],
    );
}

#[test]
fn regression_string_raw_preserves_utf16_and_conversion_order() {
    assert_output_in_execution_modes(
        r#"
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
        "#,
        &[
            "55296,55297,97,56321,56320",
            "raw,length,length:number,0,0:string,sub0:string,1,1:string,sub1:string,2,2:string",
            "a",
            "0",
            "",
            "0",
            "abc",
            "aundefinedb",
            "aXbYc",
            "true",
            "true",
        ],
    );
}

const REPLACE_OBSERVES_EACH_RESULT_SOURCE: &str = r#"
            var log=[],calls=0,second={0:'a',length:2,index:2,1:'old',groups:undefined};
            var first={0:'a',length:2,index:0,get 1(){log.push('capture:first');return {[Symbol.toPrimitive](hint){$262.gc();log.push('convert:'+hint);return 'C';}};},groups:undefined};
            var pattern={flags:'g',exec(){log.push('exec');return calls++===0?first:calls===2?second:null;}};
            print(RegExp.prototype[Symbol.replace].call(pattern,'a-a',function(matched,capture,index,input){$262.gc();log.push('call:'+index+':'+capture);second[1]='new';return 'X';}));print(log.join(','));
            for(var callable of [false,true]){
                var calls=0,log=[],pattern={flags:'g',exec(){if(calls++===0)return {0:'aa',length:1,index:0};if(calls===2)return {0:'a',length:1,index:1,get groups(){log.push('groups');return {get x(){log.push('named');return 'X';}};}};return null;}};
                print(RegExp.prototype[Symbol.replace].call(pattern,'aaa',callable?function(matched,index){log.push('call:'+index);return 'X';}:'$<x>'));print(log.join(','));
            }
            var log=[],pattern={flags:'',exec(){return {0:'a',length:2,index:0,1:{[Symbol.toPrimitive](hint){log.push('capture:'+hint);return 'C';}},groups:null};}};
            print(RegExp.prototype[Symbol.replace].call(pattern,'a',new Proxy(function(){},{apply(target,receiver,args){$262.gc();print(receiver===undefined&&args[1]==='C'&&args[4]===null);return 'X';}})));print(log.join(','));
            try{RegExp.prototype[Symbol.replace].call(pattern,'a','X');}catch(error){print(error instanceof TypeError);}
            var pattern={flags:'gu',lastIndex:0,exec(){if(this.lastIndex>2)return null;return {0:'',length:1,index:this.lastIndex};}};
            print(RegExp.prototype[Symbol.replace].call(pattern,'\ud83d\ude00','X'));
            var key='\ud800',groups={};groups[key]='Y';var pattern={flags:'',exec(){return {0:'a',length:1,index:0,groups:groups};}};
            print(RegExp.prototype[Symbol.replace].call(pattern,'a','$<'+key+'>'));
            Object.defineProperty(Boolean.prototype,'x',{configurable:true,get:function(){'use strict';$262.gc();print(typeof this);return 'B';}});
            var pattern={flags:'',exec(){return {0:'a',length:1,index:0,groups:true};}};
            print(RegExp.prototype[Symbol.replace].call(pattern,'a','$<x>'));delete Boolean.prototype.x;
        "#;

const REPLACE_OBSERVES_EACH_RESULT_OUTPUT: &[&str] = &[
    "X-X",
    "exec,exec,exec,capture:first,convert:string,call:0:C,call:2:new",
    "$<x>a",
    "groups,named",
    "Xa",
    "call:0,groups,call:1",
    "true",
    "X",
    "capture:string",
    "true",
    "X😀X",
    "Y",
    "object",
    "B",
];

#[test]
fn regression_regexp_replace_observes_each_result_before_next_callback() {
    assert_output_in_execution_modes(
        REPLACE_OBSERVES_EACH_RESULT_SOURCE,
        REPLACE_OBSERVES_EACH_RESULT_OUTPUT,
    );
}

const SPLIT_CONVERSION_ORDER_UTF16_SOURCE: &str = r#"
            for(var n of [0,2,4294967296,4294967298]){
                var log=[],input={[Symbol.toPrimitive](hint){log.push('input:'+hint);$262.gc();return 'a-a-a';}},limit={[Symbol.toPrimitive](hint){log.push('limit:'+hint);$262.gc();return n;}},separator={get [Symbol.split](){log.push('method');return null;},[Symbol.toPrimitive](hint){log.push('separator:'+hint);$262.gc();return '-';}};
                print(String.prototype.split.call(input,separator,limit).join('|'));print(log.join(','));
            }
            var marker={},separator={[Symbol.split]:null,[Symbol.toPrimitive](){throw marker;}};
            try{'abc'.split(separator,0);}catch(error){print(error===marker);}
            var reads=0,separator={get [Symbol.split](){reads++;return function(){};}};
            try{String.prototype.split.call(null,separator);}catch(error){print(error instanceof TypeError);}print(reads);
            var input={},limit={},separator={[Symbol.split]:new Proxy(function(){},{apply(target,receiver,args){$262.gc();print(receiver===separator&&args[0]===input&&args[1]===limit);return marker;}})};
            print(String.prototype.split.call(input,separator,limit)===marker);
            function units(parts){return parts.map(function(part){var result=[];for(var i=0;i<part.length;i++)result.push(part.charCodeAt(i));return result.join(',');}).join('|');}
            print(units(('\ud800a\ud801').split('a')));print(units(('\ud800a').split('\ufffd')));
            print(units(('\ud83d\ude00x').split('',2)));print(''.split('').length);print(''.split('x').length);print('abc'.split(undefined,0).length);
        "#;

const SPLIT_CONVERSION_ORDER_UTF16_OUTPUT: &[&str] = &[
    "",
    "method,input:string,limit:number,separator:string",
    "a|a",
    "method,input:string,limit:number,separator:string",
    "",
    "method,input:string,limit:number,separator:string",
    "a|a",
    "method,input:string,limit:number,separator:string",
    "true",
    "true",
    "0",
    "true",
    "true",
    "55296|55297",
    "55296,97",
    "55357|56832",
    "0",
    "1",
    "0",
];

#[test]
fn regression_string_split_conversion_order_and_utf16() {
    assert_output_in_execution_modes(
        SPLIT_CONVERSION_ORDER_UTF16_SOURCE,
        SPLIT_CONVERSION_ORDER_UTF16_OUTPUT,
    );
}

#[test]
fn regression_string_replace_protocol_identity_and_conversion_order() {
    assert_output_in_execution_modes(
        r#"
            for(var name of ['replace','replaceAll']){
                var log=[],input={[Symbol.toPrimitive](){throw 'input';}},replacement={[Symbol.toPrimitive](){throw 'replacement';}},record={};
                var search={get [Symbol.match](){log.push('is-regexp');return true;},get flags(){log.push('flags');return 'g';},get [Symbol.replace](){log.push('method');return function(arg,value){$262.gc();print(this===search&&arg===input&&value===replacement);return record;};}};
                print(String.prototype[name].call(input,search,replacement)===record);print(log.join(','));
                var log=[],receiver={[Symbol.toPrimitive](hint){log.push('input:'+hint);return 'abc';}},search={[Symbol.match]:false,[Symbol.replace]:null,[Symbol.toPrimitive](hint){log.push('search:'+hint);return 'z';}},replacement={[Symbol.toPrimitive](hint){log.push('replacement:'+hint);return 'X';}};
                print(String.prototype[name].call(receiver,search,replacement));print(log.join(','));
                var marker={},replacement={[Symbol.toPrimitive](){throw marker;}};try{String.prototype[name].call('abc','z',replacement);}catch(error){print(error===marker);}
                var reads=0,search={get [Symbol.replace](){reads++;return function(){};}};try{String.prototype[name].call(null,search,'X');}catch(error){print(error instanceof TypeError);}print(reads);
            }
            var methods=0,search={[Symbol.match]:true,flags:'i',get [Symbol.replace](){methods++;return function(){};}};
            try{String.prototype.replaceAll.call('abc',search,'X');}catch(error){print(error instanceof TypeError);}print(methods);
        "#,
        &[
            "true",
            "true",
            "method",
            "abc",
            "input:string,search:string,replacement:string",
            "true",
            "true",
            "0",
            "true",
            "true",
            "is-regexp,flags,method",
            "abc",
            "input:string,search:string,replacement:string",
            "true",
            "true",
            "0",
            "true",
            "0",
        ],
    );
}

#[test]
fn regression_string_match_all_custom_dispatch_preserves_identity_and_flags_order() {
    assert_output_in_execution_modes(
        r#"
            var log=[],input={[Symbol.toPrimitive](){throw 'coerced';}},record={};
            var pattern={get [Symbol.match](){$262.gc();log.push('is-regexp');return true;},get flags(){$262.gc();log.push('flags');return {[Symbol.toPrimitive](hint){$262.gc();log.push('flags:'+hint);return 'g';}};},get [Symbol.matchAll](){$262.gc();log.push('method');return function(arg){$262.gc();log.push('call');print(this===pattern);print(arg===input);return record;};}};
            print(String.prototype.matchAll.call(input,pattern)===record);print(log.join(','));
            for(var flags of [null,undefined,'i',Symbol()]){
                var reads=0,pattern={[Symbol.match]:true,flags:flags,get [Symbol.matchAll](){reads++;return function(){};}};
                try{String.prototype.matchAll.call(input,pattern);}catch(error){print(error instanceof TypeError);}print(reads);
            }
            var reads=0,pattern={get [Symbol.match](){reads++;return true;}};
            try{String.prototype.matchAll.call(null,pattern);}catch(error){print(error instanceof TypeError);}print(reads);
            var bad={[Symbol.match]:false,[Symbol.matchAll]:42};try{String.prototype.matchAll.call(input,bad);}catch(error){print(error instanceof TypeError);}
            var marker={},throwing={[Symbol.match]:false,[Symbol.matchAll](){throw marker;}};
            try{String.prototype.matchAll.call(input,throwing);}catch(error){print(error===marker);}
        "#,
        &[
            "true",
            "true",
            "true",
            "is-regexp,flags,flags:string,method,call",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
            "true",
            "0",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_string_match_all_fallback_uses_intrinsic_creation_and_input_first() {
    assert_output_in_execution_modes(
        r#"
            var original=RegExp,globalDescriptor=Object.getOwnPropertyDescriptor(globalThis,'RegExp'),globalReads=0,descriptor=Object.getOwnPropertyDescriptor(original.prototype,Symbol.matchAll);
            Object.defineProperty(globalThis,'RegExp',{configurable:true,get(){globalReads++;throw 'global';}});
            for(var kind of ['object','primitive']){
                var log=[];
                Object.defineProperty(original.prototype,Symbol.matchAll,{configurable:true,get(){$262.gc();log.push('invoke:get');return function(input){$262.gc();log.push('invoke:'+input.charCodeAt(0));return Object.getPrototypeOf(this)===original.prototype&&this.source==='a'&&this.flags==='g';};}});
                var input={[Symbol.toPrimitive](hint){$262.gc();log.push('input:'+hint);return String.fromCharCode(55296,97);}};
                var pattern=kind==='primitive'?'a':{get [Symbol.match](){log.push('is-regexp');return false;},get [Symbol.matchAll](){log.push('method');return null;},[Symbol.toPrimitive](hint){$262.gc();log.push('pattern:'+hint);return 'a';}};
                print(String.prototype.matchAll.call(input,pattern));print(log.join(','));
            }
            print(globalReads);Object.defineProperty(globalThis,'RegExp',globalDescriptor);Object.defineProperty(original.prototype,Symbol.matchAll,descriptor);
            var pattern=/a/g;pattern[Symbol.matchAll]=null;var iterator=String.prototype.matchAll.call('/a/g',pattern);print(iterator.next().value[0]);
            var hooks=0;Object.defineProperty(String.prototype,Symbol.matchAll,{configurable:true,get(){hooks++;throw 'hook';}});
            var iterator=String.prototype.matchAll.call('a','a');print(iterator.next().value[0]);print(hooks);delete String.prototype[Symbol.matchAll];
        "#,
        &[
            "true",
            "is-regexp,method,input:string,pattern:string,invoke:get,invoke:55296",
            "true",
            "input:string,invoke:get,invoke:55296",
            "0",
            "/a/g",
            "a",
            "0",
        ],
    );
}

#[test]
fn regression_string_match_search_pass_original_receiver_to_custom_methods() {
    assert_output_in_execution_modes(
        r#"
            var input={[Symbol.toPrimitive](){throw 'coerced';}},record={tag:42};
            for(var name of ['match','search']) {
                var sym=Symbol[name],pattern={get [sym](){$262.gc();return function(arg){$262.gc();print(this===pattern);print(arg===input);return record;};}};
                print(String.prototype[name].call(input,pattern)===record);
                var primitiveReads=0;
                for(var pair of [[Number.prototype,1],[String.prototype,'a'],[Boolean.prototype,true],[BigInt.prototype,1n],[Symbol.prototype,Symbol()]]) {
                    Object.defineProperty(pair[0],sym,{configurable:true,get(){primitiveReads++;throw 'primitive-hook';}});
                    var conversions=0,plainInput={[Symbol.toPrimitive](){conversions++;return 'a1true';}};
                    try{var value=String.prototype[name].call(plainInput,pair[1]);print(name==='match'?value!==null:value>=0);}catch(error){print(error instanceof TypeError&&typeof pair[1]==='symbol');}
                    print(conversions===1);delete pair[0][sym];
                }
                print(primitiveReads);
                var reads=0,pattern={get [sym](){reads++;return function(){return 42;};}};
                try{String.prototype[name].call(null,pattern);}catch(error){print(error instanceof TypeError);}print(reads);
                var bad={[sym]:42};try{String.prototype[name].call(input,bad);}catch(error){print(error instanceof TypeError);}
            }
        "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "0", "true", "0", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "0", "true", "0",
            "true",
        ],
    );
}

#[test]
fn regression_string_match_search_fallback_uses_intrinsics_and_conversion_order() {
    assert_output_in_execution_modes(
        r#"
            var original=RegExp,globalDescriptor=Object.getOwnPropertyDescriptor(globalThis,'RegExp'),globalReads=0;
            Object.defineProperty(globalThis,'RegExp',{configurable:true,get(){globalReads++;throw 'global';}});
            for(var name of ['match','search']) {
                var sym=Symbol[name],descriptor=Object.getOwnPropertyDescriptor(original.prototype,sym),log=[];
                Object.defineProperty(original.prototype,sym,{configurable:true,get(){$262.gc();log.push('invoke:get');return function(text){$262.gc();log.push('invoke:'+text.charCodeAt(0));return Object.getPrototypeOf(this)===original.prototype&&this.source==='a';};}});
                var input={[Symbol.toPrimitive](hint){$262.gc();log.push('input:'+hint);return String.fromCharCode(55296,97);}};
                var pattern={get [sym](){log.push('method');return null;},[Symbol.toPrimitive](hint){$262.gc();log.push('pattern:'+hint);return 'a';}};
                if(name==='search')Object.defineProperty(pattern,Symbol.match,{get(){throw 'IsRegExp';}});
                print(String.prototype[name].call(input,pattern));print(log.join(','));
                Object.defineProperty(original.prototype,sym,descriptor);
            }
            print(globalReads);Object.defineProperty(globalThis,'RegExp',globalDescriptor);
            var pattern=/a/;pattern[Symbol.match]=null;print(String.prototype.match.call('/a/',pattern)[0]);
            var pattern=/a/;pattern[Symbol.search]=null;print(String.prototype.search.call('/a/',pattern));
        "#,
        &[
            "true",
            "method,input:string,pattern:string,invoke:get,invoke:55296",
            "true",
            "method,input:string,pattern:string,invoke:get,invoke:55296",
            "0",
            "/a/",
            "0",
        ],
    );
}

#[test]
fn regression_match_all_orders_species_and_preserves_strings_and_setters() {
    assert_output_in_execution_modes(
        r#"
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
            "#,
        &[
            "42",
            "55296",
            "input:string,constructor,species,flags:get,flags:string,construct:55296,lastIndex:get,lastIndex:number,index:set:0,exec:get,exec:55296,match:get,match:string,index:get,index:number,index:set:1",
        ],
    );
}

#[test]
fn regression_match_all_observes_strict_set_errors_and_species_validation() {
    assert_output_in_execution_modes(
        r#"
            for (var phase of ['create','advance']) {
                var marker={},writes=0;
                function Species() {return {exec() {$262.gc();return {0:''};},get lastIndex() {return 0;},set lastIndex(value) {$262.gc();writes++;if (phase==='create'||writes===2) throw marker;}};}
                var receiver={constructor:{[Symbol.species]:Species},flags:'g',lastIndex:0};
                try {var iterator=RegExp.prototype[Symbol.matchAll].call(receiver,'a');iterator.next();print(false);} catch (error) {print(error===marker);}
                print(writes);
            }
            var reads=0;
            for (var method of [Symbol.matchAll,Symbol.split]) {
                var receiver={constructor:{[Symbol.species]:()=>({})},get flags() {reads++;throw 'flags';}};
                try {RegExp.prototype[method].call(receiver,'a');print(false);} catch (error) {print(error instanceof TypeError);}
            }
            print(reads);
            var matcher={};Object.defineProperty(matcher,'lastIndex',{value:0,writable:false});
            var receiver={constructor:{[Symbol.species]:function(){return matcher;}},flags:'g',lastIndex:0};
            try {RegExp.prototype[Symbol.matchAll].call(receiver,'a');print(false);} catch (error) {print(error instanceof TypeError);}
            for (var flags of ['g','gu','gv','']) {
                var writes=[],matchReads=0;
                function Species() {return {exec() {return {get 0() {matchReads++;return '';}};},get lastIndex() {return 0;},set lastIndex(value) {$262.gc();writes.push(value);}};}
                var receiver={constructor:{[Symbol.species]:Species},flags:flags,lastIndex:0};
                RegExp.prototype[Symbol.matchAll].call(receiver,String.fromCodePoint(128512)).next();
                print(writes.join(',')+':'+matchReads);
            }
            "#,
        &[
            "true", "1", "true", "2", "true", "true", "0", "true", "0,1:1", "0,2:1", "0,2:1", "0:0",
        ],
    );
}
