// forms: Specialized, Unspecialized, BinaryRoundTrip
class Instance {#field=1;#method(){}get #accessor(){return 2}static has(object){return [#field in object,#method in object,#accessor in object]}}
if(Instance.has(Instance.prototype).join(',')!=='false,false,false')throw Error('prototype branded');
if(Instance.has(new Instance()).join(',')!=='true,true,true')throw Error('instance missing brand');
class Static {static before=[#field in this,#method in this,#accessor in this];static #field=1;static #method(){}static get #accessor(){return 2}static after=[#field in this,#method in this,#accessor in this]}
if(Static.before.join(',')!=='false,true,true'||Static.after.join(',')!=='true,true,true')throw Error('static ordering');
class Base {constructor(object){return object}}
class Stamp extends Base {#x=7;static has(object){return #x in object}static read(object){return object.#x}}
if(Stamp.has(Stamp.prototype))throw Error('prototype already stamped');
new Stamp(Stamp.prototype);
if(!Stamp.has(Stamp.prototype)||Stamp.read(Stamp.prototype)!==7)throw Error('prototype stamp missing');
