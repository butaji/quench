// Text with a letter beyond ASCII is read in UTF-8 that must stay where it is while what it makes fills the heap.
var s = "var z='\u00a0ж';", i; for (i = 0; i < 3000; i++) s += "function f" + i + "(a){var t=/a" + i + "+/g;return 'n" + i + "'+a+z}";
console.log((0, eval)(s + "f2999(1)").length);
var w = "str"; w.field = 1; console.log(w.field);
