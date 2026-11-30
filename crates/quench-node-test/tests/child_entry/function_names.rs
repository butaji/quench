//! Node child-process conformance tests: function names.

use super::*;

#[test]
fn native_constructor_names_preserve_creation_provenance_and_prototype_roles() {
    compare_node_source_with_args(
        r#"
const {getConstructorName}=require('internal/test/binding').internalBinding('util'),{inspect}=require('node:util'),out=[];
function Alpha(){this.x=1}Object.defineProperty(Alpha,'name',{value:'Changed'});Alpha.prototype.constructor=null;
const a=new Alpha;out.push(getConstructorName(a));Object.setPrototypeOf(a,null);out.push(getConstructorName(a),inspect(a));
const bound=Alpha.bind(null);const b=new bound;Object.setPrototypeOf(b,null);out.push(getConstructorName(b));
function Beta(){}const reflected=Reflect.construct(Alpha,[],Beta);out.push(getConstructorName(reflected));Beta.prototype.constructor=null;out.push(getConstructorName(reflected));
const explicit={answer:42};function Returns(){return explicit};out.push(getConstructorName(new Returns));
const named={Computed:function(){this.y=2}};const c=new named.Computed;Object.setPrototypeOf(c,null);out.push(getConstructorName(c));
function Base(){}class Derived extends Base{}const d=new Derived;Derived.prototype.constructor=null;out.push(getConstructorName(d));
function Parent(){}const prototype=new Parent;Object.setPrototypeOf(prototype,null);out.push(getConstructorName(prototype));const child=Object.create(prototype);out.push(getConstructorName(prototype),getConstructorName(child));
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn native_constructor_names_use_safe_mutable_debug_names_and_original_prototype_names() {
    compare_node_source_with_args(
        r#"
const {getConstructorName}=require('internal/test/binding').internalBinding('util'),out=[];let calls=0;
for(const mode of ['empty','number','deleted','accessor','inherited']){
 function F(){};const value=new F;Object.setPrototypeOf(value,null);
 if(mode==='deleted')delete F.name;
 else if(mode==='accessor')Object.defineProperty(F,'name',{get(){calls++;throw Error('name getter')}});
 else if(mode==='inherited'){delete F.name;Object.setPrototypeOf(F,{name:'Inherited'})}
 else Object.defineProperty(F,'name',{value:mode==='empty'?'':17});
 out.push(getConstructorName(value));
 const child=Object.create({constructor:F});out.push(getConstructorName(child));
}
out.push(calls);console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn native_constructed_names_preserve_base_identity_and_use_prototype_fallback_for_subclasses() {
    compare_node_source_with_args(
        r#"
const get=require('internal/test/binding').internalBinding('util').getConstructorName,out=[];
for(const [C,args] of [[Array,[]],[Map,[]],[Date,[]],[Uint8Array,[0]],[Error,[]],[TypeError,[]],[RangeError,[]],[URIError,[]],[EvalError,[]],[ReferenceError,[]],[SyntaxError,[]],[ArrayBuffer,[0]],[Number,[1]],[String,['x']],[Boolean,[true]],[Object,[]]]){
 const value=new C(...args),saved=Object.getOwnPropertyDescriptor(C,'name');Object.setPrototypeOf(value,null);
 try{Object.defineProperty(C,'name',{value:'Changed'});out.push(get(value))}finally{Object.defineProperty(C,'name',saved)}
}
function Original(){};const original=new Original;Object.setPrototypeOf(original,null);out.push(new Object(original)===original,get(new Object(original)));
class CustomArray extends Array{};const array=new CustomArray;out.push(get(array));CustomArray.prototype.constructor=null;out.push(get(array));
class CustomMap extends Map{};const map=new CustomMap;out.push(get(map));CustomMap.prototype.constructor=null;out.push(get(map));
const tagged=new CustomArray;Object.defineProperty(tagged,Symbol.toStringTag,{value:'TaggedArray'});out.push(get(tagged));
const foreign=require('vm').runInNewContext("const value=new Array;Object.setPrototypeOf(value,null);Object.defineProperty(Array,'name',{value:'ForeignArray'});value");out.push(get(foreign));
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn function_factory_constructor_names_follow_original_realms_and_ignore_public_links() {
    compare_node_source_with_args(
        r#"
const get=require('internal/test/binding').internalBinding('util').getConstructorName,out=[];
const factories=[()=>function(){},()=>()=>{},()=>async function(){},()=>function*(){},()=>async function*(){}];
for(const factory of factories){
 const first=factory(),prototype=Object.getPrototypeOf(first),C=prototype.constructor;
 const name=Object.getOwnPropertyDescriptor(C,'name'),descriptor=Object.getOwnPropertyDescriptor(prototype,'constructor');
 Object.defineProperty(C,'name',{value:'Changed'+name.value});Object.defineProperty(prototype,'constructor',{value:null});
 const second=factory();out.push(Object.getPrototypeOf(second)===prototype);
 for(const value of [first,second]){Object.setPrototypeOf(value,null);out.push(get(value))}
 Object.defineProperty(C,'name',{value:''});out.push(get(first));
 let calls=0;Object.defineProperty(C,'name',{get(){calls++;throw Error('constructor name')}});out.push(get(first),calls);
 Object.defineProperty(prototype,'constructor',descriptor);Object.defineProperty(C,'name',name);
}
const prototypes=factories.map(factory=>Object.getPrototypeOf(factory()));
for(const name of ['AsyncFunction','GeneratorFunction','AsyncGeneratorFunction'])globalThis[name]={prototype:{fake:true}};
out.push(factories.map((factory,index)=>Object.getPrototypeOf(factory())===prototypes[index]));
for(const expression of ['function(){}','()=>{}','async function(){}','function*(){}','async function*(){}']){
 const values=require('vm').runInNewContext(`const make=()=>(${expression}),first=make(),p=Object.getPrototypeOf(first),C=p.constructor;Object.defineProperty(C,'name',{value:'Foreign'+C.name});Object.defineProperty(p,'constructor',{value:null});const second=make(),same=Object.getPrototypeOf(second)===p;Object.setPrototypeOf(first,null);Object.setPrototypeOf(second,null);[first,second,same]`);
 out.push(get(values[0]),get(values[1]),values[2]);
}
for(const value of [Array.prototype.map,Math.max,(()=>{}).bind(null),(async()=>{}).bind(null),(function*(){}).bind(null)]){
 const prototype=Object.getPrototypeOf(value),C=prototype.constructor,name=Object.getOwnPropertyDescriptor(C,'name');
 Object.setPrototypeOf(value,null);Object.defineProperty(C,'name',{value:'Changed'+name.value});
 try{out.push(get(value))}finally{Object.defineProperty(C,'name',name);Object.setPrototypeOf(value,prototype)}
}
console.log(JSON.stringify(out));
"#,
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn constructor_class_names_preserve_iterator_origins_proxy_kinds_and_prototype_roles() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-constructor-class-data.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn inferred_debug_names_preserve_empty_public_names_and_native_name_property_state() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-inferred-function-debug-names.js"),
        &[],
    );
}

#[test]
fn function_constructor_default_debug_names_remain_distinct_from_public_names_and_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-function-constructor-debug-names.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn function_constructor_sources_preserve_whitespace_parameter_positions_and_synthetic_name_scope() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-function-constructor-source-layout.js"),
        &[],
    );
}

#[test]
fn private_eval_environments_cross_static_instance_and_ordinary_function_boundaries() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-private-eval-environments.js"),
        &[],
    );
}

#[test]
fn private_brands_follow_initialization_without_branding_the_declaring_prototype() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-private-brand-initialization.js"),
        &[],
    );
}

#[test]
fn console_global_and_constructor_use_sdk_identity_namespace_and_output_policy() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-console-sdk-authority.js"),
        &["--expose-internals", "--no-warnings"],
    );
}
