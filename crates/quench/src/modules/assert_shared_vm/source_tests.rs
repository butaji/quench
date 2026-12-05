//! The assertion messages of admitted source: `assert.ok` calls reached through eval, UTF-16
//! columns and control characters, run as CommonJS and as TypeScript.
const SOURCE: &str = r#"
const assert = require('node:assert');
const messages = [];
function capture(callback) {
  try { callback(); } catch (error) {
    if (error.name !== 'AssertionError' || error.code !== 'ERR_ASSERTION' ||
        error.generatedMessage !== true || error.operator !== '==' ||
        error.actual !== false || error.expected !== true) throw error;
    messages.push(error.message);
  }
}
capture(() => assert(false));
capture(() => assert.ok(false));
capture(() => assert['ok'](false));
capture(() => assert?.ok(false));
capture(() => (0, assert)(false));
capture(() => assert[(() => 'ok')()](false));
capture(() => assert.ok(
  false
));
capture(() => { const unicode = '😀'; assert.ok(unicode === ''); });
capture(() => eval('assert.ok(false)'));
capture(() => assert.ok(/*control*/false));
capture(() => assert.ok(/*backspace*/false));
const expressions = ['assert(false)', 'assert.ok(false)', "assert['ok'](false)",
  'assert?.ok(false)', '(false)', '(false)', 'assert.ok(',
  "assert.ok(unicode === '')", 'assert.ok(false)', 'assert.ok(\\u000bfalse)',
  'assert.ok(/*\\b*/false)'];
const expected = expressions.map(source => 'The expression evaluated to a falsy value:\n\n  ' + source + '\n');
if (JSON.stringify(messages) !== JSON.stringify(expected))
  throw Error(JSON.stringify(messages));
try { assert.ok((() => { return false; })()); throw Error('missing failure'); }
catch (error) {
  if (error.name !== 'TypeError' || error.code !== 'ERR_INVALID_ARG_TYPE' ||
      error.message !== 'The "message" argument must be one of type string or function. Received undefined')
    throw error;
}
"#;

#[test]
fn assertion_messages_use_admitted_source_including_eval_and_utf16_columns() {
    let source = SOURCE
        .replace("/*control*/", "\u{0b}")
        .replace("/*backspace*/", "/*\u{08}*/");
    for typed in [false, true] {
        run_admitted_source(&source, typed);
    }
}

/// Runs `source` as a CommonJS program, or as TypeScript when `typed`, from a file whose later
/// contents must not change what the program ran.
fn run_admitted_source(source: &str, typed: bool) {
    let extension = if typed { "cts" } else { "cjs" };
    let filename = std::env::temp_dir().join(format!(
        "quench-assert-source-{}.{extension}",
        std::process::id()
    ));
    let name = filename.to_string_lossy();
    let program = if typed {
        quench_runtime::Engine::specialize_typescript(
            &source.replace("const unicode =", "const unicode: string ="),
            &name,
        )
    } else {
        quench_runtime::Engine::specialize(source, &name)
    }
    .unwrap();
    // Filesystem edits must not replace the source captured by the program.
    std::fs::write(&filename, "assert.ok('changed-on-disk')").unwrap();
    let result =
        quench_runtime::Runtime::new(crate::NodeHost::new(vec!["quench".into()])).execute(&program);
    std::fs::remove_file(filename).unwrap();
    result.unwrap();
}
