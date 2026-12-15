// forms: Specialized
var registry = new FinalizationRegistry(function(held) { print(held); }); var target = {}; registry.register(target, 7); target = undefined; for (var i = 0; i < 1200000; i = i + 1) { var temporary = {}; } print("done");
// expect: done
// expect: 7
