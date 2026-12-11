//! Embedding API regressions: intl.

use super::*;

const NUMBER_FORMAT_LEGACY_VIEWS_OBEY_BRAND_AND_METHOD_REALM_SCRIPT: &str = r#"
            var wrapper=Object.create(Intl.NumberFormat.prototype);Intl.NumberFormat.call(wrapper);
            var symbol=Object.getOwnPropertySymbols(wrapper)[0];
            var formatter=new Intl.NumberFormat('en',{style:'percent'});
            var bound=formatter.format;
            print(Intl.NumberFormat.call(formatter,'fr')===formatter && formatter.format===bound && formatter.format(1)==='100%');
            formatter=new Intl.NumberFormat('en',{style:'percent'});
            Object.defineProperty(formatter,symbol,{get(){throw 'read actual formatter fallback';}});
            print(formatter.format(1)==='100%' && formatter.resolvedOptions().style==='percent');
            var reads=0;
            var fresh=Object.create(Intl.NumberFormat.prototype);
            Object.defineProperty(fresh,symbol,{get(){reads++;$262.gc();return new Intl.NumberFormat('en',{style:'percent'});}});
            var getter=Object.getOwnPropertyDescriptor(Intl.NumberFormat.prototype,'format').get;
            print(getter.call(fresh)(1)==='100%' && reads===1);
            print(Intl.NumberFormat.prototype.resolvedOptions.call(fresh).style==='percent' && reads===2);
            for(var name of ['formatToParts','formatRange','formatRangeToParts']){
                var touched=false;
                try{Intl.NumberFormat.prototype[name].call(fresh,{valueOf(){touched=true;return 1;}},2);print(false);}catch(e){print(e instanceof TypeError && !touched && reads===2);}
            }
            var plain={};Object.defineProperty(plain,symbol,{get(){throw 'read non-instance fallback';}});
            try{getter.call(plain);print(false);}catch(e){print(e instanceof TypeError);}
            var foreign=$262.createRealm().global;
            var foreignWrapper=Object.create(foreign.Intl.NumberFormat.prototype);foreign.Intl.NumberFormat.call(foreignWrapper);
            print(Intl.NumberFormat.call(foreignWrapper)!==foreignWrapper);
            try{getter.call(foreignWrapper);print(false);}catch(e){print(e instanceof TypeError);}
            var other=new foreign.Intl.NumberFormat('en');
            print(getter.call(other)(1)==='1');
            print(Object.getPrototypeOf(foreign.Intl.NumberFormat.prototype.resolvedOptions.call(formatter))===foreign.Object.prototype);
            for(var name of ['formatToParts','formatRangeToParts']){
                var parts=foreign.Intl.NumberFormat.prototype[name].call(formatter,1,2);
                print(Object.getPrototypeOf(parts)===foreign.Array.prototype && parts.every(part=>Object.getPrototypeOf(part)===foreign.Object.prototype));
            }
            "#;

#[test]
fn regression_number_format_legacy_views_obey_brand_and_method_realm() {
    assert_output_in_execution_modes(
        NUMBER_FORMAT_LEGACY_VIEWS_OBEY_BRAND_AND_METHOD_REALM_SCRIPT,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true",
        ],
    );
}

#[test]
fn regression_number_format_coerces_mathematical_inputs_once() {
    assert_output_in_execution_modes(
        r#"
            var formatter=new Intl.NumberFormat('en');
            for(var method of ['formatRange','formatRangeToParts']){
                var trace=[];var startCalls=0,endCalls=0;
                var start={[Symbol.toPrimitive](hint){trace.push('start:'+hint);$262.gc();if(startCalls++)throw 'coerced start twice';return '9007199254740993';}};
                var end={[Symbol.toPrimitive](hint){trace.push('end:'+hint);$262.gc();if(endCalls++)throw 'coerced end twice';return '9007199254740994';}};
                var result=formatter[method](start,end);
                print(trace.join(',')==='start:number,end:number');
                print(method==='formatRange'?result==='9,007,199,254,740,993–9,007,199,254,740,994':result.filter(part=>part.source==='startRange'&&part.type==='integer').map(part=>part.value).join('')==='9007199254740993' && result.filter(part=>part.source==='endRange'&&part.type==='integer').map(part=>part.value).join('')==='9007199254740994');
                var touched=false;
                try{formatter[method](Symbol(),{valueOf(){touched=true;return 2;}});print(false);}catch(e){print(e instanceof TypeError && !touched);}
                var thrown={};
                try{formatter[method](NaN,{valueOf(){$262.gc();throw thrown;}});print(false);}catch(e){print(e===thrown);}
            }
            print(formatter.format({[Symbol.toPrimitive](hint){$262.gc();return '9007199254740993';}})==='9,007,199,254,740,993');
            print(formatter.format({valueOf(){$262.gc();return 9007199254740993n;}})==='9,007,199,254,740,993');
            "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
        ],
    );
}

const SEGMENTER_DERIVES_FRESH_RECORDS_FROM_OWNED_INPUT_SCRIPT: &str = r#"
            for(var granularity of ['grapheme','word','sentence']){
                var source=granularity==='grapheme'?'AB':granularity==='word'?'hi there':'Hi. Bye.';
                var segments=new Intl.Segmenter('en',{granularity}).segment(source);
                var first=segments.containing(0);var again=segments.containing(0);
                print(first!==again && first.segment===again.segment && first.input===source);
                first.segment='changed';first.index=999;first.input='changed';first.isWordLike=false;
                print(segments.containing(0).segment===again.segment && segments.containing(0).index===0);
                var left=segments[Symbol.iterator](),right=segments[Symbol.iterator]();
                var a=left.next().value,b=right.next().value;
                print(a!==b && a!==again && a.segment===again.segment);
                a.segment='changed';a.index=999;
                print(segments.containing(0).segment===again.segment && right.next().value.index>0);
                var record=segments.containing({[Symbol.toPrimitive](hint){$262.gc();print(hint==='number');return 0;}});
                print(record.segment===again.segment);
                print(Object.keys(record).join(',')===(granularity==='word'?'segment,index,input,isWordLike':'segment,index,input'));
                print(Object.keys(record).every(key=>{var d=Object.getOwnPropertyDescriptor(record,key);return d.writable&&d.enumerable&&d.configurable;}));
                print(segments.containing(NaN).index===0 && segments.containing(-0.9).index===0 && segments.containing(Infinity)===undefined && segments.containing(-Infinity)===undefined && segments.containing(source.length)===undefined);
            }
            var segments=new Intl.Segmenter('en').segment({[Symbol.toPrimitive](hint){$262.gc();print(hint==='string');return '\ud800😀\udfff';}});
            var list=Array.from(segments);
            print(list.length===3 && list[0].segment.charCodeAt(0)===55296 && list[1].segment==='😀' && list[2].segment.charCodeAt(0)===57343);
            print(list.map(value=>value.index).join(',')==='0,1,3' && segments.containing(2).segment==='😀');
            var iterator=segments[Symbol.iterator](),prototype=Object.getPrototypeOf(iterator);
            print(Object.getPrototypeOf(prototype)===Iterator.prototype && Object.prototype.toString.call(iterator)==='[object Segmenter String Iterator]' && Object.prototype.toString.call(segments)==='[object Object]');
            var next=Object.getOwnPropertyDescriptor(prototype,'next');var tag=Object.getOwnPropertyDescriptor(prototype,Symbol.toStringTag);
            print(next.value.name==='next' && next.value.length===0 && next.writable && !next.enumerable && next.configurable && !tag.writable && !tag.enumerable && tag.configurable);
            print(iterator[Symbol.iterator]()===iterator);
            try{prototype.next.call([][Symbol.iterator]());print(false);}catch(e){print(e instanceof TypeError);}
            try{Object.getPrototypeOf([][Symbol.iterator]()).next.call(iterator);print(false);}catch(e){print(e instanceof TypeError);}
            try{segments.containing(Symbol());print(false);}catch(e){print(e instanceof TypeError);}
            try{segments.containing(1n);print(false);}catch(e){print(e instanceof TypeError);}
            var thrown={};try{segments.containing({valueOf(){$262.gc();throw thrown;}});print(false);}catch(e){print(e===thrown);}
            print(Array.from(new Intl.Segmenter().segment('')).length===0);
            "#;

#[test]
fn regression_segmenter_derives_fresh_records_from_owned_input() {
    assert_output_in_execution_modes(
        SEGMENTER_DERIVES_FRESH_RECORDS_FROM_OWNED_INPUT_SCRIPT,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true",
        ],
    );
}

#[test]
fn regression_segmenter_and_iterator_results_use_method_realm() {
    assert_output_in_execution_modes(
        r#"
            var foreign=$262.createRealm().global;
            var segmenter=new Intl.Segmenter('en');
            var local=segmenter.segment('AB');
            print(Object.getPrototypeOf(foreign.Intl.Segmenter.prototype.resolvedOptions.call(segmenter))===foreign.Object.prototype);
            var source=foreign.Intl.Segmenter.prototype.segment.call(segmenter,'AB');
            var foreignSegments=new foreign.Intl.Segmenter('en').segment('AB');
            print(Object.getPrototypeOf(source)===Object.getPrototypeOf(foreignSegments));
            print(Object.getPrototypeOf(foreignSegments.containing.call(local,0))===foreign.Object.prototype);
            var foreignIterator=foreignSegments[Symbol.iterator].call(local);
            var iterator=local[Symbol.iterator]();
            print(Object.getPrototypeOf(foreignIterator)===Object.getPrototypeOf(foreignSegments[Symbol.iterator]()));
            print(Object.getPrototypeOf(Object.getPrototypeOf(foreignIterator))===foreign.Iterator.prototype);
            var next=Object.getPrototypeOf(foreignIterator).next;
            var result=next.call(iterator);
            print(Object.getPrototypeOf(result)===foreign.Object.prototype && Object.getPrototypeOf(result.value)===foreign.Object.prototype);
            var result=Object.getPrototypeOf(iterator).next.call(foreignIterator);
            print(Object.getPrototypeOf(result)===Object.prototype && Object.getPrototypeOf(result.value)===Object.prototype);
            print(Object.getPrototypeOf(foreign.Iterator.from([1]).map(value=>value).next())===foreign.Object.prototype);
            var prototype=foreign.Iterator.prototype;var object=foreign.Object.prototype;
            foreign.Iterator={};foreign.Object={};$262.gc();
            var iterator=foreignSegments[Symbol.iterator]();
            print(Object.getPrototypeOf(Object.getPrototypeOf(iterator))===prototype && Object.getPrototypeOf(iterator.next())===object);
            "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true",
        ],
    );
}

const LIST_FORMAT_USES_CACHED_ITERATOR_AND_EXACT_STRING_VIEWS_SCRIPT: &str = r#"
            var formatter=new Intl.ListFormat('en');
            for(var method of ['format','formatToParts']){
                var trace=[];
                function step(index){return {get done(){trace.push('done');$262.gc();return index===2;},get value(){trace.push('value');$262.gc();return index===0?'A':'B';}};}
                function next(){trace.push('next');$262.gc();Object.defineProperty(this,'next',{value:function(){throw 'reread next';},configurable:true});return step(this.index++);}
                var source={get [Symbol.iterator](){trace.push('iterator');$262.gc();return function(){trace.push('factory');$262.gc();return {index:0,get next(){trace.push('get-next');$262.gc();return next;}};};}};
                var result=formatter[method](source);
                print((method==='format'?result:result.map(part=>part.value).join(''))==='A and B');
                print(trace.join(',')==='iterator,factory,get-next,next,done,value,next,done,value,next,done');
                for(var phase of ['next','done','value','non-object','invalid']){
                    var closed=0;var thrown={};
                    var source={[Symbol.iterator](){return {next(){if(phase==='next')throw thrown;if(phase==='non-object')return 7;return {get done(){if(phase==='done')throw thrown;return false;},get value(){if(phase==='value')throw thrown;return 7;}};},return(){closed++;$262.gc();throw 'close failure';}};}};
                    try{formatter[method](source);print(false);}catch(e){print((phase==='invalid'||phase==='non-object'?e instanceof TypeError:e===thrown) && closed===(phase==='invalid'?1:0));}
                }
                for(var close of ['throw-getter','throw-call','primitive','noncallable','missing']){
                    var closed=0;
                    var source={[Symbol.iterator](){return {next(){return {done:false,value:7};},get return(){closed++;$262.gc();if(close==='throw-getter')throw {};if(close==='noncallable')return 7;if(close==='missing')return undefined;return function(){closed++;$262.gc();if(close==='throw-call')throw {};return 7;};}};}};
                    try{formatter[method](source);print(false);}catch(e){print(e instanceof TypeError && closed===(close==='throw-call'||close==='primitive'?2:1));}
                }
                var units=['\ud800','\udfff'];
                var result=formatter[method](units);
                var text=method==='format'?result:result.map(part=>part.value).join('');
                print(text.length===7 && text.charCodeAt(0)===55296 && text.charCodeAt(6)===57343);
                print((method==='format'?formatter[method](undefined)==='':formatter[method](undefined).length===0));
                var touched=false;
                try{Intl.ListFormat.prototype[method].call({}, {get [Symbol.iterator](){touched=true;}});print(false);}catch(e){print(e instanceof TypeError && !touched);}
            }
            var foreign=$262.createRealm().global;
            var parts=foreign.Intl.ListFormat.prototype.formatToParts.call(formatter,['A','B']);
            print(Object.getPrototypeOf(parts)===foreign.Array.prototype && parts.every(part=>Object.getPrototypeOf(part)===foreign.Object.prototype));
            var parts=Intl.ListFormat.prototype.formatToParts.call(new foreign.Intl.ListFormat('en'),['A','B']);
            print(Object.getPrototypeOf(parts)===Array.prototype && parts.every(part=>Object.getPrototypeOf(part)===Object.prototype));
            "#;

#[test]
fn regression_list_format_uses_cached_iterator_and_exact_string_views() {
    assert_output_in_execution_modes(
        LIST_FORMAT_USES_CACHED_ITERATOR_AND_EXACT_STRING_VIEWS_SCRIPT,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
        ],
    );
}

const INTL_SUPPORTED_LOCALES_SHARE_ORDER_VALIDATION_AND_REALMS_SCRIPT: &str = r#"
            var kinds=['RelativeTimeFormat','Segmenter','Collator','NumberFormat','DateTimeFormat','PluralRules','DurationFormat','ListFormat','DisplayNames'];
            var foreign=$262.createRealm().global;
            for(var kind of kinds){
                var method=Intl[kind].supportedLocalesOf;
                var descriptor=Object.getOwnPropertyDescriptor(Intl[kind],'supportedLocalesOf');
                var trace=[];
                var list=new Proxy({0:{toString(){trace.push('locale');$262.gc();return 'EN';}},1:'en',2:'fr',length:3},{
                    get(value,key){trace.push(key==='length'?'length':'index:'+key);$262.gc();return Reflect.get(value,key);},
                    has(value,key){trace.push('has:'+key);$262.gc();return Reflect.has(value,key);}
                });
                var options={get localeMatcher(){trace.push('matcher');$262.gc();return {toString(){trace.push('matcher-string');$262.gc();return 'lookup';}};}};
                var result=method.call(null,list,options);
                print(result.join(',')==='en,fr' && trace.join(',')==='length,has:0,index:0,locale,has:1,index:1,has:2,index:2,matcher,matcher-string');
                print(method.name==='supportedLocalesOf' && method.length===1 && descriptor.writable && descriptor.configurable && !descriptor.enumerable);
                var element=Object.getOwnPropertyDescriptor(result,'0');
                var length=Object.getOwnPropertyDescriptor(result,'length');
                print(element.writable && element.enumerable && element.configurable && length.writable && !length.enumerable && !length.configurable && method(['en'])!==method(['en']));
                var touched=false;
                try{method(['bad_locale'],{get localeMatcher(){touched=true;}});print(false);}catch(e){print(e instanceof RangeError && !touched);}
                try{method([7],null);print(false);}catch(e){print(e instanceof TypeError);}
                try{method([],null);print(false);}catch(e){print(e instanceof TypeError);}
                try{method([],{localeMatcher:'invalid'});print(false);}catch(e){print(e instanceof RangeError);}
                try{method([],{localeMatcher:Symbol()});print(false);}catch(e){print(e instanceof TypeError);}
                touched=false;
                Object.defineProperty(Number.prototype,'localeMatcher',{configurable:true,get(){touched=true;$262.gc();return 'best fit';}});
                print(method([],7).length===0 && touched);
                delete Number.prototype.localeMatcher;
                var thrown={};
                try{method({get length(){throw thrown;}},null);print(false);}catch(e){print(e===thrown);}
                print(Object.getPrototypeOf(foreign.Intl[kind].supportedLocalesOf(['en']))===foreign.Array.prototype);
            }
            print(Object.getPrototypeOf(foreign.Intl.getCanonicalLocales(['en']))===foreign.Array.prototype);
            "#;

#[test]
fn regression_intl_supported_locales_share_order_validation_and_realms() {
    assert_output_in_execution_modes(
        INTL_SUPPORTED_LOCALES_SHARE_ORDER_VALIDATION_AND_REALMS_SCRIPT,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true",
        ],
    );
}

const INTL_LOCALE_CLONES_SLOTS_AND_ORDERS_CONSTRUCTOR_EFFECTS_SCRIPT: &str = r#"
            var original=new Intl.Locale('en-US');
            original.toString=function(){throw 'stringified existing Locale';};
            original[Symbol.toPrimitive]=function(){throw 'coerced existing Locale';};
            print(new Intl.Locale(original).toString());
            print(Intl.getCanonicalLocales([original]).join(','));
            var trace=[];
            var tag={toString(){trace.push('tag');$262.gc();return 'en';}};
            var options={get language(){trace.push('language');$262.gc();return 'fr';}};
            var target=new Proxy(function(){},{get(value,key){if(key==='prototype'){trace.push('prototype');$262.gc();return {marker:'kept'};}return Reflect.get(value,key);}});
            var value=Reflect.construct(Intl.Locale,[tag,options],target);
            print(trace.join(','));
            print(Object.getPrototypeOf(value).marker);
            print(Intl.Locale.prototype.toString.call(value));
            var record=Proxy.revocable(function(){},{get(value,key){if(key==='prototype'){record.revoke();return {marker:'revoked'};}return Reflect.get(value,key);}});
            print(Object.getPrototypeOf(Reflect.construct(Intl.Locale,['en'],record.proxy)).marker);
            try{new Intl.Locale('bad_locale',null);print(false);}catch(e){print(e instanceof TypeError);}
            try{new Intl.Locale('bad_locale',{get language(){throw 'read invalid tag options';}});print(false);}catch(e){print(e instanceof RangeError);}
            var thrown={};
            try{Reflect.construct(Intl.Locale,[],new Proxy(function(){},{get(){throw thrown;}}));print(false);}catch(e){print(e===thrown);}
            for(var prototype of [function(){},new Proxy({},{}),[]]) {
                var target=new Proxy(function(){},{get(value,key){return key==='prototype'?prototype:Reflect.get(value,key);}});
                print(Object.getPrototypeOf(Reflect.construct(Intl.Locale,['en'],target))===prototype);
            }
            var foreign=$262.createRealm().global;
            var target=foreign.Function('');target.prototype=undefined;
            print(Object.getPrototypeOf(Reflect.construct(Intl.Locale,['en'],target))===foreign.Intl.Locale.prototype);
            var foreignLocale=new foreign.Intl.Locale('de');foreignLocale.toString=function(){throw 'foreign toString';};
            print(new Intl.Locale(foreignLocale).toString());
            "#;

#[test]
fn regression_intl_locale_clones_slots_and_orders_constructor_effects() {
    assert_output_in_execution_modes(
        INTL_LOCALE_CLONES_SLOTS_AND_ORDERS_CONSTRUCTOR_EFFECTS_SCRIPT,
        &[
            "en-US",
            "en-US",
            "prototype,tag,language",
            "kept",
            "fr",
            "revoked",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "de",
        ],
    );
}

#[test]
fn regression_intl_locale_derived_results_use_method_realm_intrinsics() {
    assert_output_in_execution_modes(
        r#"
            var source=new Intl.Locale('en');
            Object.setPrototypeOf(source,{marker:'source prototype'});
            var maximum=Intl.Locale.prototype.maximize.call(source);
            var minimum=Intl.Locale.prototype.minimize.call(source);
            print(Object.getPrototypeOf(maximum)===Intl.Locale.prototype);
            print(Object.getPrototypeOf(minimum)===Intl.Locale.prototype);
            print(maximum.toString());print(minimum.toString());
            class CustomLocale extends Intl.Locale {}
            var custom=new CustomLocale('en');
            print(Object.getPrototypeOf(custom.maximize())===Intl.Locale.prototype);
            print(Object.getPrototypeOf(custom.minimize())===Intl.Locale.prototype);
            var foreign=$262.createRealm().global;
            print(Object.getPrototypeOf(foreign.Intl.Locale.prototype.maximize.call(source))===foreign.Intl.Locale.prototype);
            print(Object.getPrototypeOf(foreign.Intl.Locale.prototype.minimize.call(source))===foreign.Intl.Locale.prototype);
            print(Object.getPrototypeOf(Intl.Locale.prototype.maximize.call(new foreign.Intl.Locale('en')))===Intl.Locale.prototype);
            "#,
        &[
            "true",
            "true",
            "en-Latn-US",
            "en",
            "true",
            "true",
            "true",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_intl_constructor_prototypes_precede_option_effects() {
    assert_output_in_execution_modes(
        r#"
            var names=['Collator','NumberFormat','DateTimeFormat','PluralRules','RelativeTimeFormat','ListFormat','Segmenter','DisplayNames','DurationFormat'];
            for(var kind of names) {
                var trace=[];
                var locales={get length(){trace.push('length');$262.gc();return 1;},0:{toString(){trace.push('locale');$262.gc();return 'en';}}};
                var options={get localeMatcher(){trace.push('matcher');$262.gc();return 'lookup';},type:kind==='DisplayNames'?'language':kind==='ListFormat'?'conjunction':'cardinal'};
                var target=new Proxy(function(){},{get(value,key){if(key==='prototype'){trace.push('prototype');$262.gc();return {marker:'expected'};}return Reflect.get(value,key);}});
                var result=Reflect.construct(Intl[kind],[locales,options],target);
                print(trace.join(',')==='prototype,length,locale,matcher');
                print(Object.getPrototypeOf(result).marker==='expected');
            }
            for(var kind of names) {
                var record=Proxy.revocable(function(){},{get(value,key){if(key==='prototype'){record.revoke();return {marker:'kept'};}return Reflect.get(value,key);}});
                var result=Reflect.construct(Intl[kind],['en',{type:kind==='DisplayNames'?'language':kind==='ListFormat'?'conjunction':'cardinal'}],record.proxy);
                print(Object.getPrototypeOf(result).marker==='kept');
            }
            var foreign=$262.createRealm().global;
            for(var kind of names) {
                var target=foreign.Function('');target.prototype=undefined;
                var result=Reflect.construct(Intl[kind],['en',{type:kind==='DisplayNames'?'language':kind==='ListFormat'?'conjunction':'cardinal'}],target);
                print(Object.getPrototypeOf(result)===foreign.Intl[kind].prototype);
            }
            var first=new Intl.DurationFormat('en'),second=new Intl.DurationFormat('en');
            print(first.format===second.format);
            print(Object.prototype.hasOwnProperty.call(first,'format'));
            print(Object.getOwnPropertyDescriptor(Intl.DurationFormat.prototype,'format').value===first.format);
            "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "false", "true",
        ],
    );
}

#[test]
fn regression_intl_get_options_object_distinguishes_coercing_apis() {
    assert_output_in_execution_modes(
        r#"
            var reads=0;
            Object.defineProperty(Number.prototype,'localeMatcher',{configurable:true,get(){reads++;throw 'primitive options were read';}});
            for(var kind of ['DisplayNames','DurationFormat','ListFormat','Segmenter']) {
                for(var value of [null,true,false,0,42,'x',Symbol('x'),1n]) {
                    try{new Intl[kind]('en',value);print(false);}catch(e){print(e instanceof TypeError);}
                }
            }
            print(reads);
            delete Number.prototype.localeMatcher;
            for(var kind of ['NumberFormat','PluralRules','RelativeTimeFormat','DateTimeFormat']) {
                print(new Intl[kind]('en',7).resolvedOptions().locale==='en');
            }
            for(var kind of ['DisplayNames','DurationFormat','ListFormat','Segmenter']) {
                var options=new Number(7);options.type=kind==='DisplayNames'?'language':'conjunction';options.style='short';options.granularity='word';
                print(new Intl[kind]('en',options).resolvedOptions().locale==='en');
            }
            print(new Intl.NumberFormat(new Intl.Locale('en')).resolvedOptions().locale);
            print(new Intl.NumberFormat([,'EN','en']).resolvedOptions().locale);
            "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "0",
            "true", "true", "true", "true", "true", "true", "true", "true", "en", "en",
        ],
    );
}

#[test]
fn regression_collator_uses_one_canonical_locale_list() {
    assert_output_in_execution_modes(
        r#"
            var trace=[];
            var locales=new Proxy({length:3,0:{toString(){trace.push('locale');$262.gc();return 'EN';}},2:'en'}, {
                get(target,key){trace.push('get:'+String(key));$262.gc();return target[key];},
                has(target,key){trace.push('has:'+String(key));$262.gc();return key in target;}
            });
            var options={get usage(){trace.push('usage');$262.gc();return 'sort';}};
            print(Math.sign('a'.localeCompare('b',locales,options)));
            print(trace.join(','));
            trace=[];
            print(new Intl.Collator(locales,options).resolvedOptions().locale);
            print(trace.join(','));
            print(Intl.getCanonicalLocales([,new Intl.Locale('en'), 'EN']).join(','));
            print(new Intl.Collator(new Intl.Locale('en')).resolvedOptions().locale);
            try{new Intl.Collator(['en','bad_locale']);print('missed');}catch(e){print(e instanceof RangeError);}
            var once=0;
            print('a'.localeCompare('b',[{toString(){if(++once>1)throw 'twice';return 'en';}}]));
            print(once);
            "#,
        &[
            "-1",
            "get:length,has:0,get:0,locale,has:1,has:2,get:2,usage",
            "en",
            "get:length,has:0,get:0,locale,has:1,has:2,get:2,usage",
            "en",
            "en",
            "true",
            "-1",
            "1",
        ],
    );
}

#[test]
fn regression_intl_german_date_format_ignores_string_split_override() {
    assert_output_in_execution_modes(
        r#"
            var possibleAnswers = ["1.1.1970", "2.1.1970", "3.1.1970"];
            var replacements = ["", "x-foo", "de-u-co", "en-US"];
            for (var index = 0; index < replacements.length; index++) {
                String.prototype[Symbol.split] = function() { return [replacements[index]]; };
                var formatted = Intl.DateTimeFormat("de", { timeZone: "UTC" }).format(86400000);
                print(formatted);
                print(possibleAnswers.includes(formatted));
            }
            "#,
        &[
            "2.1.1970", "true", "2.1.1970", "true", "2.1.1970", "true", "2.1.1970", "true",
        ],
    );
}
