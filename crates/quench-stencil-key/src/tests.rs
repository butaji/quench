use super::*;

fn expanded(ll: &str) -> String {
    let mut text = String::new();
    project(ll, |fragment| text.push_str(fragment));
    assert_eq!(
        closure(ll),
        SipHasher13::new().hash(text.as_bytes()).as_bytes()
    );
    text
}

#[test]
fn only_a_standalone_brace_ends_a_definition() {
    for newline in ["\n", "\r\n"] {
        let body = "define { i8 } @row() {\n  ; }\n}extra\n  ret { i8 } { i8 1 }\n}"
            .replace('\n', newline);
        let ll = format!("{body}{newline}@unused = constant i8 0");
        assert_eq!(definition(&body), body);
        assert_eq!(expanded(&ll), format!("row\n{body}\n"));
    }
}

#[test]
fn attribute_and_metadata_numbers_have_distinct_meanings() {
    let ll = "define void @row() #12 {\n  ret void, !x !12\n}\n\
                  attributes #12 = { nounwind }\n!12 = !{!13}\n!13 = !{!12}\n";
    let text = expanded(ll);
    assert!(text.contains("@row() #{{ nounwind }}"));
    assert!(text.contains("!x !{!{!{!{!^}}}}"));
}

#[test]
fn mixed_references_preserve_unresolved_and_literal_markers() {
    let ll = "define void @row() #1 {\n  ret void, !x !2 ; a#1 b!2 #9 # ! λ\n}\n\
                  attributes #1 = { nounwind }\n!2 = !{i32 3}\n";
    let text = expanded(ll);
    assert!(text.contains("@row() #{{ nounwind }}"));
    assert!(text.contains("!x !{!{i32 3}} ; a#1 b!2 #9 # ! λ"));
}

#[test]
fn closure_follows_uses_and_leaves_out_the_unreached() {
    let ll = "define void @n_1() #0 {\n  call void @_RNvCs1a_5crate4step()\n  ret void\n}\n\
                  define void @_RNvCs1a_5crate4step() {\n  ret void\n}\n\
                  define void @_RNvCs1a_5crate8identity() {\n  ret void\n}\n\
                  attributes #0 = { nounwind }\n";
    let text = expanded(ll);
    assert!(text.contains("@n_1") && text.contains("4step") && text.contains("#{{ nounwind }}"));
    assert!(!text.contains("identity"));
}

#[test]
fn cyclic_and_shared_definitions_appear_once_in_name_order() {
    let ll = "define void @z() {\n  call void @_Rhelper()\n}\n\
                  define void @_Rhelper() {\n  call void @z()\n}\n\
                  define void @a() {\n  call void @_Rhelper()\n}\n";
    let text = expanded(ll);
    assert_eq!(text.matches("define void").count(), 3);
    assert!(text.starts_with("_Rhelper\n"));
    assert!(text.find("\na\n").unwrap() < text.find("\nz\n").unwrap());
}

#[test]
fn only_the_diagnostic_use_of_an_asm_location_is_ignored() {
    let ll = "define void @row() {\n  call void asm \"nop\", \"\"(), !srcloc !2\n  ret void\n}\n!2 = !{i64 123}\n";
    let key = closure;
    let moved = ll.replace("123", "456");
    assert_eq!(key(ll), key(&moved));
    assert_ne!(key(ll), key(&ll.replace("nop", "pause")));
    let shared = |s: &str| s.replace("ret void", "ret void, !other !2");
    assert_ne!(key(&shared(ll)), key(&shared(&moved)));
}

#[test]
fn closure_does_not_depend_on_the_module_numbering() {
    let a = "define void @n_1() #0 {\n  ret void, !x !3\n}\nattributes #0 = { nounwind }\n!3 = !{!3, !4}\n!4 = !{i32 1}\n";
    let b = "define void @n_1() #7 {\n  ret void, !x !9\n}\nattributes #7 = { nounwind }\n!9 = !{!9, !1}\n!1 = !{i32 1}\n";
    assert_eq!(closure(a), closure(b));
    let c = "define void @n_1() #7 {\n  ret void, !x !9\n}\nattributes #7 = { nounwind }\n!9 = !{!9, !1}\n!1 = !{i32 2}\n";
    assert_ne!(closure(a), closure(c));
}

#[test]
fn paired_domain_canonicalizes_only_verified_anon_constants() {
    let a = "define void @row_a() {\n  call void @sink(ptr @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.0)\n}\n\
                 define void @_Rsink() {\n  ret void\n}\n\
                 @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.0 = private unnamed_addr constant [3 x i8] c\"x\\00\", align 1, !guid !0\n\
                 !0 = !{i64 42}\n";
    let b = a
        .replace(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        )
        .replace("i64 42", "i64 -9");
    let combined = format!("{a}define void @row_b() {{\n  ret void\n}}\n");
    let (left, right) = paired_closures(&combined, &["row_a"], &["row_b"]).unwrap();
    assert_eq!(Some(left), closure_in_pair_domain(a));
    let standalone_b = "define void @row_b() {\n  ret void\n}\n";
    assert_eq!(Some(right), closure_in_pair_domain(standalone_b));
    assert_eq!(closure_in_pair_domain(a), closure_in_pair_domain(&b));
}

#[test]
fn paired_domain_rejects_bad_partitions_and_foreign_row_reachability() {
    let ll = "define void @a() {\n  call void @_Rhelper()\n}\ndefine void @_Rhelper() {\n  call void @b()\n}\ndefine void @b() {\n  ret void\n}\n";
    assert!(paired_closures(ll, &["a"], &["b"]).is_none());
    assert!(paired_closures(ll, &["a", "a"], &["b"]).is_none());
    assert!(paired_closures(ll, &["a"], &[]).is_none());
    assert!(paired_closures(ll, &["a", "b"], &["b"]).is_none());
    let duplicate = "define void @a() {\n  ret void\n}\ndefine void @a() {\n  ret void\n}\ndefine void @b() {\n  ret void\n}\n";
    assert!(paired_closures(duplicate, &["a"], &["b"]).is_none());
}

#[test]
fn anon_normalization_preserves_ordinal_payload_and_quoted_text() {
    let make = |ordinal: &str, payload: &str, guid: &str| {
        format!(
            "define void @row() {{\n  call void @take(ptr @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.{ordinal})\n}}\n@anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.{ordinal} = private unnamed_addr constant [3 x i8] c\"{payload}\", align 1, !guid !0\n!0 = !{{i64 {guid}}}\n"
        )
    };
    let a = make("0", "x\\00", "1");
    assert_eq!(
        closure_in_pair_domain(&a),
        closure_in_pair_domain(&make("0", "x\\00", "2"))
    );
    assert_ne!(
        closure_in_pair_domain(&a),
        closure_in_pair_domain(&make("1", "x\\00", "2"))
    );
    assert_ne!(
        closure_in_pair_domain(&a),
        closure_in_pair_domain(&make("0", "y\\00", "2"))
    );
    assert!(
        closure_in_pair_domain(&a.replace(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        ))
        .is_none()
    );
    assert!(closure_in_pair_domain(&a.replace("!guid !0", "!guid !7")).is_none());
    let asm = a.replace(
        "call void @take(ptr @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.0)",
        "call void asm \\\"@anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.99\\\", \\\"\\\"()\n  call void @take(ptr @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.0)",
    );
    assert!(closure_in_pair_domain(&asm).is_none());
    let comment = a.replace(
        "ptr @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.0)",
        "ptr @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.0) ; @anon.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.99",
    );
    assert!(closure_in_pair_domain(&comment).is_none());
}

#[test]
fn anonymous_global_cycles_and_equal_payload_multiplicity_are_preserved() {
    let p = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let globals = format!(
        "@anon.{p}.0 = private unnamed_addr constant ptr @anon.{p}.1, !guid !0\n@anon.{p}.1 = private unnamed_addr constant ptr @anon.{p}.0, !guid !1\n!0 = !{{i64 1}}\n!1 = !{{i64 2}}\n"
    );
    let rooted =
        format!("define void @row() {{\n  call void @take(ptr @anon.{p}.0)\n}}\n{globals}");
    assert!(closure_in_pair_domain(&rooted).is_some());
    let two = format!(
        "define void @row() {{\n  call void @take(ptr @anon.{p}.0, ptr @anon.{p}.1)\n}}\n@anon.{p}.0 = private unnamed_addr constant [2 x i8] c\"x\\00\", !guid !0\n@anon.{p}.1 = private unnamed_addr constant [2 x i8] c\"x\\00\", !guid !1\n!0 = !{{i64 1}}\n!1 = !{{i64 2}}\n"
    );
    let one = two.replace(&format!("ptr @anon.{p}.1"), "ptr null");
    assert_ne!(closure_in_pair_domain(&two), closure_in_pair_domain(&one));
}
