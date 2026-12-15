//! Embedding API regressions: proxy revocation.

use super::*;

const REVOKED_PROXY_CALL_CONSTRUCT_SOURCE: &str = r#"
            for (var target of [{},()=>42,function(){},class C{},async()=>42,BigInt,Symbol,Function.prototype]) {
                var r=Proxy.revocable(target,{});r.revoke();$262.gc();
                print(typeof r.proxy);
                var outer=new Proxy(r.proxy,{apply() {return 43;},construct() {return {rank:44};}});
                try {print(Reflect.apply(outer,null,[]));}catch(error) {print(error instanceof TypeError);}
                try {print(Reflect.construct(outer,[]).rank);}catch(error) {print(error instanceof TypeError);}
            }
            var events=[],r=Proxy.revocable(function(){},{});r.revoke();
            var list={get length() {events.push('length');$262.gc();return 0;}};
            var ctor=new Proxy(function(){},{construct(target,args,newTarget) {events.push('trap');print(newTarget===r.proxy);return {rank:45};}});
            print(Reflect.construct(ctor,list,r.proxy).rank);print(events.join(','));
            events=[];try {Reflect.apply(r.proxy,null,list);}catch(error) {print(error instanceof TypeError);}print(events.join(','));
            "#;

const REVOKED_PROXY_CALL_CONSTRUCT_OUTPUT: &[&str] = &[
    "object",
    "true",
    "true",
    "function",
    "43",
    "true",
    "function",
    "43",
    "44",
    "function",
    "43",
    "44",
    "function",
    "43",
    "true",
    "function",
    "43",
    "44",
    "function",
    "43",
    "44",
    "function",
    "43",
    "true",
    "true",
    "45",
    "length,trap",
    "true",
    "length",
];

#[test]
fn regression_revoked_proxy_keeps_installed_call_and_construct_methods() {
    assert_output_in_execution_modes(
        REVOKED_PROXY_CALL_CONSTRUCT_SOURCE,
        REVOKED_PROXY_CALL_CONSTRUCT_OUTPUT,
    );
}

const PROXY_PRESENCE_DELETE_REVOCATION_SOURCE: &str = r#"
            for (var remove of [false,true]) {
                for (var fallback of [false,true]) {
                    var symbol=Symbol('entry'),raw={[symbol]:42},events=[];
                    var target=new Proxy(raw,{getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},isExtensible(object) {events.push('extensible');$262.gc();return Reflect.isExtensible(object);}});
                    var handler={};Object.defineProperty(handler,remove?'deleteProperty':'has',{get() {events.push('lookup');revocable.revoke();$262.gc();
                        if (fallback) return null;
                        return function(object,key) {events.push('trap');$262.gc();print(this===handler);print(object===target);print(key===symbol);return remove;};
                    }});
                    var revocable=Proxy.revocable(target,handler);
                    print(remove?Reflect.deleteProperty(revocable.proxy,symbol):Reflect.has(revocable.proxy,symbol));print(events.join(','));
                    try {if (remove) Reflect.deleteProperty(revocable.proxy,symbol);else Reflect.has(revocable.proxy,symbol);}catch(error) {print(error instanceof TypeError);}
                }
                events=[];target=new Proxy({}, {getOwnPropertyDescriptor() {events.push('descriptor');$262.gc();return undefined;},isExtensible() {events.push('extensible');throw new Error('unexpected');}});
                var source=new Proxy(target,{has() {return false;},deleteProperty() {return true;}});
                print(remove?Reflect.deleteProperty(source,'missing'):Reflect.has(source,'missing'));print(events.join(','));
            }
            "#;

const PROXY_PRESENCE_DELETE_REVOCATION_OUTPUT: &[&str] = &[
    "true",
    "true",
    "true",
    "false",
    "lookup,trap,descriptor,extensible",
    "true",
    "true",
    "lookup",
    "true",
    "false",
    "descriptor",
    "true",
    "true",
    "true",
    "true",
    "lookup,trap,descriptor,extensible",
    "true",
    "true",
    "lookup",
    "true",
    "true",
    "descriptor",
];

#[test]
fn regression_proxy_presence_and_delete_keep_captured_targets_after_revocation() {
    assert_output_in_execution_modes(
        PROXY_PRESENCE_DELETE_REVOCATION_SOURCE,
        PROXY_PRESENCE_DELETE_REVOCATION_OUTPUT,
    );
}

const PROXY_INVOCATION_OPERANDS_REVOCATION_SOURCE: &str = r#"
            for (var construct of [false,true]) {
                for (var fallback of [false,true]) {
                    var events=[],arg={rank:47},receiver={rank:46};
                    function Target(value) {$262.gc();events.push('target');return {rank:42,arg:value,receiver:this};}
                    function Destination() {}
                    var handler={};
                    Object.defineProperty(handler,construct?'construct':'apply',{get() {
                        events.push('lookup');revocable.revoke();$262.gc();
                        if (fallback) return null;
                        return function(target,second,third) {
                            $262.gc();events.push('trap');
                            print(this===handler);print(target===Target);
                            print(Array.isArray(construct?second:third));
                            print((construct?third:second)===(construct?Destination:receiver));
                            return {rank:42,arg:(construct?second:third)[0]};
                        };
                    }});
                    var revocable=Proxy.revocable(Target,handler);
                    var result=construct?Reflect.construct(revocable.proxy,[arg],Destination):Reflect.apply(revocable.proxy,receiver,[arg]);
                    print(result.rank);print(result.arg===arg);print(result.arg.rank);print(events.join(','));
                    try {Reflect.apply(revocable.proxy,receiver,[]);}catch(error) {print(error instanceof TypeError);}
                }
            }
            "#;

const PROXY_INVOCATION_OPERANDS_REVOCATION_OUTPUT: &[&str] = &[
    "true",
    "true",
    "true",
    "true",
    "42",
    "true",
    "47",
    "lookup,trap",
    "true",
    "42",
    "true",
    "47",
    "lookup,target",
    "true",
    "true",
    "true",
    "true",
    "true",
    "42",
    "true",
    "47",
    "lookup,trap",
    "true",
    "42",
    "true",
    "47",
    "lookup,target",
    "true",
];

#[test]
fn regression_proxy_invocations_keep_captured_operands_after_revocation() {
    assert_output_in_execution_modes(
        PROXY_INVOCATION_OPERANDS_REVOCATION_SOURCE,
        PROXY_INVOCATION_OPERANDS_REVOCATION_OUTPUT,
    );
}

