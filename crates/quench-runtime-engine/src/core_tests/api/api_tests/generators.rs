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
    assert_output_in_program_forms(DISPOSAL_FALLBACK_SCRIPT, "disposal-fallback.js", &expected);
}

const GENERATOR_START_ABRUPT_COMPLETION_SCRIPT: &str = r#"var log=[], reason={token:7};
function* source(){try {log.push('body');yield 11;}catch(e){log.push('catch');return e;}finally{log.push('finally');}}
var g=source();$262.gc();try {g.throw(reason);print(false);}catch(e){print(e===reason);}print(log.length===0);print(g.next().done===true);
var g=source(), result=g.return(19);print(result.done===true && result.value===19);print(log.length===0);print(g.next().value===undefined);
var g=source();print(g.next().value===11);print(g.throw(reason).value===reason);print(log.join('|')==='body|catch|finally');
var params=0;function* defaults(x=(params++,23)){try{yield x;}finally{log.push('unexpected');}}
var g=defaults();print(params===1);try{g.throw(reason);}catch(e){print(e===reason);}print(log.includes('unexpected')===false);
var delegated=(function*(){yield* source();})();try{delegated.throw(reason);print(false);}catch(e){print(e===reason);}print(delegated.next().done===true);
async function check(){
 var effects=[];async function* asyncSource(){try{effects.push('body');yield 31;}catch(e){effects.push('catch');return e;}finally{effects.push('finally');}}
 var g=asyncSource();$262.gc();try{await g.throw(reason);print(false);}catch(e){print(e===reason);}print(effects.length===0);print((await g.next()).done===true);
 var g=asyncSource();var result=await g.return(Promise.resolve(37));print(result.done===true && result.value===37);print(effects.length===0);
 var g=asyncSource();print((await g.next()).value===31);print((await g.throw(reason)).value===reason);print(effects.join('|')==='body|catch|finally');
}
check();
"#;

#[test]
fn regression_generator_start_abrupt_completion_skips_body_handlers() {
    assert_output_in_program_forms(
        GENERATOR_START_ABRUPT_COMPLETION_SCRIPT,
        "generator-completion.js",
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
        ],
    );
}

