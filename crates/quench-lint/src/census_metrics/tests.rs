use super::*;

fn parse(source: &str) -> syn::File {
    syn::parse_str(source).expect("test source parses")
}

#[test]
fn opcode_table_entries_are_counted() {
    let file = parse("opcodes!($; Nop => Effect::PURE; layout Scalar, @ R, Add => X::Y, @ R);");
    assert_eq!(opcode_variants(&file), 2);
}

#[test]
fn staged_opcodes_are_the_rows_that_declare_a_decoder() {
    let file = parse(
        "opcodes!($; Nop => Effect::PURE; layout Scalar, @ R, Add => X::Y; layout Scalar; staged Flow; step Body, @ R,
         Sub => X::Y; layout Scalar; staged Value, @ R);",
    );
    assert_eq!(staged_opcodes(&file), 2);
}

#[test]
fn text_lines_skip_comments_and_blanks() {
    assert_eq!(text_lines("# note\n\nfoo Op::A 1\n  bar 2\n"), 2);
}

#[test]
fn debt_files_sum_their_counts() {
    let derivation =
        "# total 9\na.rs fn:lane_* 4\na.rs op:Add 2\nb.rs Class:Call 1\nc.rs list:Nop 2\n";
    assert_eq!(debt_total(derivation), 9);
    assert_eq!(opcode_name_debt(derivation), 3);
    assert_eq!(
        debt_total("# total 3\nquench-runtime/src/webs.rs 1\nx/y.rs 2\n"),
        3
    );
}

#[test]
fn opcode_arms_count_op_and_class_patterns_outside_tests() {
    let file = parse(
        "fn f() { match x { Op::A => 1, Class::B | Class::C => 2, Other::D => 3, _ => 4 } }
         #[cfg(test)] mod tests { fn g() { match x { Op::A => 1, _ => 2 } } }",
    );
    assert_eq!(opcode_arms(&file), 2);
}

#[test]
fn opcode_arms_count_identity_predicates_on_opcodes_outside_tests() {
    let file = parse(
        "fn f(i: I) { match i.op() { opcode if opcode.is_return() && x.is_nop() => 1, _ if i.op().is_load_capture() => 2,
             _ if cell.is_return() => 3, _ => 4 } }
         fn g(op: Op) -> bool { op.is_jump() || op.allocates() }
         #[cfg(test)] mod tests { fn h(op: Op) -> bool { op.is_jump() } }",
    );
    assert_eq!(opcode_arms(&file), 3);
}

#[test]
fn the_catalog_names_its_identity_predicates() {
    let names = catalog_predicates();
    assert!(names.contains("is_load_capture") && names.contains("is_jump_binary_false"));
    assert!(!names.contains("allocates"));
}

#[test]
fn frame_structs_match_names() {
    let file = parse("struct Frame; struct LaneFrame; struct Activation; struct Framer;");
    assert_eq!(frame_structs(&file), 3);
}

#[test]
fn exit_mechanisms_count_variants_and_constants() {
    let file = parse(
        "enum LaneExit { A, B, C } const X_EXIT: u8 = 0; const Y_STATUS: u8 = 1; const Z: u8 = 2;",
    );
    assert_eq!(exit_mechanisms(&file), 5);
}

#[test]
fn tier_policy_literals_count_numbers_in_measured() {
    let file = parse(
        "const OTHER: T = T { a: 7 }; const MEASURED: T = T { a: 1000, b: (1, 2), c: -16_000, e: usize::MAX, ..MEASURED.x };",
    );
    assert_eq!(tier_policy_literals(&file), 4);
}

#[test]
fn entry_uses_are_type_references_outside_the_definition() {
    let file = parse(
        "type Entry = fn(); struct S { e: Entry } fn f(a: Option<Entry>, b: LaneExit::Entry) {}",
    );
    assert_eq!(entry_uses(&file), 2);
    assert_eq!(entry_uses(&parse("struct Entry; fn f(a: Entry) {}")), 0);
}

#[test]
fn decoder_classes_are_distinct_arms_of_the_row_functions() {
    let file = parse(
        "fn numeric_row(i: I) { match i.class() { Class::A | Class::B => 1, _ => 2 } }
         fn heap_row(i: I) { match i.class() { Class::B => 1, Class::C if x => 2, _ => 3 } }
         fn named_row(i: I) { match i.class() { Class::E => 1, _ => 2 } }
         fn reject(i: I) { match i.class() { Class::D => 1, _ => 2 } }",
    );
    assert_eq!(decoder_classes(&file), 4);
}

#[test]
fn untagged_accesses_are_trusted_flags_calls_outside_tests() {
    let file = parse(
        "fn f() { b.load(t, MemFlagsData::trusted(), a, 0); b.store(ir::MemFlagsData::trusted(), v, a, 0); regions::frame(); }
         #[cfg(test)] mod tests { fn g() { MemFlagsData::trusted(); } }",
    );
    assert_eq!(untagged_memory_accesses(&file), 2);
}

#[test]
fn fact_homes_count_memo_cache_hint_and_proof_types() {
    let file = parse(
        "struct ConcatMemo; struct FieldCache; struct HolderHint; struct LocalProofs; struct Cached; mod m { struct ReadMemo; }",
    );
    assert_eq!(fact_homes(&file), 5);
}

#[test]
fn epoch_fields_count_named_fields() {
    let file = parse("struct A { layout_epoch: u32, epoch: u32, epochs: u8 } struct B(u32);");
    assert_eq!(epoch_fields(&file), 2);
}

#[test]
fn guest_reentries_and_wall_clock_reads_skip_tests() {
    let file = parse(
        "fn f() { vm.call_value(a); x.call_values(); let t = Instant::now(); let u = std::time::Instant::now(); now(); }
         #[cfg(test)] mod tests { fn g() { vm.call_value(a); Instant::now(); } }",
    );
    assert_eq!(guest_reentries(&file), 1);
    assert_eq!(wall_clock_reads(&file), 2);
}

#[test]
fn stable_epoch_reads_count_method_and_path_calls_outside_tests() {
    let file = parse(
        "fn prototype_layout_epoch() {}
         fn f() { self.heap.prototype_layout_epoch(); crate::heap::cell::intrinsic_epoch(); prototype_layout_epoch(); x.intrinsic_epochs(); }
         #[cfg(test)] mod tests { fn g() { x.prototype_layout_epoch(); intrinsic_epoch(); } }",
    );
    assert_eq!(stable_epoch_reads(&file), 2);
}

#[test]
fn mode_reads_count_reader_calls_and_execution_mode_comparisons() {
    let file = parse(
        "fn f() { JitMode::process(); quench_runtime::JitMode::process(); jit_mode::tiers_allowed(t);
                  if vm.execution_mode == ExecutionMode::Compiled {} if m != crate::ExecutionMode::Interpreted {}
                  vm.set_execution_mode(ExecutionMode::Compiled); process(); }
         #[cfg(test)] mod tests { fn g() { JitMode::process(); } }",
    );
    assert_eq!(mode_reads(&file), 5);
}

#[test]
fn code_lines_leave_out_what_a_file_split_adds() {
    let text = "//! doc\nuse a::b;\npub(crate) use c::d;\nmod e;\npub mod f;\n#[inline]\n\nfn g() {\n    1\n}\n";
    assert_eq!(code_lines(text), 3);
}

#[test]
fn slow_paths_are_cold_or_named_for_a_miss() {
    let file = parse(
        "#[cold] fn a() {} #[cfg_attr(not(x), cold, inline(never))] fn b() {} fn read_miss() {} \
         fn generic_step() {} fn fast() {} fn missing_link() {} \
         impl T { fn slow_path(&self) {} } #[cfg(test)] mod tests { fn x_miss() {} }",
    );
    assert_eq!(slow_paths(&file), 5);
}
