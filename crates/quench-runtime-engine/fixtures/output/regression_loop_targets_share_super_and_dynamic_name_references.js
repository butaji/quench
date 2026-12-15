var seen=[];class Base{set field(value){seen.push(value);this.saved=value;}}
class Derived extends Base{run(){for(super.field of [11,13]){};for(super.field in {a:0}){};}}
var instance=new Derived();instance.run();print(seen.join(','));print(instance.saved==='a');print(Base.prototype.saved===undefined);
var outer='outer';var holder={outer:'holder'};with(holder){for(outer of ['changed']){}}print(outer);print(holder.outer);
var effects=[];var destination={};var key={toString(){effects.push('key');return 'saved';}};
var values={[Symbol.iterator](){effects.push('iterator');var done=false;return {next(){effects.push('next');if(done)return {done:true};done=true;return {done:false,value:17};}};}};
for(destination[key] of values){}print(effects.join(','));print(destination.saved);

// expect: 11,13,a
// expect: true
// expect: true
// expect: outer
// expect: changed
// expect: iterator,next,key,next
// expect: 17
