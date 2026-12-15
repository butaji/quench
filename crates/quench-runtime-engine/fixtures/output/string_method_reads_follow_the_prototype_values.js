// forms: Specialized
// A string primitive's method read keeps `String.prototype`'s answer as its record's hint
// (`Vm::string_hint_hit`): a method replaced by assignment, restored, and redefined each
// reads the method `String.prototype` holds then. Expected value is Node's (v26).

      function code(str, k) { return str.charCodeAt(k); }
      function tail(str) { return str.slice(1); }
      var s = 0, i, text = "hello world";
      for (i = 0; i < 500; i++) s += code(text, i % 11) + tail(i & 1 ? "ab" : "xyz").length;
      var original = String.prototype.charCodeAt;
      String.prototype.charCodeAt = function (k) { return 1000 + k; };
      for (i = 0; i < 300; i++) s += code(text, i % 11);
      String.prototype.charCodeAt = original;
      for (i = 0; i < 300; i++) s += code(i & 1 ? text : "QQ", i % 2);
      Object.defineProperty(String.prototype, "slice", { value: function () { return "zzzz"; }, writable: true, configurable: true });
      for (i = 0; i < 300; i++) s += tail("ab").length;
      print(String(s));
    
// expect: 381490
