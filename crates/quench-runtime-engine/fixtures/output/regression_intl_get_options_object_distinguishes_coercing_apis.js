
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
// expect: 0
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: en
// expect: en
