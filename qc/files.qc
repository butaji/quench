((driver qc/kernel/js-goal.qc qc/kernel/lib/list.qc qc/kernel/lib/table.qc qc/kernel/lib/names.qc qc/kernel/lib/linux.qc
   qc/kernel/lib/host.qc qc/kernel/lib/run.qc qc/kernel/lib/pack.qc qc/qx/lz-pack.qc qc/qx/text.qc qc/qx/valgrind.qc
   qc/qx/residual.qc qc/qx/program.qc qc/qx/keep.qc qc/qx/guard.qc qc/qx/copies.qc qc/qx/lint-print.qc qc/qx/lint.qc
   qc/qx/sealed.qc qc/qx/outline.qc qc/qx/link.qc qc/qx/fronts-pure.qc qc/qx/data.qc qc/qx/prof-cmd.qc qc/qx/warmed.qc
   qc/qx/rounds.qc qc/qx/elf.qc qc/qx/by.qc qc/qx/scopes.qc qc/qx/basics.qc qc/qx/main.qc)
 (checker qc/kernel/ty-fail.qc type-rules)
 (type-rules qc/kernel/lib/list.qc qc/kernel/lib/int-set.qc qc/kernel/lib/names.qc qc/kernel/tab.qc qc/kernel/ops.qc
   qc/kernel/expr.qc qc/kernel/ty.qc qc/kernel/ty-own.qc qc/kernel/ty-given.qc qc/kernel/ty-judge.qc
   qc/kernel/ty-solve.qc qc/kernel/ty-test.qc qc/kernel/ty-scheme.qc qc/kernel/ty-decl.qc qc/kernel/ty-narrow.qc
   qc/kernel/ty-twin.qc qc/kernel/ty-walk.qc qc/kernel/ty-lift.qc qc/kernel/ty-keep.qc qc/kernel/ty-rows.qc
   qc/kernel/ty-check.qc)
 (printer qc/kernel/read.qc qc/kernel/with-number.qc qc/kernel/lib/bits.qc qc/kernel/lib/names.qc qc/kernel/unsigned.qc
   qc/kernel/tab.qc qc/kernel/ops.qc qc/kernel/qs-types.qc qc/kernel/lib/list.qc qc/kernel/maps.qc qc/kernel/term.qc
   qc/kernel/fact.qc qc/kernel/spans.qc qc/kernel/rounds.qc qc/kernel/ints.qc qc/kernel/lib/sort.qc qc/kernel/expr.qc
   qc/kernel/qs-join.qc qc/kernel/qs.qc qc/kernel/qs-state.qc qc/kernel/qs-passes.qc qc/kernel/qs-hoist.qc
   qc/kernel/qs-ready.qc qc/kernel/qs-late.qc qc/kernel/qs-pairs.qc qc/kernel/move.qc qc/kernel/qs-ops.qc
   qc/kernel/qs-forms.qc qc/kernel/qs-values.qc qc/kernel/qs-roots.qc qc/kernel/qs-sink.qc qc/kernel/qs-fill.qc
   qc/kernel/qs-regs.qc qc/kernel/qs-homes.qc qc/kernel/qs-held.qc qc/kernel/qs-code.qc qc/kernel/qs-layout.qc
   qc/kernel/qs-build.qc qc/kernel/qs-link.qc qc/kernel/qs-kept.qc qc/kernel/qs-print.qc qc/kernel/qs-unit.qc
   qc/kernel/qs-queue.qc qc/kernel/image.qc)
 (rooted printer qc/kernel/roots.qc)
 (aot qc/kernel/lib/list.qc qc/kernel/lib/table.qc qc/kernel/lib/linux.qc qc/kernel/lib/host.qc qc/kernel/lib/run.qc
   qc/kernel/lib/pack.qc qc/qx/text.qc qc/qx/residual.qc qc/qx/program.qc qc/qx/shebang.qc qc/kernel/lib/names.qc
   qc/kernel/js-goal.qc qc/kernel/js-facts.qc qc/kernel/js-flat.qc qc/kernel/js-home.qc qc/qx/aot-main.qc)
 (core qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/table.qc qc/kernel/read.qc qc/kernel/maps.qc
   qc/kernel/term.qc qc/kernel/words.qc)
 (specialization core qc/kernel/with-number.qc qc/kernel/spec.qc qc/kernel/ops.qc qc/kernel/held.qc qc/kernel/branch.qc
   qc/kernel/slots.qc qc/kernel/fixed.qc qc/kernel/handed.qc qc/kernel/ahead.qc qc/kernel/one-pair.qc qc/kernel/lent.qc
   qc/kernel/unread.qc qc/kernel/stale.qc qc/kernel/unasked.qc qc/kernel/steady.qc qc/kernel/quiet-rounds.qc
   qc/kernel/asked-once.qc qc/kernel/gates.qc qc/kernel/rare-ways.qc qc/kernel/wholes.qc qc/kernel/opened.qc
   qc/kernel/set-in.qc qc/kernel/tied.qc qc/kernel/fact.qc qc/kernel/spans.qc qc/kernel/rounds.qc qc/kernel/quoted.qc
   qc/kernel/told.qc qc/kernel/exact.qc qc/kernel/paths.qc qc/kernel/carry.qc qc/kernel/usual.qc qc/kernel/versions.qc
   qc/kernel/trails.qc qc/kernel/sums.qc qc/kernel/clean.qc qc/kernel/simp.qc qc/kernel/apart.qc qc/kernel/part.qc
   qc/kernel/kin.qc qc/kernel/known.qc qc/kernel/sink.qc qc/kernel/frames.qc qc/kernel/alike.qc qc/kernel/rules.qc)
 (specializer specialization qc/kernel/unwatched-lifts.qc)
 (mix specialization qc/kernel/lib/int-set.qc qc/kernel/facts.qc qc/kernel/descent.qc qc/kernel/grow.qc
   qc/kernel/idle.qc qc/kernel/whole.qc qc/kernel/merged.qc qc/kernel/bta-ends.qc qc/kernel/bta.qc qc/kernel/lasting.qc
   qc/kernel/mix.qc qc/kernel/staged.qc)
 (rules core qc/kernel/lib/int-set.qc qc/kernel/facts.qc qc/kernel/ops.qc qc/kernel/slow.qc qc/kernel/safe.qc)
 (agree mix qc/kernel/agree-run.qc qc/kernel/agree-shape.qc qc/kernel/agree-flat.qc qc/kernel/agree-live.qc
   qc/kernel/agree-plain.qc qc/kernel/agree-learn.qc qc/kernel/agree-late.qc qc/kernel/agree-out.qc
   qc/kernel/agree-carry.qc qc/kernel/agree-range.qc qc/kernel/agree-parts.qc qc/kernel/agree-count.qc
   qc/kernel/agree.qc qc/kernel/whole-made.qc qc/kernel/same-work.qc qc/kernel/mix-calls.qc)
 (objects qc/kernel/lib/dec-text.qc qc/kernel/lib/flood.qc qc/kernel/lib/weak.qc qc/kernel/objects.qc)
 (lua objects qc/kernel/flow.qc qc/kernel/ends.qc qc/kernel/lua-data.qc qc/kernel/lua-frame.qc qc/kernel/frame.qc
   qc/kernel/lua-num.qc qc/kernel/number.qc qc/kernel/lua-tree.qc qc/kernel/lua-free.qc qc/kernel/lua.qc
   qc/kernel/lua-chunk.qc qc/kernel/lua-known.qc qc/kernel/lua-const.qc qc/kernel/lua-number.qc qc/kernel/learned.qc
   qc/kernel/lua-hot.qc qc/kernel/lua-mould.qc qc/kernel/lua-call.qc qc/kernel/lua-stmt.qc qc/kernel/lua-body.qc
   qc/kernel/lua-append.qc qc/kernel/lua-table.qc qc/kernel/lua-iter.qc qc/kernel/lua-debug.qc qc/kernel/lua-locals.qc
   qc/kernel/lua-load.qc qc/kernel/lua-gc.qc qc/kernel/lua-io.qc qc/kernel/lua-lib.qc qc/kernel/lua-require.qc
   qc/kernel/lua-str.qc qc/kernel/lua-fmt.qc qc/kernel/lua-co.qc)
 (qc-parser qc/kernel/lib/list.qc qc/kernel/syntax/core.qc qc/kernel/syntax/qc.qc)
 (lua-parser qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lua-tree.qc qc/kernel/lua-free.qc
   qc/kernel/syntax/core.qc qc/kernel/syntax/lua-limits.qc qc/kernel/syntax/lua-lex.qc qc/kernel/syntax/lua.qc
   qc/kernel/syntax/climb.qc)
 (js-parser qc/kernel/lib/dec-text.qc qc/kernel/lib/list.qc qc/kernel/lib/big.qc qc/kernel/lib/bits.qc
   qc/kernel/lib/num-text.qc qc/kernel/float-text.qc qc/kernel/lib/utf.qc qc/kernel/lib/f64.qc qc/kernel/lib/names.qc
   qc/kernel/syntax/core.qc qc/kernel/js-goal.qc qc/kernel/js-space.qc qc/kernel/js-facts.qc qc/kernel/js-package.qc
   qc/kernel/syntax/js-tree.qc qc/kernel/syntax/js-lex.qc qc/kernel/lib/rx-tree.qc qc/kernel/syntax/js-regex.qc
   qc/kernel/syntax/js-regex-class.qc qc/kernel/syntax/js.qc qc/kernel/syntax/js-expr.qc qc/kernel/syntax/jsx.qc
   qc/kernel/syntax/climb.qc qc/kernel/syntax/js-class.qc qc/kernel/syntax/js-decor.qc qc/kernel/syntax/js-module.qc
   qc/kernel/syntax/js-early.qc qc/kernel/syntax/js-early-expr.qc qc/kernel/syntax/ts-tree.qc
   qc/kernel/syntax/ts-type.qc qc/kernel/syntax/ts-claim.qc qc/kernel/syntax/ts.qc qc/kernel/syntax/ts-notes.qc
   qc/kernel/syntax/ts-types.qc qc/kernel/js-flat.qc qc/kernel/js-home.qc qc/kernel/js-lean.qc)
 (js-joiner js-parser qc/kernel/syntax/js-join.qc)
 (start qc/kernel/lib/list.qc qc/kernel/start.qc qc/kernel/start-main.qc)
 (ready qc/kernel/lib/list.qc qc/kernel/start.qc qc/kernel/ready.qc qc/kernel/ready-main.qc)
 (seen qc/kernel/lib/list.qc qc/kernel/start.qc qc/kernel/ready.qc qc/kernel/cut.qc qc/kernel/seen.qc
   qc/kernel/seen-main.qc)
 (trained qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/table.qc qc/kernel/lib/linux.qc
   qc/kernel/lib/host.qc qc/kernel/lib/run.qc qc/qx/text.qc qc/qx/trained.qc)
 (cut qc/kernel/lib/list.qc qc/kernel/start.qc qc/kernel/ready.qc qc/kernel/cut.qc qc/kernel/cut-main.qc)
 (types js-parser qc/types/type.qc qc/types/text.qc qc/types/pick.qc qc/types/bound.qc qc/types/claim.qc
   qc/types/path.qc qc/types/range.qc qc/types/key.qc qc/types/free.qc qc/types/expr.qc qc/types/later.qc
   qc/types/flow.qc qc/types/given.qc qc/types/class.qc qc/types/this.qc qc/types/decor.qc qc/types/more.qc
   qc/types/space.qc qc/types/check.qc)
 (js-lib objects qc/kernel/js-space.qc qc/kernel/flow.qc qc/kernel/ends.qc qc/kernel/frame.qc qc/kernel/bytes.qc
   qc/kernel/lib/text-move.qc qc/kernel/float-text.qc qc/kernel/lib/u16-text.qc qc/kernel/lib/lz.qc
   qc/kernel/lib/ucd-pack.qc qc/kernel/lib/sbig.qc qc/kernel/lib/tz.qc qc/kernel/lib/tz-zone.qc qc/kernel/lib/ucd.qc
   qc/kernel/lib/cldr.qc qc/kernel/lib/rx-tree.qc qc/kernel/lib/uni-index.qc qc/kernel/lib/re-vset.qc)
 (js qc/kernel/wasm-host.qc js-lib qc/kernel/number.qc qc/kernel/js.qc qc/kernel/js-realm.qc qc/kernel/learned.qc)
 (wasm-parser qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/big.qc qc/kernel/lib/bits.qc
   qc/kernel/lib/utf.qc qc/kernel/wast-tree.qc qc/kernel/syntax/core.qc qc/kernel/syntax/wat.qc
   qc/kernel/syntax/wat-ops.qc qc/kernel/syntax/wat-num.qc qc/kernel/syntax/wat-code.qc qc/kernel/syntax/wat-module.qc
   qc/kernel/syntax/wast.qc)
 (wasm-decoder qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/f64.qc qc/kernel/lib/bits.qc
   qc/kernel/lib/utf.qc qc/kernel/wasm-tree.qc qc/kernel/wasm-type.qc qc/kernel/wasm-data.qc qc/kernel/wasm-num.qc
   qc/kernel/wasm-read.qc qc/kernel/wasm-valid.qc qc/kernel/wasm-code.qc qc/kernel/wasm-module.qc
   qc/kernel/wasm-program.qc)
 (wasm qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/lib/f64.qc qc/kernel/lib/big.qc qc/kernel/lib/num-text.qc
   qc/kernel/lib/warm.qc qc/kernel/lib/bits.qc qc/kernel/lib/utf.qc qc/kernel/lib/dec-text.qc qc/kernel/float-text.qc
   qc/kernel/wast-tree.qc qc/kernel/wasm-tree.qc qc/kernel/wasm-type.qc qc/kernel/wasm-data.qc qc/kernel/frame.qc
   qc/kernel/wasm-num.qc qc/kernel/wasm-read.qc qc/kernel/wasm-valid.qc qc/kernel/wasm-code.qc qc/kernel/wasm-module.qc
   qc/kernel/lib/text-move.qc qc/kernel/wasm-mem.qc qc/kernel/wasm-ops.qc qc/kernel/wasm-simd.qc qc/kernel/wasm-run.qc
   qc/kernel/wasm-inst.qc qc/kernel/wasm-script.qc qc/kernel/wasm-host.qc qc/kernel/wasm-engine.qc
   qc/kernel/wasm-program.qc qc/kernel/lib/linux.qc qc/kernel/wasi.qc qc/kernel/wasm-wasi.qc)
 (jones type-rules core qc/qx/text.qc qc/qx/work.qc qc/kernel/reason.qc qc/qx/jones.qc)
 (c-printer qc/kernel/ty-fail.qc qc/kernel/lib/list.qc qc/qx/text.qc qc/kernel/read.qc qc/kernel/lib/names.qc
   qc/kernel/tab.qc qc/kernel/ops.qc qc/qx/c-print.qc)
 (asked qc/kernel/lib/list.qc qc/kernel/lib/names.qc qc/kernel/ops.qc qc/kernel/maps.qc qc/qx/asked.qc qc/qx/kinds.qc)
 (check qc/kernel/lib/list.qc qc/kernel/lib/table.qc qc/kernel/lib/linux.qc qc/kernel/lib/host.qc qc/kernel/lib/run.qc
   qc/kernel/lib/pack.qc qc/kernel/lib/names.qc qc/kernel/ops.qc qc/qx/text.qc qc/qx/valgrind.qc qc/qx/residual.qc
   qc/qx/work.qc))
