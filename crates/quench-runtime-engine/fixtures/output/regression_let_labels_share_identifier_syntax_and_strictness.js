// forms: Specialized, Unspecialized, BinaryRoundTrip
for(var label of ['let','l\\u0065t','l\\u{65}t']){
  var block=label+':{marker=43;break '+label+';marker=99;}';
  print(Function('var marker=0;'+block+'return marker;')()===43);
  print((function(){var marker=0;eval(block);return marker;})()===43);
  print((0,eval)('var marker=0;'+block+'marker;')===43);delete globalThis.marker;
  var loop=label+':for(var i=0;i<3;i++){marker++;continue '+label+';marker=99;}';
  print(Function('var marker=0;'+loop+'return marker;')()===3);
  for(var prefix of ['"use strict";','"use strict"\n']){
    var source=prefix+label+':42;';
    try{Function(source);print(false);}catch(e){print(e instanceof SyntaxError);}
    try{eval(source);print(false);}catch(e){print(e instanceof SyntaxError);}
    try{(0,eval)(source);print(false);}catch(e){print(e instanceof SyntaxError);}
  }
  print(Function('if(true) '+label+': {return 47;}')()===47);
  try{Function(label+':'+label+':;');print(false);}catch(e){print(e instanceof SyntaxError);}
}
print(Function('let /* comment */ : {return 53;}')()===53);
print(Function('let\n: {return 59;}')()===59);
print(Function('let x=61; return x;')()===61);
print(Function('var let=2; let+=3; return let;')()===5);
print(Function('let x=2; {let x=3;} return x;')()===2);
print((function(){'use strict';try{eval('let:42');return false;}catch(e){return e instanceof SyntaxError;}})());
try{Function('let: let x=3;');print(false);}catch(e){print(e instanceof SyntaxError);}
print(Function('var let=2; let.foo=3; let( );') instanceof Function);

// repeat: 44 true
