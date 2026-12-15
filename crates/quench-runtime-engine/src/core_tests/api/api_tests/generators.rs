//! Embedding API regressions: generators.

use super::*;

const DISPOSAL_FALLBACK_SCRIPT: &str = r#"async function checkDisposal(){
  var reads=0, calls=0, receiver, reason={}, poison={get then(){reads++;throw reason;}};
  for(var absent of [undefined,null]){
    var stack=new AsyncDisposableStack(), resource={[Symbol.asyncDispose]:absent,[Symbol.dispose](){calls++;receiver=this;$262.gc();return poison;}};
    print(stack.use(resource)===resource);print(calls===0);resource[Symbol.dispose]=function(){throw reason;};
    var result=stack.disposeAsync();print(result instanceof Promise);print(stack.disposed);print(receiver===resource);await result;print(reads===0);print(calls===1);
    await stack.disposeAsync();print(calls===1);calls=0;
  }
  var stack=new AsyncDisposableStack(), pending=Promise.withResolvers().promise;
  stack.use({[Symbol.dispose](){return pending;}});await stack.disposeAsync();print(true);
  var syntaxCalls=0;async function syntax(){await using resource={[Symbol.dispose](){syntaxCalls++;$262.gc();return poison;}};print(syntaxCalls===0);}
  await syntax();print(syntaxCalls===1 && reads===0);
  async function syntaxPending(){await using resource={[Symbol.dispose](){return pending;}};}
  await syntaxPending();print(true);
  var events=[], stack=new AsyncDisposableStack();
  stack.use({[Symbol.dispose](){events.push('first');}});stack.use({[Symbol.dispose](){events.push('last');throw reason;}});
  var result=stack.disposeAsync();print(events.join('|')==='last');Promise.resolve().then(()=>events.push('tick'));
  try{await result;print(false);}catch(e){print(e===reason);}print(events.join('|')==='last|first|tick');
  var stack=new AsyncDisposableStack(), first={}, last={};
  stack.use({[Symbol.dispose](){throw first;}});stack.use({[Symbol.dispose](){throw last;}});
  try{await stack.disposeAsync();print(false);}catch(e){print(e instanceof SuppressedError && e.error===first && e.suppressed===last);}
  var stack=new AsyncDisposableStack();stack.use({[Symbol.dispose](){ $262.gc();throw {fresh:43};}});
  try{await stack.disposeAsync();print(false);}catch(e){print(e.fresh===43);}
  var stack=new AsyncDisposableStack();stack.use({[Symbol.asyncDispose](){return poison;},[Symbol.dispose](){print(false);}});
  try{await stack.disposeAsync();print(false);}catch(e){print(e===reason && reads===1);}
  var stack=new AsyncDisposableStack(), gate=Promise.withResolvers(), complete=false;
  stack.use({[Symbol.asyncDispose](){return gate.promise;}});var result=stack.disposeAsync().then(()=>{complete=true;});await Promise.resolve();print(!complete);gate.resolve();await result;print(complete);
  for(var operation of ['adopt','defer']){var stack=new AsyncDisposableStack();if(operation==='adopt')stack.adopt(41,()=>poison);else stack.defer(()=>poison);try{await stack.disposeAsync();print(false);}catch(e){print(e===reason);}}
  var stack=new AsyncDisposableStack(), used={get [Symbol.asyncDispose](){events.push('async');return null;},get [Symbol.dispose](){events.push('sync');return function(){print(this===used);return poison;};}};
  events=[];stack.use(used);print(events.join('|')==='async|sync');var moved=stack.move();print(stack.disposed && !moved.disposed);await moved.disposeAsync();print(reads===3);
  var sync=new DisposableStack();sync.use({[Symbol.dispose](){return poison;}});sync.dispose();print(reads===3);
}
checkDisposal().then(()=>print('done'), e=>{print('unexpected');print(e);});
"#;

#[test]
fn regression_async_disposal_sync_fallback_discards_return_and_rejects_throw() {
    let mut expected = vec!["true"; 35];
    expected.push("done");
    assert_output(
        DISPOSAL_FALLBACK_SCRIPT,
        "disposal-fallback.js",
        &expected,
        PROGRAM_FORMS,
    );
}

