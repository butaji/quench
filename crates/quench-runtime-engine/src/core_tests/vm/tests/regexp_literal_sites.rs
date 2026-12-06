//! VM regressions: regexp literal sites.

use super::*;

#[test]
fn regexp_literal_sites_share_matchers_but_create_fresh_objects() {
    let program = Engine::specialize(
        r#"
        function make() { return /a/g; }
        var first = make();
        var second = make();
        if (first === second) throw new Error('literal object was cached');
        if (!first.exec('a') || first.lastIndex !== 1 || second.lastIndex !== 0)
            throw new Error('lastIndex was shared');
        first.compile('b', 'g');
        if (!first.test('b') || !second.test('a'))
            throw new Error('compile changed a shared matcher');
        var callbackMatcher = make();
        var nested = false;
        var replaced = 'a'.replace(callbackMatcher, function () {
            callbackMatcher.lastIndex = 0;
            nested = !!callbackMatcher.exec('a');
            return 'x';
        });
        if (!nested || replaced !== 'x') throw new Error('reentrant exec failed');
        "#,
        "regexp-literal-site.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    assert_eq!(
        vm.program_state
            .programs
            .regexp_literal_record_count(super::super::program_store::ProgramId::MAIN),
        1
    );
}

const REGEXP_ARGUMENT_LITERAL_SOURCE: &str = r#"
        function strip(s) { return s.replace(/a/g, ''); }
        var out = '';
        for (var i = 0; i < 50; i++) out += strip('banana' + i);
        if (out.indexOf('a') !== -1 || out.indexOf('bnn49') === -1) throw new Error('global replace: ' + out);
        function count(s) { return (s.match(/a/g) || []).length + s.search(/n/); }
        for (var i = 0; i < 20; i++) if (count('banana') !== 5) throw new Error('match/search');
        function digits(s) { return s.match(/(\d+)/); }
        digits('x12y');
        if (RegExp.$1 !== '12') throw new Error('legacy statics ' + RegExp.$1);
        digits('x345y');
        if (RegExp.$1 !== '345') throw new Error('legacy statics after a share ' + RegExp.$1);
        function nest(s, depth) {
            return s.replace(/b/g, function () { return depth ? nest('bb', depth - 1) : 'x'; });
        }
        for (var i = 0; i < 5; i++) if (nest('ab', 2) !== 'axxxx') throw new Error('reentrant replace');
        function words(s) { return s.split(/,/); }
        for (var i = 0; i < 5; i++) if (words('a,b,c').join('|') !== 'a|b|c') throw new Error('split');
        function take(x) { return x.replace(/q/g, ''); }
        take('aq'); take('aq');
        var holder = { replace: function (re) { return re; } };
        var first = take(holder), second = take(holder);
        if (first === second || first.lastIndex !== 0) throw new Error('an unknown callee saw a shared object');
        first.lastIndex = 3;
        if (take('qaq') !== 'a' || second.lastIndex !== 0) throw new Error('an escaped object stayed shared');
        var seen = [];
        var original = RegExp.prototype[Symbol.split];
        RegExp.prototype[Symbol.split] = function (s, n) { seen.push(this); return original.call(this, s, n); };
        words('a,b'); words('c,d');
        if (seen.length !== 2 || seen[0] === seen[1]) throw new Error('a replaced @@split saw a shared object');
        seen[0].lastIndex = 7;
        if (words('e,f').join('|') !== 'e|f' || seen[2].lastIndex !== 0) throw new Error('state leaked');
        "#;

#[test]
fn regexp_argument_literals_share_an_object_only_while_no_evaluation_can_tell() {
    // `s.replace(/re/g, y)` and its siblings: while the callee is the realm's String method
    // and the RegExp builtins are intact, the site answers one object per frame
    // (`Vm::regexp_literal_argument_of`); each evaluation still behaves as a fresh one.
    let program =
        Engine::specialize(REGEXP_ARGUMENT_LITERAL_SOURCE, "regexp-argument-literal.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
}

#[test]
fn lane_regexp_exec_keeps_last_index_and_coercion_order() {
    // Exec calls made from frameless activations: a global pattern advances `lastIndex`,
    // an object `lastIndex` is still converted exactly once per call, and a frozen global
    // pattern still throws when exec writes `lastIndex`.
    let source = r#"
      function step(re, text) { return re.exec(text); }
      function match(layer, text) { return step(layer.re, text); }
      const global = { re: /a/g };
      const seen = [];
      for (let i = 0; i < 3; i++) {
        const found = match(global, 'aab');
        seen.push(found ? found.index : 'null', global.re.lastIndex);
      }
      let conversions = 0;
      const plain = { re: /b/ };
      plain.re.lastIndex = { valueOf() { conversions++; return 0; } };
      for (let i = 0; i < 2; i++) seen.push(match(plain, 'ab').index);
      seen.push(conversions);
      const frozen = { re: Object.freeze(/a/g) };
      try { match(frozen, 'a'); seen.push('no throw'); } catch (error) { seen.push(error.constructor.name); }
      print(seen.join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-regexp-exec.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["0,1,1,2,null,0,1,1,2,TypeError"]
    );
}

#[test]
#[cfg(not(quench_profiled))]
fn lane_loops_make_regexp_literals_natively_with_fresh_state() {
    // A regexp literal in a loop (`Allocation::RegExp`, `new_regexp_in_lane`) is a fresh object of
    // its site's template each iteration: matching one leaves the others' `lastIndex` alone,
    // and the loop leaves only where a collection is due. Expected value is Node's.
    let source = r#"
      function run(n) {
        var t = 0, re;
        for (var i = 0; i < n; i++) {
          re = /a(b+)c/g;
          t = (t + i) | 0;
        }
        return [re, t];
      }
      var first = run(300)[0], last, total = 0;
      for (var k = 0; k < 200; k++) { var made = run(300); last = made[0]; total = (total + made[1]) | 0; }
      first.test("xabbc");
      print([first.lastIndex, last.lastIndex, first !== last, last.source, last.flags, last.exec("xabbbc")[1], total].join(" "));
    "#;
    for (policy, osr) in compiled_loop_diagnostics(
        source,
        "lane-regexp-literal-loop.js",
        "run",
        &["5 0 true a(b+)c g bbb 8970000"],
    ) {
        assert!(
            osr.native_region_runs > 0 && osr.exits < osr.native_region_runs,
            "{policy:?}: {osr:?}"
        );
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn compiled_loops_answer_regexp_argument_literals_as_the_interpreter_does() {
    // A literal argument of `replace` in a loop the compiled tiers run (`Allocation::RegExp`
    // with its callee, `lane_new_regexp`) answers through `Vm::regexp_literal_argument_of`:
    // shared while the callee is the realm's String method, a fresh object for any other
    // callee, which may keep and change it. Expected value is Node's.
    let source = r#"
      function run(n, s) {
        var t = 0, last;
        for (var i = 0; i < n; i++) {
          last = s.replace(/a/g, '');
          t = (t + i) | 0;
        }
        return [last, t];
      }
      var total = 0, made;
      for (var k = 0; k < 200; k++) { made = run(300, 'banana'); total = (total + made[1]) | 0; }
      var holder = { replace: function (re) { return re; } };
      var first = run(300, holder)[0], second = run(300, holder)[0];
      first.lastIndex = 3;
      print([made[0], total, first !== second, second.lastIndex, run(5, 'qaqa')[0]].join(" "));
    "#;
    // Only the answer is checked: whether the loop's call of `replace` stays native is the
    // call tiers' concern.
    let _ = compiled_loop_diagnostics(
        source,
        "lane-regexp-argument-loop.js",
        "run",
        &["bnn 8970000 true 0 qq"],
    );
}
