//! Embedding API regressions: class fields.

use super::*;

const INSTANCE_INITIALIZER_SOURCE: &str = r#"
            var scope = 'outer', body = 'outer-body', events = [];
            class Base {
                #private = (events.push('private'), 'hello');
                public = (events.push('public'), scope);
                evalRead = (events.push('eval'), eval('scope'));
                bodyRead = body;
                target = new.target;
                evalTarget = eval('new.target');
                read = () => [scope, this, eval('new.target')];
                function = function () {};
                #method() { return 'method'; }
                constructor(scope = (events.push('default'), this.#private),
                            method = (events.push('method-default'), this.#method())) {
                    var body = 'constructor-body';
                    events.push('body');
                    this.value = scope;
                    print(scope); print(method);
                }
            }
            var first = new Base();
            print(events.join(',')); events = [];
            print(first.public); print(first.evalRead); print(first.bodyRead);
            print(first.target === undefined); print(first.evalTarget === undefined);
            print(first.function.name);
            var read = first.read;
            $262.gc(); print(read()[0]); print(read()[1] === first);
            print(read()[2] === undefined);
            class Derived extends Base {
                own = (events.push('derived-field'), this.value);
                constructor(value = (events.push('derived-default'), 'provided')) {
                    events.push('before-super'); super(value);
                    events.push('after-super');
                }
            }
            var second = new Derived();
            print(second.own); print(second.public);
            print(events.join(','));
            var marker = {}, defaultCalls = 0;
            class Abrupt {
                value = (() => { throw marker; })();
                constructor(value = defaultCalls++) {}
            }
            try { new Abrupt(); } catch (error) { print(error === marker); }
            print(defaultCalls);
            class Early extends Base {
                constructor(value = this.public) { super(value); }
            }
            try { new Early(); } catch (error) { print(error.name); }
            "#;

const INSTANCE_INITIALIZER_OUTPUT: &[&str] = &[
    "hello",
    "method",
    "private,public,eval,default,method-default,body",
    "outer",
    "outer",
    "outer-body",
    "true",
    "true",
    "function",
    "outer",
    "true",
    "true",
    "provided",
    "method",
    "provided",
    "outer",
    "derived-default,before-super,private,public,eval,method-default,body,derived-field,after-super",
    "true",
    "0",
    "ReferenceError",
];

#[test]
fn regression_instance_initializers_precede_defaults_in_the_class_scope() {
    assert_output_in_execution_modes(INSTANCE_INITIALIZER_SOURCE, INSTANCE_INITIALIZER_OUTPUT);
}

const SUPER_INITIALIZER_SOURCE: &str = r#"var count=0,events=[];
class Base {constructor(v){events.push('base');this.base=v;}}
class Derived extends Base {
 field=(events.push('field'),++count); #private=(events.push('private'),7);
 read=()=>this.#private;
 constructor(path){if(path===0){super(4);}else if(path===1){(()=>super(4))();}else{(()=>()=>super(4))()();}
 print(this.base);print(this.field);print(this.#private);print(events.join(','));events=[];}
}
var first=new Derived(0),second=new Derived(1),third=new Derived(2);
$262.gc();print(first.read());print(second.read());print(third.read());
class Deferred extends Base {field=++count; constructor(){var init=()=>super(5);return {init};}}
var deferred=new Deferred();$262.gc();var value=deferred.init();print(value.base);print(value.field);
try{deferred.init();}catch(e){print(e instanceof ReferenceError);}print(count);
var attempts=0;
class Throwing extends Base {field=(()=>{attempts++;throw 9;})();constructor(){
 try{(()=>super(8))();}catch(e){print(e);}print(this.base);
 try{super(9);}catch(e){print(e instanceof ReferenceError);}print(this.base);print(attempts);}}
new Throwing();
"#;

const SUPER_INITIALIZER_OUTPUT: &[&str] = &[
    "4",
    "1",
    "7",
    "base,field,private",
    "4",
    "2",
    "7",
    "base,field,private",
    "4",
    "3",
    "7",
    "base,field,private",
    "7",
    "7",
    "7",
    "5",
    "4",
    "true",
    "4",
    "9",
    "8",
    "true",
    "8",
    "1",
];

#[test]
fn regression_super_initializes_instance_elements_from_lexical_this_owner() {
    assert_output_in_execution_modes(SUPER_INITIALIZER_SOURCE, SUPER_INITIALIZER_OUTPUT);
}
