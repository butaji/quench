const text = "a😀b";
console.log("quench".includes("ench"), "quench".startsWith("qu"), "quench".endsWith("ench"));
console.log("abc".includes("b", 1), "abc".includes("b", 2), "abc".startsWith("b", 1), "abc".endsWith("b", 2));
console.log(text.includes("\uD83D"), text.includes("\uDE00"), text.includes("\uDE00", 2), text.startsWith("\uDE00", 2));
console.log(text.endsWith("\uD83D", 2), text.endsWith("\uDE00"), text.includes("😀"));
console.log("abc".indexOf("b", 2), "abc".indexOf("b", 1));
console.log("abc".endsWith("b", 1), "abc".endsWith("b", 2));
console.log("abc".startsWith("b", 1), "abc".startsWith("b", 2));
try { "abc".includes(/a/); } catch (e) { console.log(e.name); }
try { "abc".startsWith(/a/); } catch (e) { console.log(e.name); }
try { "abc".endsWith(/a/); } catch (e) { console.log(e.name); }
console.log("😀".endsWith("😀"), "éx".endsWith("x", 99));
console.log("x😀".includes("", 3), "x😀".includes("", 4));
console.log("x😀".startsWith("", 3), "x😀".startsWith("", 4));
console.log("x😀".endsWith("", 3), "x😀".endsWith("", 4));
console.log("x😀".endsWith("😀", 3), "x😀".endsWith("😀", 2));
console.log("abc".includes("a", 1/0), "abc".endsWith("c", 1/0), "abc".startsWith("a", 0/0));
console.log("a\u0100".includes("\0"), "a\u0100".includes("\u0100"), "é".includes("", 100));
var order = "";
var normal = {toString: function(){ order += "t"; return "b"; }, valueOf: function(){ order += "v"; return "c"; }};
console.log("abc".includes(normal), order);
var fallback = {toString: function(){ return {}; }, valueOf: function(){ return "c"; }};
console.log("abc".includes(fallback));
var throws = {toString: function(){ throw "kept"; }, valueOf: function(){ return "b"; }};
try { "abc".includes(throws); } catch (e) { console.log(e); }
var noPrimitive = {toString: function(){ return {}; }, valueOf: function(){ return {}; }};
try { "abc".includes(noPrimitive); } catch (e) { console.log(e.name); }
