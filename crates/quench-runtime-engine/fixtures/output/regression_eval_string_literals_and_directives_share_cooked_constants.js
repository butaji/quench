// forms: Specialized, Unspecialized, BinaryRoundTrip
var cases=[["\"\\u{00000000000001234}\"", "\u1234"], ["\"\\u{D800}\"", "\ud800"], ["\"\\u{10ffff}\"", "\udbff\udfff"], ["\"\\x41\\u0042\"", "AB"], ["'\\n\\t\\0'", "\n\t\u0000"], ["\"a\\\rb\"", "ab"], ["\"a\\\nb\"", "ab"], ["\"a\\\r\nb\"", "ab"], ["\"a\\\u2028b\"", "ab"], ["\"a\\\u2029b\"", "ab"], ["'a\"b'", "a\"b"], ["\"a\\\\b\"", "a\\b"]];
for(var pair of cases){print(eval(pair[0])===pair[1]);print((0,eval)(pair[0])===pair[1]);print(Function("return "+pair[0])()===pair[1]);}
print(eval('"one";"\\u1234";')==='\u1234');print(eval('"\\u1234";"use strict"')==='use strict');print(eval('"use strict";"\\u1234"')==='\u1234');
print(eval('"use\\x20strict"; with({}){}')===undefined);
print(eval('"use strict"; ; ;')==='use strict');print(eval('; ;')===undefined);
print(eval('"a"+"b"')==='ab');print((0,eval)('"a"+"b"')==='ab');
var padded='"\\u{'+'0'.repeat(65536)+'1234}"';print(eval(padded)==='\u1234');print((0,eval)(padded)==='\u1234');
for(var source of ['"\\u{}"','"\\u{110000}"','"\\xG0"']){try{eval(source);print(false);}catch(e){print(e instanceof SyntaxError);}}

// repeat: 49 true
