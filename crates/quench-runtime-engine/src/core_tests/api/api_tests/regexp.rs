//! Embedding API regressions: regexp.

use super::*;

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

