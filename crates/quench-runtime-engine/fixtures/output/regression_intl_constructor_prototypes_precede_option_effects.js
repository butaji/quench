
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
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: false
// expect: true
