//! Embedding API regressions: class eval.

use super::*;

const CLASS_ORIGINAL_SOURCE_PROGRAM: &str = r#"
print((class {}).toString());print(((class {})).toString());
var Named=class /* before name */ Named /* before body */ { /* inside */ };
print(Named.toString());
var Derived=class /* derived */ extends /* base */ Named { /* empty */ };
print(Function.prototype.toString.call(Derived));
class Declared { /* no constructor */ method(){return 1;} }
print(Declared.toString());print(Declared.prototype.method.toString());
print(eval('(class /* eval */ {})').toString());
print((class { constructor /* explicit */ () {} }).toString());
var Holder=class {static text=this.toString();};print(Holder.text);
var First=(class {});var text=First.toString();var Second=(class {x=1;});print(First.toString()===text);print(Second.toString());
var ctor=(class {});ctor.name='changed';print(ctor.toString());
"#;

const EVAL_ORIGINAL_SOURCE_PROGRAM: &str = r#"
print(eval('1 /* between */ + 2'));
print((0,eval)('1 /* between */ + 2'));
print(eval('/* leading */ (function f(){ /* body */ return 1;})').toString());
print(eval('(() => /* arrow */ 2)').toString());
function local(){let x=9;return eval('/* scope */ x');} print(local());
try{eval("/* directive */ 'use strict'; with({}){}");}catch(e){print(e instanceof SyntaxError);}
print(eval("'/* text */'"));print(eval("/[/][*]/.test('/*')"));
print(eval('/* super( # arguments */ 1'));
print(eval('/* line\n++ comment */ 1'));
class C {x=eval('/* arguments super(\n++ */ 1');} print(new C().x);
try{eval('return 1;');}catch(e){print(e instanceof SyntaxError);}
try{eval('/* comment */ return 1;');}catch(e){print(e instanceof SyntaxError);}
"#;

#[test]
fn regression_class_and_eval_retain_original_source() {
    assert_output_in_execution_modes(
        CLASS_ORIGINAL_SOURCE_PROGRAM,
        &[
            "class {}",
            "class {}",
            "class /* before name */ Named /* before body */ { /* inside */ }",
            "class /* derived */ extends /* base */ Named { /* empty */ }",
            "class Declared { /* no constructor */ method(){return 1;} }",
            "method(){return 1;}",
            "class /* eval */ {}",
            "class { constructor /* explicit */ () {} }",
            "class {static text=this.toString();}",
            "true",
            "class {x=1;}",
            "class {}",
        ],
    );
    assert_output_in_execution_modes(
        EVAL_ORIGINAL_SOURCE_PROGRAM,
        &[
            "3",
            "3",
            "function f(){ /* body */ return 1;}",
            "() => /* arrow */ 2",
            "9",
            "true",
            "/* text */",
            "true",
            "1",
            "1",
            "1",
            "true",
            "true",
        ],
    );
}

