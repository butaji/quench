// forms: Specialized, Unspecialized, BinaryRoundTrip
var outside=41, log=[];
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

// expect: first|last
// repeat: 14 true
