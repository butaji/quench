//! Embedding API regressions: generators.

use super::*;

#[test]
fn regression_generator_loop_return_closes_before_finally_and_awaits_async_cleanup() {
    assert_output_in_execution_modes(
        r#"
'use strict';
async function scenario(mode) {
 const events=[],reason={};
 const source={
  [Symbol.asyncIterator](){return this},
  async next(){events.push('next');return {done:false,value:1}},
  async return(){events.push('close-start');await Promise.resolve();events.push('close-end');if(mode==='reject')throw reason;return {done:true}}
 };
 async function* generator(){try{for await(const value of source){yield value;if(mode==='explicit')return 'explicit'}}finally{events.push('outer-finally')}}
 if(mode==='function'){async function fn(){try{for await(const value of source)return 'function'}finally{events.push('outer-finally')}}const result=await fn();events.push('result:'+result,'observed');print(mode+' '+JSON.stringify(events));return;}
 const iterator=generator();await iterator.next();
 try{const result=await(mode==='explicit'?iterator.next():iterator.return('return'));events.push('result:'+result.value)}catch(error){events.push('reason:'+(error===reason))}
 events.push('observed');print(mode+' '+JSON.stringify(events));
 await Promise.resolve();await Promise.resolve();print(mode+' settled '+JSON.stringify(events));
}
const events=[];const syncSource={[Symbol.iterator](){return this},next(){return {done:false,value:1}},return(){events.push('sync-close');return {done:true}}};function* syncGenerator(){try{for(const value of syncSource)yield value}finally{events.push('sync-finally')}}const sync=syncGenerator();sync.next();print('sync '+JSON.stringify(sync.return('result'))+' '+JSON.stringify(events));
(async()=>{for(const mode of ['return','explicit','reject','function'])await scenario(mode)})().catch(e=>{print('unexpected '+String(e))});

            "#,
        &[
            "sync {\"value\":\"result\",\"done\":true} [\"sync-close\",\"sync-finally\"]",
            "return [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"result:return\",\"observed\"]",
            "return settled [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"result:return\",\"observed\"]",
            "explicit [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"result:explicit\",\"observed\"]",
            "explicit settled [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"result:explicit\",\"observed\"]",
            "reject [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"reason:true\",\"observed\"]",
            "reject settled [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"reason:true\",\"observed\"]",
            "function [\"next\",\"close-start\",\"close-end\",\"outer-finally\",\"result:function\",\"observed\"]",
        ],
    );
}

#[test]
fn regression_async_delegated_return_unwinds_outer_finally() {
    assert_output_in_execution_modes(
        r#"
'use strict';
(async()=>{
 for(const mode of ['sync','async','missing']){
  const events=[];
  const inner=mode==='missing'?{[Symbol.iterator](){return this},next(){return{done:false,value:1}}}:mode==='sync'?(function*(){try{yield 1}finally{events.push('inner-finally')}})():(async function*(){try{yield 1}finally{events.push('inner-finally')}})();
  async function* outer(){try{yield* inner}finally{events.push('outer-finally')}}
  const g=outer();await g.next();print(mode+' '+JSON.stringify(await g.return('return'))+' '+JSON.stringify(events));
 }
})().catch(e=>{print('unexpected '+String(e))});

            "#,
        &[
            "sync {\"value\":\"return\",\"done\":true} [\"inner-finally\",\"outer-finally\"]",
            "async {\"value\":\"return\",\"done\":true} [\"inner-finally\",\"outer-finally\"]",
            "missing {\"value\":\"return\",\"done\":true} [\"outer-finally\"]",
        ],
    );
}

#[test]
fn regression_generator_activation_binds_this_and_new_target() {
    assert_output_in_execution_modes(
        r#"
            function Owner() {
                print((() => eval('new.target'))() === Owner);
                this.sync = function* (read = () => new.target) {
                    print(read() === undefined);
                    yield () => [this, new.target, eval('new.target')];
                };
                this.async = async function* (read = () => new.target) {
                    print(read() === undefined);
                    yield () => [this, new.target, eval('new.target')];
                };
            }
            var owner = new Owner();
            var iterator = owner.sync();
            var read = iterator.next().value;
            $262.gc();
            var values = read();
            print(values[0] === owner);
            print(values[1] === undefined);
            print(values[2] === undefined);
            iterator.next();
            print(read()[0] === owner);
            var strict = function* () { 'use strict'; yield () => this; };
            print(strict.call(7).next().value() === 7);
            var asyncIterator = owner.async();
            asyncIterator.next().then(function (result) {
                $262.gc();
                var read = result.value;
                var values = read();
                print(values[0] === owner);
                print(values[1] === undefined);
                print(values[2] === undefined);
                return asyncIterator.next().then(function () {
                    print(read()[0] === owner);
                });
            });
            "#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true",
        ],
    );
}

#[test]
fn regression_dynamic_eval_bindings_survive_yield_and_await() {
    assert_output_in_execution_modes(
        r#"
            function* syncGenerator() {
                eval('var retained = { value: 42 }');
                yield 0;
                eval('var afterResume = 1');
                $262.gc();
                print(retained.value);
            }
            var iterator = syncGenerator();
            iterator.next();
            $262.gc();
            iterator.next();
            async function asyncFunction() {
                eval('var retained = { value: 43 }');
                await 0;
                eval('var afterResume = 1');
                $262.gc();
                print(retained.value);
            }
            asyncFunction();
            async function* asyncGenerator() {
                eval('var retained = { value: 44 }');
                yield 0;
                await 0;
                eval('var afterResume = 1');
                $262.gc();
                print(retained.value);
            }
            var asyncIterator = asyncGenerator();
            asyncIterator.next().then(function () {
                $262.gc();
                return asyncIterator.next();
            });
            "#,
        &["42", "43", "44"],
    );
}

#[test]
fn regression_async_disposal_sync_fallback_discards_return_and_rejects_throw() {
    let source = r#"async function checkDisposal(){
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
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "disposal-fallback.js").unwrap();
        let path = std::env::temp_dir()
            .join(format!("quench-disposal-fallback-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            let mut expected = vec!["true"; 35];
            expected.push("done");
            assert_eq!(output.lines().as_slice(), expected.as_slice());
        }
    }
}

#[test]
fn regression_generator_start_abrupt_completion_skips_body_handlers() {
    let source = r#"var log=[], reason={token:7};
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
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "generator-completion.js").unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-generator-completion-{}",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(
                output.lines().as_slice(),
                &[
                    "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true", "true", "true", "true", "true", "true",
                    "true", "true", "true", "true"
                ]
            );
        }
    }
}

#[test]
fn regression_caller_censors_script_and_async_contexts() {
    assert_output_in_execution_modes(
        r#"function leaf() { return leaf.caller; }
function indirectCaller() { return (0,eval)('leaf()'); }
print(indirectCaller() === null);
(async function asyncCaller() { print(leaf() === null); })();
print((function* generatorCaller() { yield leaf(); })().next().value === null);
"#,
        &["true", "true", "true"],
    );
}
