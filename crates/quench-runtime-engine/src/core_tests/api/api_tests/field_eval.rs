//! Embedding API regressions: field eval.

use super::*;

const STATIC_FIELD_INITIALIZERS_KEEP_EVAL_CONTEXT_AND_CALLER_BOUNDARY_PROGRAM: &str = r#"var outside=41, log=[];
class Base {static value=7;}
class Fields extends Base {
 static first=(log.push('first'),11);
 static result=eval('super.value + this.first');
 static target=eval('new.target');
 static identity=eval('this');
 static binding=eval('Fields');
 static local=eval('var outside=13; outside');
 static captured=eval('() => super.value + this.first');
 static rejected=(() => {try {eval('arguments');return false;}catch(e){return e instanceof SyntaxError;}})();
 static last=(log.push('last'),19);
}
print(log.join('|')); print(Fields.result===18); print(Fields.target===undefined); print(Fields.identity===Fields); print(Fields.binding===Fields); print(Fields.local===13); print(outside===41); print(Fields.rejected===true);
$262.gc(); print(Fields.captured()===18);
Fields.first=23; print(Fields.captured()===30);
var events=[];
try {class Abrupt { static before=events.push('before'); static error=(() => {throw 37;})(); static after=events.push('after'); }} catch(e){print(e===37);}
print(events.join('|')==='before');
var retained=[];
for(var i=0;i<2;i++){let value=i; class Scoped {static field=eval('() => value');} retained.push(Scoped);}
$262.gc(); print(retained[0].field()===0); print(retained[1].field()===1);
function sloppy(){return sloppy.caller;}
function outer(){class Caller {static value=sloppy();} return Caller.value;}
print(outer()===null);
"#;

const STATIC_FIELD_INITIALIZERS_KEEP_EVAL_CONTEXT_AND_CALLER_BOUNDARY_OUTPUT: &[&str] = &[
    "first|last",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
];

#[test]
fn regression_static_field_initializers_keep_eval_context_and_caller_boundary() {
    let source = STATIC_FIELD_INITIALIZERS_KEEP_EVAL_CONTEXT_AND_CALLER_BOUNDARY_PROGRAM;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "static-field-context.js").unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-static-field-context-{}",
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
                STATIC_FIELD_INITIALIZERS_KEEP_EVAL_CONTEXT_AND_CALLER_BOUNDARY_OUTPUT
            );
        }
    }
}

#[test]
fn regression_compiled_field_eval_retains_binding_site_scope() {
    assert_output_in_execution_modes(
        r#"{
 class C {
  static field=eval("C");
  static read=eval("()=>C");
  static write=eval("()=>{try{C=1;}catch(e){return e instanceof TypeError;}}");
 }
 print(C.field===C);var Saved=C;C=null;$262.gc();print(Saved.read()===Saved);print(Saved.write());
}
{
 let C=class Inner {
  static field=eval("Inner");
  static read=eval("()=>Inner");
 };
 print(C.field===C);var Named=C;C=null;$262.gc();print(Named.read()===Named);
}
try{let C=class {static field=eval("C");};}catch(e){print(e instanceof ReferenceError);}
function make(value){let outer=value;class C {static read=eval("()=>[C,outer]");}return C;}
var first=make(7),second=make(9);$262.gc();print(first.read()[0]===first);print(first.read()[1]);print(second.read()[0]===second);print(second.read()[1]);
{
 class C {field=eval("C");read=eval("()=>C");}
 var instance=new C();var InstanceClass=C;C=null;$262.gc();print(instance.field===InstanceClass);print(instance.read()===InstanceClass);
}
"#,
        &[
            "true", "true", "true", "true", "true", "true", "true", "7", "true", "9", "true",
            "true",
        ],
    );
}

#[test]
fn regression_field_context_survives_eval_arrows_and_stops_at_ordinary_functions() {
    assert_output_in_execution_modes(
        r#"class Base {get value(){return 5;}}
class Static {
 static direct=eval('()=>eval("arguments")');
 static nested=eval('()=>eval(`eval("arguments")`)');
 static normal=eval('(function(){return eval("arguments.length");})');
 static fromNormal=eval('(function(v){return ()=>eval("arguments[0]");})(13)');
 static receiver=eval('()=>eval("this")');
 static target=eval('()=>eval("new.target")');
}
class Instance extends Base {
 #hidden=21;
 direct=eval('()=>eval("arguments")');
 nested=eval('()=>eval(`eval("arguments")`)');
 normal=eval('(function(){return eval("arguments.length");})');
 fromNormal=eval('(function(v){return ()=>eval("arguments[0]");})(17)');
 privateRead=eval('()=>eval("this.#hidden")');
 superRead=eval('()=>eval("super.value")');
 receiver=eval('()=>eval("this")');
 target=eval('()=>eval("new.target")');
 invalidSuper=eval('()=>eval("super()")');
}
var instance=new Instance();$262.gc();
for(var read of [Static.direct,Static.nested,instance.direct,instance.nested]){
 try{read();print('accepted');}catch(e){print(e instanceof SyntaxError);}
}
print(Static.normal(1,2));print(Static.fromNormal());print(Static.receiver()===Static);print(Static.target()===undefined);
print(instance.normal(1,2,3));print(instance.fromNormal());print(instance.privateRead());print(instance.superRead());print(instance.receiver()===instance);print(instance.target()===undefined);
try{instance.invalidSuper();}catch(e){print(e instanceof SyntaxError);}
"#,
        &[
            "true", "true", "true", "true", "2", "13", "true", "true", "3", "17", "21", "5",
            "true", "true", "true",
        ],
    );
}

#[test]
fn regression_field_eval_retains_its_receiver_without_constructor_permissions() {
    assert_output_in_execution_modes(
        r#"class Holder {
 static f='test';static g=this.f+'262';static h=eval('this.g')+'test';
 static read=eval('()=>this.h');static target=eval('new.target');
 static property=eval('({arguments:1}).arguments');
 static ownArguments=eval('(function(){return arguments.length;})(1,2)');
 static comment=eval('/* arguments */ this.f');
 static strictThis=eval('(function(){return this===undefined;})()');
 field=eval('this');
}
print(Holder.property);print(Holder.ownArguments);print(Holder.comment);print(Holder.strictThis);
print(Holder.h);print(Holder.target===undefined);var item=new Holder();print(item.field===item);
$262.gc();Holder.h='changed';print(Holder.read());
var outer={label:9};function factory(){class Inner {static value=eval('this');}print(Inner.value===Inner);print(this===outer);}factory.call(outer);
class Base {} class Derived extends Base {constructor(){
 try{class Invalid {static value=eval('super()');}}catch(e){print(e instanceof SyntaxError);}
 try{class Escaped {static value=eval("\\u0061rguments");}}catch(e){print(e instanceof SyntaxError);}
 super();
}}new Derived();
"#,
        &[
            "1",
            "2",
            "test",
            "true",
            "test262test",
            "true",
            "true",
            "changed",
            "true",
            "true",
            "true",
            "true",
        ],
    );
}
