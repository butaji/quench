
            for (var abrupt of ['return', 'break']) {
                var calls=0, caught=0, finalized=0, steps=0;
                var iterable={[Symbol.iterator](){return {
                    next(){if(++steps>3)throw 'continued after close';return {done:false};},
                    return(){calls++;throw 42;}
                };}};
                var body=abrupt==='return'
                    ? 'for(var x of iterable){try{return;}catch(e){caught++;}finally{finalized++;}}'
                    : 'for(var x of iterable){try{break;}catch(e){caught++;}finally{finalized++;}}';
                try { Function('iterable', body)(iterable); print(false); }
                catch(e) { print(e===42); }
                print(calls);print(caught);print(finalized);
            }
            
// expect: true
// expect: 1
// expect: 0
// expect: 1
// expect: true
// expect: 1
// expect: 0
// expect: 1
