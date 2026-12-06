//! Embedding API regressions: json.

use super::*;

/// JavaScript source for `regression_json_intrinsics_and_results_belong_to_their_realm`.
const REGRESSION_JSON_INTRINSICS_AND_RESULTS_BELONG_TO_THEIR_REALM_SOURCE: &str = r#"
                var other = $262.createRealm().global;
                print(other.JSON !== JSON);
                for (var name of ['parse', 'stringify', 'rawJSON', 'isRawJSON']) {
                    print(other.JSON[name] !== JSON[name]);
                    print(Object.getPrototypeOf(other.JSON[name]) === other.Function.prototype);
                    var descriptor = Object.getOwnPropertyDescriptor(other.JSON, name);
                    print(descriptor.writable && !descriptor.enumerable && descriptor.configurable);
                }
                print(Object.getPrototypeOf(other.JSON) === other.Object.prototype);
                print(Object.getPrototypeOf(other.JSON.parse('{}')) === other.Object.prototype);
                other.JSON.parse('1', function (key, value, context) {
                    print(Object.getPrototypeOf(context) === other.Object.prototype);
                    print(Object.getPrototypeOf(this) === other.Object.prototype);
                    return value;
                });
                try { other.JSON.rawJSON(Symbol('x')); }
                catch (error) { print(error instanceof other.TypeError); print(error instanceof TypeError); }
                try { other.JSON.rawJSON(undefined); }
                catch (error) { print(error instanceof other.SyntaxError); print(error instanceof SyntaxError); }
                try { other.JSON.parse('invalid'); }
                catch (error) { print(error instanceof other.SyntaxError); }
                try { other.JSON.stringify(1n); }
                catch (error) { print(error instanceof other.TypeError); }
                try { other.JSON.rawJSON({toString() { throw new SyntaxError('guest'); }}); }
                catch (error) { print(error instanceof SyntaxError); print(error instanceof other.SyntaxError); }
                JSON.parse = 0; other.JSON.rawJSON = 0;
                var fresh = $262.createRealm().global;
                print(typeof fresh.JSON.parse); print(typeof fresh.JSON.rawJSON);
                print(fresh.JSON !== JSON && fresh.JSON !== other.JSON);
                $262.gc(); print(fresh.JSON.stringify([1]));
            "#;

#[test]
fn regression_json_intrinsics_and_results_belong_to_their_realm() {
    assert_output_in_execution_modes(
        REGRESSION_JSON_INTRINSICS_AND_RESULTS_BELONG_TO_THEIR_REALM_SOURCE,
        &[
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "true", "true", "true", "true", "false", "true", "false",
            "true", "true", "true", "false", "function", "function", "true", "[1]",
        ],
    );
}

#[test]
fn regression_raw_json_brand_is_not_a_guest_property() {
    assert_output_in_execution_modes(
        r#"
            var forged = {rawJSON:'not-json', ['\0quench:raw-json']:true};
            print(JSON.isRawJSON(forged)); print(JSON.stringify(forged).startsWith('{'));
            var raw = JSON.rawJSON('42'); $262.gc();
            print(JSON.isRawJSON(raw)); print(JSON.isRawJSON(Object.create(raw)));
            print(JSON.isRawJSON(new Proxy(raw,{})));
            print(JSON.stringify(new Proxy(raw,{}))); print(JSON.stringify(raw));
            "#,
        &[
            "false",
            "true",
            "true",
            "false",
            "false",
            "{\"rawJSON\":\"42\"}",
            "42",
        ],
    );
}

#[test]
fn regression_json_internal_definitions_ignore_inherited_descriptor_fields() {
    assert_output_in_execution_modes(
        r#"
            var parsed, raw;
            Object.defineProperty(Object.prototype, 'get', {configurable:true, get() {$262.gc(); throw 'inherited descriptor';}});
            try {
                parsed = JSON.parse('{"entry":1}', function(key,value) {$262.gc(); return key === 'entry' ? {rank:42} : value;});
                raw = JSON.rawJSON('43');
            } finally {delete Object.prototype.get;}
            print(parsed.entry.rank); print(raw.rawJSON);
            var descriptor = Object.getOwnPropertyDescriptor(raw,'rawJSON');
            print(descriptor.writable); print(descriptor.enumerable); print(descriptor.configurable);
            print(Object.isFrozen(raw)); print(Object.getPrototypeOf(raw) === null);
            print(Object.keys(raw).join(',')); print(JSON.stringify(raw));
            "#,
        &[
            "42", "43", "false", "true", "false", "true", "true", "rawJSON", "43",
        ],
    );
}

#[test]
fn regression_json_reviver_ignores_rejection_and_preserves_throw() {
    assert_output_in_execution_modes(
        r#"
            var value = JSON.parse('{"first":1,"second":2}', function(key,value) {
                if (key === 'first') {delete this.second; Object.preventExtensions(this);}
                $262.gc(); return key === 'second' ? {rank:42} : value;
            });
            print(value.first); print(Object.hasOwn(value,'second'));
            var calls = 0;
            value = JSON.parse('{"first":0,"target":{}}', function(key,value) {
                if (key === 'first') this.target = new Proxy({entry:1}, {defineProperty(object,key,descriptor) {
                    $262.gc(); calls++; print(descriptor.value.rank); return false;
                }});
                return key === 'entry' ? {rank:43} : value;
            });
            print(calls); print(value.target.entry);
            var marker = {rank:44};
            try {JSON.parse('{"first":0,"target":{}}', function(key,value) {
                if (key === 'first') this.target = new Proxy({entry:1}, {defineProperty() {$262.gc(); throw marker;}});
                return value;
            });}
            catch (error) {print(error === marker);}
            "#,
        &["1", "false", "43", "1", "1", "true"],
    );
}
