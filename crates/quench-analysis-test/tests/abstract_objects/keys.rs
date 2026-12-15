//! Tests that a key read or store selects the closures or fields its literal key names.

use super::common::{returns_number, solved_from_script};
use super::entered;

#[test]
fn an_arguments_object_holds_what_its_call_passed() {
    entered(
        "function f() { return arguments[0](); } function g() { return 4; } \
         function run() { return f(g); } run();",
        "g",
    );
}

#[test]
fn a_literal_key_passed_to_a_function_selects_one_closure() {
    let source = "function first() { return 3; } function second() { return 7; }
                  var table = {};
                  var a = 'one', b = 'two';
                  table[a] = first; table[b] = second;
                  function load(k) { return table[k](); } load('two');";
    returns_number(solved_from_script(source, "load"), "load", 7);
}

#[test]
fn a_literal_key_reads_its_named_field() {
    let source = "function pick(o, k) { return o[k]; } pick({a: 3, b: 4}, 'a');";
    returns_number(solved_from_script(source, "pick"), "pick", 3);
}

#[test]
fn a_numeric_string_store_reaches_an_element_read() {
    entered(
        "function f() { return 4; } var a = []; var k = '1'; a[k] = f; a[1]();",
        "f",
    );
}

#[test]
fn joining_distinct_literal_keys_keeps_both_possible_targets() {
    let source = "function f() { return 3; } function g() { return 4; }
                  var o = {a: f, b: g};
                  function call(k) { return o[k](); } call('a'); call('b');";
    entered(source, "f");
    entered(source, "g");
}

#[test]
fn joining_literal_keys_excludes_unrelated_properties() {
    let source = "function pick(k) { return table[k]; }
                  var table = {a: 7, b: 7, other: 99};
                  pick('a'); pick('b');";
    returns_number(solved_from_script(source, "pick"), "pick", 7);
}
