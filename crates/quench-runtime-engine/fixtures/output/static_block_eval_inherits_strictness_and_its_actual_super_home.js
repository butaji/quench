// forms: Specialized, Unspecialized, BinaryRoundTrip
class Base {static value=7;static get receiver(){return this.name}static set update(value){this.updated=value}}
class Derived extends Base {
 static #value=3;
 static {
  if(eval('super.value')!==7||eval('super.receiver')!=='Derived'||eval('this.#value')!==3)throw Error('static context');
  if((()=>eval('super.value'))()!==7)throw Error('arrow home');
  let invalid;try{(function(){eval('super.value')})()}catch(error){invalid=error.name}
  if(invalid!=='SyntaxError')throw Error('ordinary super accepted');
  if(!eval('new.target === undefined'))throw Error('static new.target');
  for(const source of ['typeof arguments','(()=>typeof arguments)()']){let error;try{eval(source)}catch(caught){error=caught.name}if(error!=='SyntaxError')throw Error('static arguments accepted')}
  if(eval('(function(){return typeof arguments})()')!=='object')throw Error('ordinary arguments lost');
  eval('super.update=9');if(this.updated!==9)throw Error('setter receiver');
  let strict;try{eval('quenchStaticUnbound=1')}catch(error){strict=error.name}
  if(strict!=='ReferenceError')throw Error('sloppy static eval');
  Object.defineProperty(this,'locked',{value:1});let locked;try{this.locked=2}catch(error){locked=error.name}
  if(locked!=='TypeError')throw Error('sloppy static write');
  var local=11;if(eval('local')!==11)throw Error('local missing');
 }
 static {if(typeof local!=='undefined')throw Error('static scopes merged')}
}
