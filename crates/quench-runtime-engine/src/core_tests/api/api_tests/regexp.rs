//! Embedding API regressions: regexp.

use super::*;

#[test]
fn regression_regexp_compile_eligibility_survives_prototype_mutation() {
    assert_output_in_execution_modes(
        r#"
            var value=/a/;Object.setPrototypeOf(value,{});$262.gc();print(RegExp.prototype.compile.call(value,'b')===value);
            var value=new(class extends RegExp {})('a');Object.setPrototypeOf(value,RegExp.prototype);$262.gc();try{value.compile('b');print(false);}catch(error){print(error instanceof TypeError);}
            var target=new Proxy(function(){},{get(object,key,receiver){if(key==='prototype')return RegExp.prototype;return Reflect.get(object,key,receiver);}});
            var value=Reflect.construct(RegExp,['a'],target);$262.gc();try{value.compile('b');print(false);}catch(error){print(error instanceof TypeError);}
        "#,
        &["true", "true", "true"],
    );
}

#[test]
fn regression_regexp_entrypoints_preserve_utf16_conversion_and_compile_state() {
    assert_output_in_execution_modes(
        r#"
            function units(text){var result=[];for(var i=0;i<text.length;i++)result.push(text.charCodeAt(i));return result.join(',');}
            var log=[],receiver={get source(){log.push('source');return {[Symbol.toPrimitive](hint){$262.gc();log.push('source:'+hint);return '\ud800';}};},get flags(){log.push('flags');return {[Symbol.toPrimitive](hint){$262.gc();log.push('flags:'+hint);return '\udc00';}};}};
            print(units(RegExp.prototype.toString.call(receiver)));print(log.join(','));
            var receiver=/old/g;Object.setPrototypeOf(receiver,{});var log=[];
            var input={[Symbol.toPrimitive](hint){$262.gc();log.push('input:'+hint);return '\ud800';}},flags={[Symbol.toPrimitive](hint){$262.gc();log.push('flags:'+hint);return 'i';}};
            print(RegExp.prototype.compile.call(receiver,input,flags)===receiver);print(log.join(','));print(Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get.call(receiver).charCodeAt(0));
            var receiver=/old/g;receiver.lastIndex=7;try{receiver.compile('[');}catch(error){print(error instanceof SyntaxError);}print(receiver.source);print(receiver.lastIndex);
            Object.defineProperty(receiver,'lastIndex',{writable:false});try{receiver.compile('new','i');}catch(error){print(error instanceof TypeError);}print(receiver.source);print(receiver.flags);print(receiver.lastIndex);
            var receiver=/a/g,log=[];receiver.lastIndex={[Symbol.toPrimitive](hint){$262.gc();log.push(hint);return 0;}};print(receiver.exec('a')[0]);print(log.join(','));
            var receiver={},log=[];for(var name of ['sticky','unicodeSets','unicode','dotAll','multiline','ignoreCase','global','hasIndices']){(function(name){Object.defineProperty(receiver,name,{get(){$262.gc();log.push(name);return true;}});})(name);}
            print(Object.getOwnPropertyDescriptor(RegExp.prototype,'flags').get.call(receiver));print(log.join(','));
        "#,
        &[
            "47,55296,47,56320",
            "source,source:string,flags,flags:string",
            "true",
            "input:string,flags:string",
            "55296",
            "true",
            "old",
            "7",
            "true",
            "new",
            "i",
            "7",
            "a",
            "number",
            "dgimsuvy",
            "hasIndices,global,ignoreCase,multiline,dotAll,unicode,unicodeSets,sticky",
        ],
    );
}

#[test]
fn regression_regexp_construction_preserves_order_identity_and_descriptors() {
    assert_output_in_execution_modes(
        r#"
            var log=[],pattern={get [Symbol.match](){log.push('is-regexp');return true;},get constructor(){log.push('constructor');return RegExp;},get source(){throw 'source';}};
            print(RegExp(pattern)===pattern);print(log.join(','));
            var log=[],prototype={},pattern={get [Symbol.match](){log.push('is-regexp');return true;},get source(){log.push('source');return {[Symbol.toPrimitive](hint){$262.gc();log.push('source:'+hint);return '\ud800';}};},get flags(){log.push('flags');return {[Symbol.toPrimitive](hint){$262.gc();log.push('flags:'+hint);return 'i';}};}},target=new Proxy(function(){},{get(object,key,receiver){if(key==='prototype'){$262.gc();log.push('prototype');return prototype;}return Reflect.get(object,key,receiver);}});
            var result=Reflect.construct(RegExp,[pattern],target);print(Object.getPrototypeOf(result)===prototype);print(log.join(','));
            print(Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get.call(result).charCodeAt(0));
            var descriptor=Object.getOwnPropertyDescriptor(result,'lastIndex');print([descriptor.value,descriptor.writable,descriptor.enumerable,descriptor.configurable].join(','));
            var pattern=/a/g;Object.defineProperty(pattern,Symbol.match,{get(){return false;}});Object.defineProperty(pattern,'source',{get(){throw 'source';}});Object.defineProperty(pattern,'flags',{get(){throw 'flags';}});
            var result=new RegExp(pattern,'i');print(result.source);print(result.flags);
            var log=[],pattern={[Symbol.match]:true,get constructor(){log.push('constructor');return null;},get source(){log.push('source');return 'a';},get flags(){log.push('flags');return 'i';}};
            var result=RegExp(pattern);print(result.source);print(log.join(','));
        "#,
        &[
            "true",
            "is-regexp,constructor",
            "true",
            "is-regexp,source,flags,prototype,source:string,flags:string",
            "55296",
            "0,true,false,false",
            "a",
            "i",
            "a",
            "constructor,source,flags",
        ],
    );
}

#[test]
fn regression_regexp_match_preserves_utf16_and_unicode_advancement() {
    assert_output_in_execution_modes(
        r#"
            for(var flags of ['g','gu','gv']) {
                var writes='',calls=0,hints='';
                var receiver={get flags(){$262.gc();return {[Symbol.toPrimitive](hint){$262.gc();hints+='flags:'+hint+',';return flags;}};},
                    set lastIndex(value){$262.gc();writes+=value+',';},
                    get lastIndex(){$262.gc();return {[Symbol.toPrimitive](hint){$262.gc();hints+='index:'+hint+',';return 0;}};},
                    get exec(){$262.gc();return function(input){$262.gc();if(calls++)return null;return {get 0(){$262.gc();return {[Symbol.toPrimitive](hint){$262.gc();hints+='match:'+hint+',';return '';}};}};};}
                };
                var result=RegExp.prototype[Symbol.match].call(receiver,String.fromCodePoint(128512)+'a');
                print(writes);print(result.length);print(hints);
            }
            var calls=0;
            var receiver={flags:'g',lastIndex:0,exec(input){$262.gc();if(input.charCodeAt(0)!==55296)throw 'input';if(calls++===2)return null;return {get 0(){$262.gc();return String.fromCharCode(55296+calls);}};}};
            var result=RegExp.prototype[Symbol.match].call(receiver,String.fromCharCode(55296,97));
            $262.gc();print(result.length);print(result[0].charCodeAt(0));print(result[1].charCodeAt(0));
        "#,
        &[
            "0,1,",
            "1",
            "flags:string,match:string,index:number,",
            "0,2,",
            "1",
            "flags:string,match:string,index:number,",
            "0,2,",
            "1",
            "flags:string,match:string,index:number,",
            "2",
            "55297",
            "55298",
        ],
    );
}

#[test]
fn regression_regexp_match_keeps_non_global_identity_and_own_elements() {
    assert_output_in_execution_modes(
        r#"
            var reads=0,writes=0,record={get 0(){reads++;throw 'read';}};
            var receiver={flags:'',set lastIndex(v){writes++;},exec(){return record;}};
            print(RegExp.prototype[Symbol.match].call(receiver,'a')===record);print(reads);print(writes);
            var empty={flags:'g',lastIndex:3,exec(){return null;}};
            print(RegExp.prototype[Symbol.match].call(empty,'a')===null);print(empty.lastIndex);
            var count=0,readonly={flags:'g',exec(){count++;return null;}};
            Object.defineProperty(readonly,'lastIndex',{value:0,writable:false});
            try{RegExp.prototype[Symbol.match].call(readonly,'a');}catch(error){print(error instanceof TypeError);}print(count);
            var marker={},throwing={get flags(){throw marker;}};
            try{RegExp.prototype[Symbol.match].call(throwing,'a');}catch(error){print(error===marker);}
            var symbol={flags:'g',lastIndex:0,exec(){return {0:Symbol()};}};
            try{RegExp.prototype[Symbol.match].call(symbol,'a');}catch(error){print(error instanceof TypeError);}
            var setterCalls=0;
            Object.defineProperty(Array.prototype,'0',{configurable:true,set(value){setterCalls++;}});
            var result=RegExp.prototype[Symbol.match].call(/a/g,'a');
            var descriptor=Object.getOwnPropertyDescriptor(result,'0');
            delete Array.prototype[0];
            print(setterCalls);print(descriptor.value);print(descriptor.writable&&descriptor.enumerable&&descriptor.configurable);
        "#,
        &[
            "true", "0", "0", "true", "0", "true", "0", "true", "true", "0", "a", "true",
        ],
    );
}

#[test]
fn regression_regexp_search_returns_index_without_conversion() {
    assert_output_in_execution_modes(
        r#"
            var reads=0,coercions=0;
            var object={valueOf(){coercions++;throw 'converted';},[Symbol.toPrimitive](){coercions++;throw 'converted';}};
            for(var index of [undefined,'index',-1.5,NaN,-0,Symbol(),1n,object,null]) {
                var receiver={lastIndex:0,exec(){return {get index(){reads++;return index;}};}};
                var actual=RegExp.prototype[Symbol.search].call(receiver,'a');
                print(Object.is(actual,index));
            }
            print(reads);print(coercions);
        "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "9", "0",
        ],
    );
}

const SEARCH_RESTORES_INDEX_SOURCE: &str = r#"
            var log=[],reads=0;
            function previous(){return {tag:41};}
            function result(){return {get index(){$262.gc();log.push('index');return {tag:43};}};}
            var receiver={
                get lastIndex(){$262.gc();if(reads++===0){log.push('previous');return previous();}log.push('current');return 0;},
                set lastIndex(value){$262.gc();log.push(value===0?'reset':'restore:'+value.tag);},
                get exec(){$262.gc();log.push('exec:get');return function(input){$262.gc();log.push('exec:'+input.charCodeAt(0));return result();};}
            };
            var input={[Symbol.toPrimitive](hint){$262.gc();log.push('input:'+hint);return String.fromCharCode(55296,97);}};
            var value=RegExp.prototype[Symbol.search].call(receiver,input);
            print(value.tag);print(log.join(','));
            var writes=0,indexReads=0;
            var missing={get lastIndex(){return writes===0?7:0;},set lastIndex(v){writes++;},exec(){return null;}};
            print(RegExp.prototype[Symbol.search].call(missing,''));print(writes);
            for(var initial of [0,-0,NaN,undefined]) {
                var count=0;
                var stable={get lastIndex(){return initial;},set lastIndex(v){count++;},exec(){return null;}};
                RegExp.prototype[Symbol.search].call(stable,'');print(count);
            }
            var marker={},writesOnThrow=0;
            var throwing={lastIndex:7,exec(){throw marker;}};
            Object.defineProperty(throwing,'lastIndex',{get(){return 7;},set(v){writesOnThrow++;}});
            try{RegExp.prototype[Symbol.search].call(throwing,'a');}catch(error){print(error===marker);}
            print(writesOnThrow);
        "#;

const SEARCH_RESTORES_INDEX_OUTPUT: &[&str] = &[
    "43",
    "input:string,previous,reset,exec:get,exec:55296,current,restore:41,index",
    "-1",
    "2",
    "0",
    "1",
    "1",
    "1",
    "true",
    "1",
];

#[test]
fn regression_regexp_search_restores_index_before_reading_fresh_result() {
    assert_output_in_execution_modes(SEARCH_RESTORES_INDEX_SOURCE, SEARCH_RESTORES_INDEX_OUTPUT);
}

#[test]
fn regression_regexp_split_preserves_conversion_order_and_utf16() {
    assert_output_in_execution_modes(
        r#"
            var log=[];
            function Species(receiver,flags) {log.push('construct:'+flags.charCodeAt(0)+':'+flags.charAt(flags.length-1));return {
                set lastIndex(value) {log.push('set:'+value);},
                get lastIndex() {log.push('index');return {[Symbol.toPrimitive](hint) {log.push('index:'+hint);return 100;}};},
                exec(input) {log.push('exec:'+input.charCodeAt(0));return {get length() {log.push('length');return {[Symbol.toPrimitive](hint) {log.push('length:'+hint);return 2;}};},get 1() {log.push('capture');return 42;}};}
            };}
            var receiver={get constructor() {log.push('constructor');return {[Symbol.species]:Species};},get flags() {log.push('flags');return {[Symbol.toPrimitive](hint) {log.push('flags:'+hint);return String.fromCharCode(55296)+'g';}};}};
            var input={[Symbol.toPrimitive](hint) {log.push('input:'+hint);return String.fromCharCode(55296,97);}};
            var limit={[Symbol.toPrimitive](hint) {log.push('limit:'+hint);return 100;}};
            var output=RegExp.prototype[Symbol.split].call(receiver,input,limit);
            print(output.length);print(output[0]);print(output[1]);print(output[2]);print(log.join(','));
            for (var value of [0,1,2,-1,4294967297,Infinity,NaN]) {
                var result=RegExp.prototype[Symbol.split].call(/,/,'a,b',{[Symbol.toPrimitive]() {return value;}});
                print(result.join(':'));
            }
            var caught=0;
            for (var value of [Symbol(),1n]) {try {RegExp.prototype[Symbol.split].call(/,/,'a,b',{[Symbol.toPrimitive]() {return value;}});} catch(error) {if(error instanceof TypeError)caught++;}}
            print(caught);
        "#,
        &[
            "3",
            "",
            "42",
            "",
            "input:string,constructor,flags,flags:string,construct:55296:y,limit:number,set:0,exec:55296,index,index:number,length,length:number,capture",
            "",
            "a",
            "a:b",
            "a:b",
            "a",
            "",
            "",
            "2",
        ],
    );
}

#[test]
fn regression_regexp_literals_and_species_use_realm_intrinsics() {
    assert_output_in_execution_modes(
        r#"
            var original = RegExp;
            RegExp = null;
            var expression = /a/g;
            print(Object.getPrototypeOf(expression) === original.prototype);
            print(original(expression) === expression);
            expression.constructor = undefined;
            print(expression[Symbol.matchAll]('a').next().value[0]);
            print(expression[Symbol.split]('ba')[0]);
            function shadowed(RegExp) { return /b/.test('b'); }
            print(shadowed(null));
            "#,
        &["true", "true", "a", "b", "true"],
    );
}

#[test]
fn regression_foreign_regexp_realm_has_intrinsic_methods_and_descriptors() {
    assert_output_in_execution_modes(
        r#"
            var other = $262.createRealm().global;
            other.eval('var intrinsic = RegExp; RegExp = null; var expression = /a/g;');
            print(Object.getPrototypeOf(other.expression) === other.intrinsic.prototype);
            print(other.expression.toString());
            print(other.expression.test('a'));
            var descriptor = Object.getOwnPropertyDescriptor(other.intrinsic, 'prototype');
            print(descriptor.writable);
            print(descriptor.enumerable);
            print(descriptor.configurable);
            "#,
        &["true", "/a/g", "true", "false", "false", "false"],
    );
}

#[test]
fn regression_regexp_constructor_uses_internal_source_and_flags() {
    assert_output_in_execution_modes(
        r#"
            var expression = /a/g;
            var gets = 0;
            Object.defineProperty(expression, 'source', {get: function() { gets++; return 'wrong'; }});
            Object.defineProperty(expression, 'flags', {get: function() { gets++; return 'i'; }});
            var cloned = new RegExp(expression);
            print(cloned.source);
            print(cloned.flags);
            print(gets);
            "#,
        &["a", "g", "0"],
    );
}

#[test]
fn regression_regexp_constructor_orders_getters_prototype_and_coercions() {
    assert_output_in_execution_modes(
        r#"
            var events = [];
            var like = {};
            Object.defineProperty(like, Symbol.match, {get: function() { events.push('match'); return true; }});
            Object.defineProperty(like, 'source', {get: function() { events.push('source'); return {toString: function() { events.push('source coercion'); return 'a'; }}; }});
            Object.defineProperty(like, 'flags', {get: function() { events.push('flags'); return {toString: function() { events.push('flags coercion'); return 'g'; }}; }});
            var target = new Proxy(function() {}, {get: function(t, key) { if (key === 'prototype') events.push('prototype'); return Reflect.get(t, key); }});
            var result = Reflect.construct(RegExp, [like], target);
            print(events.join(','));
            print(result.source);
            print(result.flags);
            "#,
        &[
            "match,source,flags,prototype,source coercion,flags coercion",
            "undefined",
            "undefined",
        ],
    );
}

#[test]
fn regression_legacy_braced_unicode_uses_identity_escape_and_quantifier() {
    assert_output_in_execution_modes(
        r#"
            print(/\u{3}/.exec('Auuu')[0]);
            print(/\u{41}/u.exec('Auuu')[0]);
            print(/\u{3}/.test('uuu'));
            print(/\u{3}/.test('A'));
            print(/\u{4A}/.exec('u{4A}')[0]);
            "#,
        &["uuu", "A", "true", "false", "u{4A}"],
    );
}

#[test]
fn regression_regexp_source_escapes_line_terminators_and_preserves_classes() {
    assert_output_in_execution_modes(
        r#"
            var rows = [
                ['\n', '\\n'], ['\\\n', '\\n'], ['\\\\\n', '\\\\\\n'],
                ['\r', '\\r'], ['\\\r', '\\r'],
                ['\u2028', '\\u2028'], ['\\\u2028', '\\u2028'],
                ['\u2029', '\\u2029'], ['\\\u2029', '\\u2029'],
                ['/', '\\/'], ['[/]', '[/]'], ['[\\/]', '[\\/]'],
                ['\\[/\\]', '\\[\\/\\]']
            ];
            var passed = 0;
            for (var row of rows) {
                var expression = new RegExp(row[0]);
                if (expression.source === row[1]) passed++;
                if (eval('/' + expression.source + '/').source === row[1]) passed++;
                if (expression.toString() === '/' + row[1] + '/') passed++;
            }
            print(passed);
            "#,
        &["39"],
    );
}

const RAW_UTF16_PATTERNS_SOURCE: &str = r#"
            var lone = '\uD83D';
            var pair = '\uD83D\uDC38';
            print(new RegExp(lone, 'u').exec(lone)[0].charCodeAt(0));
            print(new RegExp(lone, 'u').source.charCodeAt(0));
            print(eval('/' + lone + '/u').exec(lone)[0].charCodeAt(0));
            print(eval('/[' + pair + ']/').exec(pair)[0].charCodeAt(0));
            print(eval('/[' + pair + ']/u').exec(pair)[0].length);
            print(eval('/' + pair + '?/').exec('') === null);
            print(new RegExp(pair + '?').exec('') === null);
            print(new RegExp('\\uD83D\uDC38', 'u').test(pair));
            print(new RegExp('\uD83D\\uDC38', 'u').test(pair));
            print(new RegExp('\\uD83D\uDC38').test(pair));
            print(new RegExp('\uD83D\\uDC38').test(pair));
            print(new RegExp('\\' + lone).test(lone));
            try { new RegExp('\\' + lone, 'u'); }
            catch (error) { print(error.name); }
            var expression = /a/;
            expression.compile('[' + lone + ']', 'u');
            print(expression.exec(lone)[0].charCodeAt(0));
            print(new RegExp(expression).exec(lone)[0].charCodeAt(0));
            "#;

const RAW_UTF16_PATTERNS_OUTPUT: &[&str] = &[
    "55357",
    "55357",
    "55357",
    "55357",
    "2",
    "true",
    "true",
    "false",
    "false",
    "true",
    "true",
    "true",
    "SyntaxError",
    "55357",
    "55357",
];

#[test]
fn regression_regexp_preserves_raw_utf16_patterns_across_entry_points() {
    assert_output_in_execution_modes(RAW_UTF16_PATTERNS_SOURCE, RAW_UTF16_PATTERNS_OUTPUT);
}

#[test]
fn regression_regexp_control_letters_work_in_classes_and_ranges() {
    assert_output_in_execution_modes(
        r#"
            print(/[\cA]/u.test('\u0001'));
            print(/[\cz]/u.exec('\u001A')[0].charCodeAt(0));
            print(/[\cA-\cZ]/u.test('\u0007'));
            print(/[\cA-\cZ]/u.test('A'));
            print(/[\cA]/v.test('\u0001'));
            print(/[\cA]/.test('\u0001'));
            print(/[\\cA]/u.test('c'));
            "#,
        &["true", "26", "true", "false", "true", "true", "true"],
    );
}

#[test]
fn regression_eval_regexp_class_delimiters_share_literal_scanning() {
    assert_output_in_execution_modes(
        r#"
            print(eval(' /[/]/ ').source);
            print(eval(' /[/]/ ').test('/'));
            print(eval('(/[/]/)').source);
            "#,
        &["[/]", "true", "[/]"],
    );
}
