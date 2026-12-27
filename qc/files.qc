((driver qc/kernel/map-width.qc qc/kernel/js-goal.qc qc/kernel/lib/list.qc qc/kernel/lib/table.qc qc/kernel/lib/names.qc
   qc/kernel/lib/linux.qc qc/kernel/lib/host.qc qc/kernel/lib/run.qc qc/kernel/lib/pack.qc qc/qx/lz-pack.qc
   qc/qx/text.qc qc/qx/valgrind.qc qc/qx/residual.qc qc/kernel/lib/asked.qc qc/kernel/activator.qc qc/qx/program.qc
   qc/qx/keep.qc qc/qx/guard.qc qc/qx/copies.qc qc/qx/lint-print.qc qc/qx/lint.qc qc/qx/sealed.qc qc/qx/outline.qc
   qc/qx/parts.qc qc/qx/link.qc qc/qx/fronts-pure.qc qc/qx/data.qc qc/qx/prof-cmd.qc qc/qx/warmed.qc qc/qx/rounds.qc
   qc/qx/elf.qc qc/qx/by.qc qc/qx/scopes.qc qc/qx/basics.qc qc/qx/main.qc)
 (checker qc/kernel/fail.qc type-rules)
 (type-rules qc/kernel/lib/list.qc qc/kernel/rings.qc qc/kernel/lib/int-set.qc qc/kernel/lib/names.qc qc/kernel/tab.qc
   qc/kernel/ops.qc qc/kernel/activator.qc qc/kernel/expr.qc qc/kernel/ty.qc qc/kernel/ty-own.qc qc/kernel/ty-given.qc
   qc/kernel/ty-judge.qc qc/kernel/ty-solve.qc qc/kernel/ty-test.qc qc/kernel/ty-scheme.qc qc/kernel/ty-decl.qc
   qc/kernel/ty-narrow.qc qc/kernel/ty-twin.qc qc/kernel/ty-walk.qc qc/kernel/ty-lift.qc qc/kernel/ty-keep.qc
   qc/kernel/ty-rows.qc qc/kernel/ty-check.qc)
 (printer qc/kernel/fail.qc qc/kernel/read.qc qc/kernel/with-number.qc qc/kernel/lib/bits.qc qc/kernel/lib/names.qc
   qc/kernel/unsigned.qc qc/kernel/tab.qc qc/kernel/ops.qc qc/kernel/print-types.qc qc/kernel/lib/list.qc maps
   qc/kernel/term.qc qc/kernel/activator.qc qc/kernel/fact.qc qc/kernel/spans.qc qc/kernel/rounds.qc qc/kernel/played.qc
   qc/kernel/rings.qc qc/kernel/ints.qc qc/kernel/lib/sort.qc qc/kernel/expr.qc qc/kernel/print-join.qc
   qc/kernel/print-tails.qc qc/kernel/print.qc qc/kernel/print-state.qc qc/kernel/print-passes.qc
   qc/kernel/print-hoist.qc qc/kernel/print-ready.qc qc/kernel/print-pairs.qc qc/kernel/move.qc qc/kernel/print-ops.qc
   qc/kernel/print-forms.qc qc/kernel/print-values.qc qc/kernel/print-partly.qc qc/kernel/print-roots.qc
   qc/kernel/print-sink.qc qc/kernel/print-fill.qc qc/kernel/print-regs.qc qc/kernel/print-homes.qc
   qc/kernel/print-held.qc qc/kernel/print-code.qc qc/kernel/print-moves.qc qc/kernel/print-layout.qc
   qc/kernel/print-cuts.qc qc/kernel/print-build.qc qc/kernel/print-link.qc qc/kernel/print-order.qc
   qc/kernel/lib/store.qc qc/kernel/kept.qc qc/kernel/print-kept.qc qc/kernel/print-term.qc qc/kernel/print-known.qc
   qc/kernel/print-unit.qc qc/kernel/print-queue.qc qc/kernel/print-part.qc qc/kernel/mixed.qc qc/kernel/lib/asked.qc
   qc/kernel/image.qc)
 (print-mixed printer qc/kernel/print-mixed.qc)
 (trained qc/kernel/lib/list.qc qc/kernel/lib/sort.qc qc/kernel/lib/names.qc qc/kernel/lib/table.qc
   qc/kernel/lib/linux.qc qc/kernel/lib/host.qc qc/kernel/lib/run.qc qc/qx/text.qc qc/qx/trained.qc)
 (rooted printer qc/kernel/roots.qc)
 (aot qc/kernel/lib/list.qc qc/kernel/lib/table.qc qc/kernel/lib/linux.qc qc/kernel/lib/host.qc qc/kernel/lib/run.qc
   qc/kernel/lib/pack.qc qc/qx/text.qc qc/qx/residual.qc qc/kernel/lib/asked.qc qc/kernel/activator.qc qc/qx/program.qc
   qc/qx/shebang.qc qc/kernel/lib/names.qc qc/kernel/js-goal.qc qc/kernel/js-facts.qc qc/kernel/js-flat.qc
   qc/kernel/js-home.qc qc/kernel/js-home-scope.qc qc/qx/js-names.qc qc/kernel/lua-tree.qc qc/kernel/lua-free.qc
   qc/qx/lua-names.qc qc/kernel/elf.qc qc/qx/aot-held.qc qc/qx/aot-main.qc)
 (maps qc/kernel/map-width.qc qc/kernel/maps.qc)
 (core qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/table.qc qc/kernel/read.qc maps qc/kernel/term.qc
   qc/kernel/activator.qc qc/kernel/fail.qc qc/kernel/words.qc)
 (specialization core qc/kernel/lib/f64.qc qc/kernel/with-number.qc qc/kernel/host.qc qc/kernel/spec.qc
   qc/kernel/names.qc qc/kernel/ops.qc qc/kernel/held.qc qc/kernel/branch.qc qc/kernel/slots.qc qc/kernel/unexit.qc
   qc/kernel/unexit-inner.qc qc/kernel/fixed.qc qc/kernel/handed.qc qc/kernel/ahead.qc qc/kernel/one-pair.qc
   qc/kernel/lent.qc qc/kernel/unread.qc qc/kernel/seen-reads.qc qc/kernel/stale.qc qc/kernel/unasked.qc
   qc/kernel/steady.qc qc/kernel/quiet-rounds.qc qc/kernel/asked-once.qc qc/kernel/gates.qc qc/kernel/rare-ways.qc
   qc/kernel/wholes.qc qc/kernel/opened.qc qc/kernel/callers-ask.qc qc/kernel/set-in.qc qc/kernel/tied.qc
   qc/kernel/fact.qc qc/kernel/spans.qc qc/kernel/rounds.qc qc/kernel/played.qc qc/kernel/quoted.qc qc/kernel/told.qc
   qc/kernel/exact.qc qc/kernel/paths.qc qc/kernel/carry.qc qc/kernel/usual.qc qc/kernel/versions.qc qc/kernel/trails.qc
   qc/kernel/sums.qc qc/kernel/clean.qc qc/kernel/simp.qc qc/kernel/apart.qc qc/kernel/callers.qc
   qc/kernel/finish-steps.qc qc/kernel/near.qc qc/kernel/part.qc qc/kernel/kin.qc qc/kernel/known.qc qc/kernel/sink.qc
   qc/kernel/frames.qc qc/kernel/alike.qc qc/kernel/rules.qc qc/kernel/tab.qc qc/kernel/rings.qc qc/kernel/run-fact.qc
   qc/kernel/run-code.qc qc/kernel/run-state.qc qc/kernel/run-said.qc qc/kernel/run-val.qc qc/kernel/run-lift.qc
   qc/kernel/run-heap.qc qc/kernel/run-ev.qc qc/kernel/run-calls.qc qc/kernel/run-ways.qc qc/kernel/run-refs.qc
   qc/kernel/run-new.qc qc/kernel/run-cases.qc qc/kernel/run-fields.qc qc/kernel/run-spec.qc qc/kernel/run-ops.qc
   qc/kernel/run-rounds.qc qc/kernel/run-params.qc qc/kernel/run-unread.qc qc/kernel/run-finish.qc
   qc/kernel/run-unit.qc)
 (specializer specialization qc/kernel/unwatched-lifts.qc)
 (mix specialization qc/kernel/lib/sort.qc qc/kernel/lib/int-set.qc qc/kernel/facts.qc qc/kernel/descent.qc
   qc/kernel/grow.qc qc/kernel/idle.qc qc/kernel/whole.qc qc/kernel/merged.qc qc/kernel/bta-ends.qc qc/kernel/bta.qc
   qc/kernel/lasting.qc qc/kernel/mix.qc qc/kernel/staged.qc)
 (run mix qc/kernel/layers.qc)
 (rules core qc/kernel/lib/int-set.qc qc/kernel/facts.qc qc/kernel/ops.qc qc/kernel/slow.qc qc/kernel/safe.qc)
 (agree mix qc/kernel/agree-run.qc qc/kernel/agree-shape.qc qc/kernel/agree-flat.qc qc/kernel/agree-live.qc
   qc/kernel/agree-plain.qc qc/kernel/agree-learn.qc qc/kernel/agree-late.qc qc/kernel/agree-out.qc
   qc/kernel/agree-carry.qc qc/kernel/agree-range.qc qc/kernel/agree-parts.qc qc/kernel/agree-count.qc
   qc/kernel/agree.qc qc/kernel/whole-made.qc qc/kernel/same-work.qc qc/kernel/mixed.qc qc/kernel/mix-calls.qc)
 (objects qc/kernel/lib/dec-text.qc qc/kernel/lib/flood.qc qc/kernel/lib/weak.qc qc/kernel/objects.qc)
 (lua objects qc/kernel/flow.qc qc/kernel/ends.qc qc/kernel/lua-data.qc qc/kernel/lua-frame.qc qc/kernel/frame.qc
   qc/kernel/lua-num.qc qc/kernel/number.qc qc/kernel/lua-tree.qc qc/kernel/lua-free.qc qc/kernel/lua-chunk-id.qc
   qc/kernel/lua.qc qc/kernel/lua-chunk.qc qc/kernel/lua-known.qc qc/kernel/lua-const.qc qc/kernel/lua-number.qc
   qc/kernel/learned.qc qc/kernel/lua-hot.qc qc/kernel/lua-mould.qc qc/kernel/lua-call.qc qc/kernel/lua-classed.qc
   qc/kernel/lua-stmt.qc qc/kernel/lua-body.qc qc/kernel/lua-append.qc qc/kernel/lua-table.qc qc/kernel/lua-iter.qc
   qc/kernel/lua-debug.qc qc/kernel/lua-locals.qc qc/kernel/lua-load.qc qc/kernel/lua-gc.qc qc/kernel/lua-io.qc
   qc/kernel/lua-lib.qc qc/kernel/lua-require.qc qc/kernel/lua-str.qc qc/kernel/lua-fmt.qc qc/kernel/lua-co.qc
   qc/kernel/needs.qc qc/kernel/lua-needs.qc)
 (qc-parser qc/kernel/lib/list.qc qc/kernel/activator.qc qc/kernel/syntax/core.qc qc/kernel/syntax/qc.qc)
 (lua-parser qc/kernel/lib/list.qc qc/kernel/lib/bits.qc qc/kernel/lib/hex-real.qc qc/kernel/lib/names.qc
   qc/kernel/lua-chunk-id.qc qc/kernel/lua-tree.qc qc/kernel/lua-free.qc qc/kernel/syntax/core.qc
   qc/kernel/syntax/lua-limits.qc qc/kernel/syntax/lua-lex.qc qc/kernel/syntax/lua-born.qc qc/kernel/syntax/lua.qc
   qc/kernel/syntax/climb.qc)
 (js-parser qc/kernel/lib/dec-text.qc qc/kernel/lib/list.qc qc/kernel/lib/big.qc qc/kernel/lib/hex-real.qc
   qc/kernel/lib/bits.qc qc/kernel/lib/num-text.qc qc/kernel/float-text.qc qc/kernel/lib/utf.qc qc/kernel/lib/f64.qc
   qc/kernel/lib/names.qc qc/kernel/syntax/core.qc qc/kernel/js-goal.qc qc/kernel/js-space.qc qc/kernel/js-facts.qc
   qc/kernel/js-package.qc qc/kernel/syntax/js-tree.qc qc/kernel/syntax/js-lex.qc qc/kernel/syntax/js-given.qc
   qc/kernel/lib/rx-tree.qc qc/kernel/syntax/js-regex.qc qc/kernel/syntax/js-regex-class.qc qc/kernel/syntax/js.qc
   qc/kernel/syntax/js-expr.qc qc/kernel/syntax/jsx.qc qc/kernel/syntax/climb.qc qc/kernel/syntax/js-class.qc
   qc/kernel/syntax/js-decor.qc qc/kernel/syntax/js-module.qc qc/kernel/syntax/js-early.qc
   qc/kernel/syntax/js-early-expr.qc qc/kernel/syntax/ts-tree.qc qc/kernel/syntax/ts-type.qc
   qc/kernel/syntax/ts-claim.qc qc/kernel/syntax/ts.qc qc/kernel/syntax/ts-notes.qc qc/kernel/syntax/ts-types.qc
   qc/kernel/js-flat.qc qc/kernel/js-home.qc qc/kernel/js-home-scope.qc qc/kernel/js-lean.qc)
 (js-joiner qc/kernel/lib/table.qc js-parser qc/kernel/syntax/js-join.qc)
 (launcher qc/kernel/lib/list.qc qc/kernel/start.qc qc/kernel/start-head.qc)
 (start launcher qc/kernel/start-main.qc)
 (alone launcher qc/kernel/alone.qc)
 (ready launcher qc/kernel/ready.qc qc/kernel/ready-main.qc)
 (cut launcher qc/kernel/ready.qc qc/kernel/cut-index.qc qc/kernel/cut.qc qc/kernel/cut-main.qc)
 (seen launcher qc/kernel/ready.qc qc/kernel/cut-index.qc qc/kernel/cut.qc qc/kernel/seen.qc qc/kernel/seen-main.qc)
 (js-lib objects qc/kernel/js-space.qc qc/kernel/flow.qc qc/kernel/ends.qc qc/kernel/frame.qc qc/kernel/bytes.qc
   qc/kernel/float-text.qc qc/kernel/lib/u16-text.qc qc/kernel/lib/lz.qc qc/kernel/lib/ucd-pack.qc qc/kernel/lib/sbig.qc
   qc/kernel/lib/tz.qc qc/kernel/lib/tz-zone.qc qc/kernel/lib/ucd.qc qc/kernel/lib/cldr.qc qc/kernel/lib/rx-tree.qc
   qc/kernel/lib/uni-index.qc qc/kernel/lib/re-vset.qc)
 (js qc/kernel/needs.qc qc/kernel/wasm-host.qc js-lib qc/kernel/number.qc qc/kernel/js.qc qc/kernel/js-realm.qc
   qc/kernel/js-asked.qc qc/kernel/learned.qc)
 (wasm-parser qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/big.qc qc/kernel/lib/hex-real.qc
   qc/kernel/lib/bits.qc qc/kernel/lib/utf.qc qc/kernel/wast-tree.qc qc/kernel/syntax/core.qc qc/kernel/syntax/wat.qc
   qc/kernel/syntax/wat-ops.qc qc/kernel/syntax/wat-num.qc qc/kernel/syntax/wat-code.qc qc/kernel/syntax/wat-module.qc
   qc/kernel/syntax/wast.qc)
 (wasm-decoder qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/f64.qc qc/kernel/lib/bits.qc
   qc/kernel/lib/utf.qc qc/kernel/wasm-tree.qc qc/kernel/wasm-type.qc qc/kernel/wasm-data.qc qc/kernel/wasm-num.qc
   qc/kernel/wasm-read.qc qc/kernel/wasm-valid.qc qc/kernel/wasm-code.qc qc/kernel/wasm-module.qc
   qc/kernel/wasm-program.qc)
 (wasm qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/f64.qc qc/kernel/lib/big.qc qc/kernel/lib/hex-real.qc
   qc/kernel/lib/num-text.qc qc/kernel/lib/warm.qc qc/kernel/lib/bits.qc qc/kernel/lib/utf.qc qc/kernel/lib/dec-text.qc
   qc/kernel/float-text.qc qc/kernel/wast-tree.qc qc/kernel/wasm-tree.qc qc/kernel/wasm-type.qc qc/kernel/wasm-data.qc
   qc/kernel/frame.qc qc/kernel/wasm-num.qc qc/kernel/wasm-read.qc qc/kernel/wasm-valid.qc qc/kernel/wasm-code.qc
   qc/kernel/wasm-module.qc qc/kernel/lib/text-move.qc qc/kernel/wasm-mem.qc qc/kernel/wasm-ops.qc
   qc/kernel/wasm-simd.qc qc/kernel/wasm-run.qc qc/kernel/wasm-inst.qc qc/kernel/wasm-script.qc qc/kernel/wasm-host.qc
   qc/kernel/wasm-engine.qc qc/kernel/wasm-program.qc qc/kernel/lib/linux.qc qc/kernel/wasi.qc qc/kernel/wasm-wasi.qc)
 (jones type-rules core qc/qx/text.qc qc/qx/work.qc qc/kernel/reason.qc qc/qx/jones.qc)
 (c-printer qc/kernel/fail.qc qc/kernel/lib/list.qc qc/qx/text.qc qc/kernel/read.qc qc/kernel/lib/names.qc
   qc/kernel/tab.qc qc/kernel/ops.qc qc/kernel/activator.qc qc/qx/c-print.qc)
 (asked qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/ops.qc maps qc/qx/asked.qc qc/qx/kinds.qc)
 (check qc/kernel/map-width.qc qc/kernel/lib/list.qc qc/kernel/lib/table.qc qc/kernel/lib/linux.qc qc/kernel/lib/host.qc
   qc/kernel/lib/run.qc qc/kernel/lib/pack.qc qc/kernel/lib/names.qc qc/kernel/ops.qc qc/qx/text.qc qc/qx/valgrind.qc
   qc/qx/residual.qc qc/qx/work.qc)
 (programs (specializer specializer () (spec-lined) direct) (mix () () () special) (run run () (made-whole))
   (agree () () () special) (printer () () () special) (print-mixed () () () special)
   (rooted rooted () (roots-of) layout) (slow rules () (slow-check)) (checker checker () (checked-types) layout)
   (surface () () () special) (driver driver () () checked direct) (aot () () () special direct)
   (alone () () () special) (check () () () special direct) (prof () () () special)
   (first driver (qc/qx/first.qc) () checked direct) (start start () () checked direct)
   (ready ready () () checked direct) (seen seen () () checked direct) (cut cut () () checked direct)
   (jones jones () ((fn (x) (jones-of x))) layout) (asked asked () (unit-asks) layout nozero) (c c-printer () (c-of))
   (proven specializer (qc/qx/proven.qc) (proven-in)) (js-joiner () () () special direct)
   (prelude () () () special direct)))
