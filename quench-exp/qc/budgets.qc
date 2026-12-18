; budgets.qc: every budget of the cost model and its backpressure, in one table. A budget bounds a
; decision whose benefit the cost algebra estimates (expected uses x cost saved per use) against
; what it spends (specialization work, code, memory), so that work which cannot pay for itself
; stops instead of growing. Each row has one owner, the lane whose code reads it:
;
;   (defbudget NAME LIMIT UNIT OWNER PURPOSE)
;
; Rows are data, read the way qc/ops/prims.qc's defprims are: by QuenchCode (load-budgets!) and by
; build-time readers. Exhausting a budget is always safe: the generic path runs.

(defbudget fusion-code-size 256 code-ir ops
  "a fused Block's CODE (every arm, fallbacks included): beyond it, fusing costs more i-cache than the dispatches it saves")
(defbudget cells-per-proto 4096 cells vm
  "run-time specialized cells one prototype may hold: beyond it, sites stay generic")
(defbudget load-spec-work 100000 residual-nodes futamura
  "residual nodes mix may build while a chunk loads: beyond it, the rest runs on the interpreter")
(defbudget gc-debt-ratio 2 heap-growth memory
  "the heap may grow to this multiple of the live bytes before a collection (heap::GC_GROWTH)")
(defbudget demote-strikes 4 invalidations algebra
  "consecutive invalidations of a stable fact, each after a re-specialization, before it is demoted")
(defbudget demote-backoff 8 writes algebra
  "the first demotion's length in writes to the fact; each further demotion doubles it")
