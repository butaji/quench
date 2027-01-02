;; The upper 16 bits are stable across a collection. Never specialize on
;; a heap address. A function takes at most seven arguments, closure first.
(room JIT 8)              ; `hot`, or 0
(room GUARD-SPEC 8)
(def PROF-SIZE 312)       ; hits 1, free 1, FUEL at the last entry 2, score 4, alias 4, which code of it is the newest 4, 6 params * 32, 4 upvals * 16, how many calls came near the end 8, rows walked for it so far 8, the loop that was looked at last + 1, 4, the score that pays for its code once more 4, how many rows the interpreter has run in it since 8, what its code costs (COST-OF) 8
(def COST-SO-FAR 280) (def LOOP-LOOKED 288) (def PAID-AT 292) (def LOOP-RAN 296) (def COST-KEPT 304)
(def CHANGED 276) (def QUIET 277) (def POLY-ARGS 278)
(room PROFILE (* NONE PROF-SIZE))
(def (prof n) (+ PROFILE (* PROF-SIZE (- n (load8 FIRST-LUA 0)))))
(def (param-prof n i) (+ (prof n) 16 (<< (- i 1) 5)))   ; lo 8, hi 8, kind 8, layout 8
(def (upvals n k) (+ (prof n) 208 (<< k 4)))            ; uk 8, uv 8
(def (alias-of n) (load4 (prof n) 8))
(def (newest n) (load4 (prof n) 12))
;; What closure w has caught, of what is worth knowing ahead.
(apart (observe-caught n (w val) hits)
  (let (sz (if (object-word? w) (size-of w) 0))
    (rec ugo (k 0 off 16 up (upvals n 0) chg 0)
      (if (= k 4) chg
        (let (hit-chg
              (if (>= off sz)
                (do (if (not hits) (store8 up 0 0)) 0)
                (if (and hits (= (load8 up 0) 0)) 0
                  (let (u (loadv w off)
                        obj (object-word? u)
                        uk (if obj
                             (let (c (load1 u 0))
                               (if (= c K-FN) (let (id (load4 u 8)) (if (or (< id (load8 FIRST-LUA 0)) (and (!= id n) (<= (fn-count (fn id)) 40))) K-FN 0))
                                 (= c K-TABLE) K-TABLE
                                 (and (= c K-VALS) (= (size-of u) 16) (let (t (loadv u 8)) (and (object-word? t) (= (load1 t 0) K-TABLE)))) K-VALS 0))
                             (or (js-nullish? u) (float? u) (int? u) (= (tag-of u) T-BOOL)) 1 0)
                        uv (if (= uk 1) (int u) (= uk K-FN) (load4 u 8)
                             (= uk K-TABLE) (| (if (or (own? (layout-of u)) (= u (loadv ROOTS R-GLOBALS))) 0 (layout-word u)) (= (meta-of u) 0))
                             (= uk K-VALS) (let (t (loadv u 8)) (| (if (or (own? (layout-of t)) (= t (loadv ROOTS R-GLOBALS))) 0 (layout-word t)) (= (meta-of t) 0))) 0))
                    (if (not hits) (do (store8 up 0 uk) (store8 up 8 uv) 0)
                      (or (!= (load8 up 0) uk) (!= (load8 up 8) uv)) (do (store8 up 0 0) 1)
                      0)))))
          (ugo (+ k 1) (+ off 8) (+ up 16) (| chg hit-chg)))))))
(apart (observe-entry n at hits)
  (let (pn (prof n) params (fn-params (fn n)))
    (if (not hits) (do (store1 pn CHANGED 0) (store1 pn QUIET 0) (store1 pn POLY-ARGS 0)))
    (rec go (i 1 p (+ pn 16) chg 0)
      (if (>= i params) (| chg (observe-caught n (loadv at 0) hits))
        (let (v (loadv (+ at (* 8 i)) 0)
              obj (object-word? v)
              flt (if obj 0 (float? v))
              s30 (if (or obj flt) 0 (small-30? v LO-30))
              k (if (js-nullish? v) 0 obj (load1 v 0) flt (of-form num-val) 0)
              lay (if (= k K-TABLE) (| (if (own? (layout-of v)) 0 (layout-word v)) (= (meta-of v) 0))
                    (= k K-FN) (let (id (load4 v 8)) (if (or (< id (load8 FIRST-LUA 0)) (and (!= id n) (<= (fn-count (fn id)) 40))) id 0)) 0)
              l (if (js-nullish? v) (int v) obj 1 flt LOWEST s30 (if (>= (int48 v) 0) LO-U30 LO-30) (tag (int v)))
              h (if (js-nullish? v) (int v) obj LAST-OBJECT flt HIGHEST s30 HI-30 (| l BELOW-TAG))
              ol (load8 p 0) oh (load8 p 8) ok (load8 p 16) olay (load8 p 24)
              keep-nil (and hits (js-nullish? v) (> ok 0) (!= ok (of-form num-val)))
              from-nil (and hits (= ol oh) (js-nullish? (val ol)) (> k 0) (!= k (of-form num-val)))
              nl (if hits (min ol l) l)
              nh (if hits (max oh h) h)
              nk (if keep-nil ok (or (not hits) from-nil (= ok k)) k 0)
              nlay (if keep-nil olay (or (not hits) from-nil) lay (= k K-TABLE) (| (if (= (& olay -2) (& lay -2)) (& olay -2) 0) (& olay lay 1)) (= olay lay) lay 0)
              diff (and hits (or (!= nl ol) (!= nh oh) (!= nk ok) (!= nlay olay)))
              bit (<< 1 i)
              poly (load1 pn POLY-ARGS))
          (if (and diff (& poly bit) (!= nk K-TABLE) (!= nk K-FN))
            (widen-argument p)
            (do (store8 p 0 nl) (store8 p 8 nh) (store8 p 16 nk) (store8 p 24 nlay)))
          (if diff (store1 pn POLY-ARGS (| poly bit)))
          (go (+ i 1) (+ p 32) (| chg diff)))))))
;; Only a guarded call can narrow the parameters after the static program.
(closed (observed-facts n)
  (let (p (fn-params (fn n)))
    (if (> p 0)
      (do (store8 (+ GIVEN-RANGE 16) 0 1)
          (store8 (+ GIVEN-RANGE 16) 8 LAST-OBJECT)
          (store8 (+ GIVEN 8) 0 (| (closure-kind n) (<< n 8)))))
    (rec go (i 1)
      (if (< i p)
        (let (pp (param-prof n i) k (load8 pp 16) lay (load8 pp 24))
          (copy8 (+ GIVEN-RANGE (<< (+ i 1) 4)) pp 2)
          (store8 (+ GIVEN (<< (+ i 1) 3)) 0 (if (and (= k K-FN) (!= lay 0)) (| K-FN (<< lay 8)) k))
          (store8 (+ GIVEN-LAYOUT (<< (+ i 1) 3)) 0 (if (= k K-TABLE) lay 0))
          (if (= k K-FN) (program-sited lay))
          (go (+ i 1)))))))
(def (in-range (v val) lo hi k lay)
  (if (and (= k 0) (= lo LOWEST) (= hi HIGHEST)) 1
    (and (> k 0) (!= k (of-form num-val)) (or (and (= lo 0) (= v 0)) (and (= hi BELOW-TAG) (= v JS-NULL)))) 1
    (= k (of-form num-val)) (float? v)
    (and (= lo AT-HAND) (= hi -1)) (small? v)
    (and (or (= lo LO-30) (= lo LO-U30)) (= hi HI-30)) (small-30? v lo)
    (and (= k K-TABLE) (!= lay 0)) (matches-table? v (& lay 1) (& lay -2))
    (and (= k K-FN) (!= lay 0)) (matches-function? v lay)
    (> k 0) (and (object-word? v) (= (load1 v 0) k))
    (and (= lo 1) (= hi LAST-OBJECT)) (object-word? v)
    (= lo hi) (= (int v) lo)
    (and (= lo (tag lo)) (= hi (| lo BELOW-TAG))) (= (>> (int v) TAG) (>> lo TAG))
    (and (<= lo (int v)) (<= (int v) hi))))
(def (in-upvalue (w val) off kind v)
  (if (= kind 0) 1
    (= kind 1) (= (load8 w off) v)
    (= kind K-TABLE) (matches-table? (loadv w off) (& v 1) (& v -2))
    (= kind K-VALS) (let (u (loadv w off)) (and (object-word? u) (= (load1 u 0) K-VALS) (matches-table? (loadv u 8) (& v 1) (& v -2))))
    (matches-function? (loadv w off) v)))
(closed (all-wide? n)
  (and
    (rec go (i 1)
      (or (>= i (fn-params (fn n)))
        (let (pp (param-prof n i))
          (and (= (load8 pp 0) LOWEST) (= (load8 pp 8) HIGHEST) (= (load8 pp 16) 0) (= (load8 pp 24) 0) (go (+ i 1))))))
    (rec ugo (k 0)
      (or (= k 4) (and (= (load8 (upvals n k) 0) 0) (ugo (+ k 1)))))))
(closed (guard-spec n id)
  (let (s (let (old (load8 GUARD-SPEC 0)) (if old old (let (p (take 280)) (store8 GUARD-SPEC 0 p) p))))
    (store8 s 0 n)
    (store8 s 8 (fn-params (fn n)))
    (copy8 (+ s 16) (+ (prof n) 16) 32)
    (store8 s 272 id)
    s))
;; What the function doesn't take is nobody's: it isn't kept.
(def (guard-call spec (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (n (load8 spec 0) p (load8 spec 8))
    (if (and (or (< p 2) (in-range x (load8 spec 16) (load8 spec 24) (load8 spec 32) (load8 spec 40)))
             (or (< p 3) (in-range y (load8 spec 48) (load8 spec 56) (load8 spec 64) (load8 spec 72)))
             (or (< p 4) (in-range z (load8 spec 80) (load8 spec 88) (load8 spec 96) (load8 spec 104)))
             (or (< p 5) (in-range a (load8 spec 112) (load8 spec 120) (load8 spec 128) (load8 spec 136)))
             (or (< p 6) (in-range b (load8 spec 144) (load8 spec 152) (load8 spec 160) (load8 spec 168)))
             (or (< p 7) (in-range c (load8 spec 176) (load8 spec 184) (load8 spec 192) (load8 spec 200)))
             (in-upvalue w 16 (load8 spec 208) (load8 spec 216))
             (in-upvalue w 24 (load8 spec 224) (load8 spec 232))
             (in-upvalue w 32 (load8 spec 240) (load8 spec 248))
             (in-upvalue w 40 (load8 spec 256) (load8 spec 264)))
      (val (call (load8 spec 272) w x y z a b c))
      (guard-missed n w (if (< p 2) (val 0) x) (if (< p 3) (val 0) y) (if (< p 4) (val 0) z) (if (< p 5) (val 0) a) (if (< p 6) (val 0) b) (if (< p 7) (val 0) c)))))
(rare (guard-missed n (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (at (frame 7))
    (store8 at 0 w) (store8 at 8 x) (store8 at 16 y) (store8 at 24 z)
    (store8 at 32 a) (store8 at 40 b) (store8 at 48 c)
    (guard-miss n at)
    (walked-with w x y z a b c (fn n))))
;; Keep an alias slot for the compiled body and front it with a specialized guard until widened.
(closed (published n code)
  (let (old (alias-of n) id (if old old (function)) a (fn id))
    (store2 a FN-ARITY (fn-params (fn n)))
    (store8 a 24 code)
    (store4 (prof n) 8 id)
    (if (all-wide? n) code (compile-guard n id))))
;; A row names a function in 16 bits. In a program with more of them the last ones stay with the interpreter, and so does all that isn't compiled yet.
(def MOST-LOADED 61440)     ; behind them stands what is made while code is
(def (room-for-code?) (< (made) MOST-LOADED))
;; A function's score is its entries and the loop rounds done between them.
;; Only one whose score says that it will pay for its compiling is looked at.
(def (scored! n more) (let (p (prof n) score (+ (load4 p 4) more)) (do (store4 p 4 score) score)))
;; A leave from a loop costs all its rounds in the interpreter, so there few are waited for.
(def (worn-out? p) (let (n (- (load1 p 0) 1)) (do (store1 p 0 n) (= n 0))))
(def (widen-argument pp) (do (store8 pp 0 LOWEST) (store8 pp 8 HIGHEST) (store8 pp 16 0) (store8 pp 24 0)))
;; May N be compiled once more? Each time that its code didn't serve counts as work (2 calls for a guard, 8 for a leave), and is waited for until that is as much as the last time cost.
(def (affords? n more) (and (room-for-code?) (>= (scored! n more) (load4 (prof n) PAID-AT))))
(def (paid-with p visits) (store4 p PAID-AT (+ (load4 p 4) (* visits (if JS ROUNDS-PER-VISIT 1)))))
;; A failing call is interpreted. Only change assumptions when replacing
;; the code. Each replacement drops at least one guard permanently.
(closed (guard-miss n at)
  (let (p (prof n))
    (if (affords? n 2)
      (let (settled (> (load8 p COST-SO-FAR) SETTLE-AT) twice (>= (newest n) 2))
        (rec go (i 1)
          (if (< i (fn-params (fn n)))
            (let (pp (param-prof n i) v (loadv (+ at (* 8 i)) 0)
                  lo (load8 pp 0) hi (load8 pp 8) k (load8 pp 16) lay (load8 pp 24))
              (if (and settled (!= k K-TABLE) (!= k K-FN)) (widen-argument pp)
                (in-range v lo hi k lay) 0
                (or settled twice) (widen-argument pp)
                (and (js-nullish? v) (>= lo 0) (<= hi BELOW-TAG) (> k 0) (!= k (of-form num-val))) (do (store8 pp 0 (min lo (int v))) (store8 pp 8 (max hi (int v))))
                (and (= k K-TABLE) (!= lay 0) (object-word? v) (= (load1 v 0) K-TABLE))
                  (let (l (& lay -2)) (store8 pp 24 (| (if (and l (= (load8 v 8) l)) l 0) (if (and (& lay 1) (= (load8 v 24) 0)) 1 0))))
                (and (= k K-FN) (!= lay 0) (object-word? v) (= (load1 v 0) K-FN)) (store8 pp 24 0)
                (and (> k 0) (object-word? v)) (do (store8 pp 16 0) (store8 pp 24 0))
                (and (= lo LO-U30) (= hi HI-30) (small-30? v LO-30)) (store8 pp 0 LO-30)
                (and (small? v) (>= lo AT-HAND) (<= hi -1)) (do (store8 pp 0 AT-HAND) (store8 pp 8 -1))
                (widen-argument pp))
              (go (+ i 1)))))
        (rec ugo (k 0)
          (if (< k 4)
            (let (up (upvals n k) uk (load8 up 0) uv (load8 up 8))
              (if (and uk (not (in-upvalue (loadv at 0) (+ 16 (<< k 3)) uk uv))) (store8 up 0 0))
              (ugo (+ k 1)))))
        ;; A guard that misses with all in range is older than what is known: compiling a running loop learns too. So the code is made again in any case.
        (compile-live n at)))))

;; What classes hold has changed: code that counts on it isn't entered any more, and is made again soon. Where it still runs it leaves.
(rare (compiled? n) (and (alias-of n) (!= (fn-code (fn n)) (code-of lua-enter)) (!= (fn-code (fn n)) (code-of lua-walk))))
(def (few-entry n) (code-of (+ FEW-GIVEN (fn-params (fn n)))))
;; Of versions (lua/facts.qc, lua/compiler.qc):
;; One version per function number. Original and next number (zero for self and none),
;; deciding parameters (128 + mask when known), recursion, numeric version,
;; then the key that selected the version (objects, a number or a call site).
(room VERSIONS (* 16 NONE))
(def (version-info n) (+ VERSIONS (<< n 4)))
(def DECIDED-BY 4) (def CALLS-ITSELF 5) (def BY-NUMBER 6) (def VERSION-KEY 8)
(def (next-version n) (+ (version-info n) 2))
;; Find the matching link or the first empty link. At the limit only an existing key can match.
(def (version-slot n key limit)
  (rec go (p (next-version n) count (if (in-parts? (fn n)) limit 0))
    (let (m (load2 p 0))
      (if (not m) (if (< count limit) p) (= (load8 (version-info m) VERSION-KEY) key) p
        (go (next-version m) (+ count 1))))))
(def (link-version p n m key)
  (if (not JS) (stays-known n)) (store4 (version-info m) 0 n) (store8 (version-info m) VERSION-KEY key) (store2 p 0 m) m)
(def (origin n) (let (o (load2 (version-info n) 0)) (if o o n)))
;; Those that this program has got while it runs aren't entered any more.
(apart (versions-left n)
  (let (o (load2 (version-info n) 0) code (fn-code (fn n)))
    (if (and o code) (do (sent-on code (few-entry o)) (store8 (fn n) 24 0)))
    (store4 (version-info n) 0 0)))
(closed (retired)
  (store8 OSR-KEPT 0 0)
  (rec go (n (load8 FIRST-LUA 0))
    (if (< n (min (made) NONE)) (do (versions-left n) (if (compiled? n) (let (door (fn-code (fn n)) body (fn-code (fn (alias-of n)))) (do (sent-on body (few-entry n)) (if (!= door body) (sent-on door (code-of lua-enter))) (store8 (fn n) 24 (code-of lua-enter)) (store1 (prof n) 0 2)))) (go (+ n 1))))))
;; One sample per 64 entries. Rotate the phase every two samples so a
;; periodic caller presents all 64 phases equally. Loop scores jump by the
;; work done between calls, so there each 64 that are passed give a sample.
(def WATCH-BITS 6)
(def (watch? before score loop)
  (if loop (!= (>> before WATCH-BITS) (>> score WATCH-BITS)) (= (& (+ score (>> score (+ WATCH-BITS 1))) (- (<< 1 WATCH-BITS) 1)) 0)))
;; Loop code and its enclosing function draw on the same observed work.
(def (unspent p) (if (not (room-for-code?)) -1 (- (* WALKED-PER-ROUND (load4 p 4)) (load8 p COST-SO-FAR))))
;; How many entries or rounds pay for one row that mix walks. That takes about 200 ns in JavaScript, whose operations open into more, and a round gains some 30.
;; The code of a small one is hardly faster than its steps there, so it has to run twice as long.
(def ROUNDS-PER-VISIT 12) (def JS-WORTH 8000)   ; as WORTH (qx/blocks.qc): less made EarleyBoyer and RayTrace, which end soon, slower
;; How many rows does a call go through? Of what stands in an `if`, half. OPEN has a bit for each row that is still open: 1 for an `if`.
(def (rows-passed f)
  (rec go (i 0 each 1024 open 0 n 0)
    (if (>= i (fn-count f)) (>> n 10)
      (let (r (row-at (fn-rows f) i) op (row-op r) next (+ i (row-width r)) n (+ n each))
        (if (= op O-IF) (go next (>> each 1) (+ (<< open 1) 1) n)
          (= op O-LOOP) (go next each (<< open 1) n)
          (= op O-END) (go next (<< each (& open 1)) (>> open 1) n)
          (go next each open n))))))
;; A call gains by each row that it goes through: one that leaves out few of them pays as soon as a small one. A loop's rounds are scored like calls, but go through less.
(def (cost-of f)
  (let (cost (entry-cost (fn-count f)))
    (if (or (<= cost WORTH) (& (load4 f 32) HAS-LOOP)) cost
      (let (p (+ (prof (number-of-fn f)) COST-KEPT) kept (load8 p 0))
        (if kept kept (let (cost (min cost (/ (* WORTH (fn-count f)) (max 1 (rows-passed f))))) (do (store8 p 0 cost) cost)))))))   ; asked for at every look, and its rows stay
(def (price-of f) (let (cost (cost-of f)) (if JS (* ROUNDS-PER-VISIT (max JS-WORTH cost)) cost)))
;; Price and score are rounds; unspent is visits, so convert the full price with WALKED-PER-ROUND.
(def (pending-price p f) (<< (price-of f) (min (load1 p CHANGED) 2)))
(def (pays-now? n)
  (let (p (prof n))
    (> (unspent p) (* WALKED-PER-ROUND (pending-price p (fn n))))))
;; Between two looks at a function nothing is decided: so many of its calls are scored at once and then only counted, down to 0.
;; They stand above the address of its steps, where its entries stood until those were planned: who walks it has read that.
(def (uncounted-of f) (let (w (step-word f)) (if (& w 1) 0 (>>> w 48))))
(def (uncounted! f calls) (let (w (step-word f)) (if (& w 1) 0 (store8 (- (fn-rows f) 8) 0 (| (<< calls 48) (& w (- ONE-ENTRY 1)))))))
(closed (uncounted? n)
  (let (f (fn n) p (prof n) score (load4 p 4) steps (step-word f))
    (if (or (not steps) (& steps 1) (not (indexed-function? n))) 0
      (uncounted-of f) 1
        (let (stable (and (>= (load1 p 0) 3) (>= (load1 p QUIET) 2))
              look (if stable 255 (- (- (<< 1 WATCH-BITS) 2) (& (+ score (>> score (+ WATCH-BITS 1))) (- (<< 1 WATCH-BITS) 1))))
              pays (- (pending-price p f) score)
              calls (if (<= (unspent p) 0) look (min look pays)))
          (if (> calls 1) (do (scored! n calls) (uncounted! f calls) 1) 0)))))
(rare (counting-ends n (f val)) (do (uncounted! (fn n) 0) (notes-of f)))
;; One call more: is it among those that are only counted?
(def (only-counts? f) (let (w (step-word f)) (if (>= w (* 2 ONE-ENTRY)) (do (store8 (- (fn-rows f) 8) 0 (- w ONE-ENTRY)) 1) 0)))
;; A call that was noted counts here. One by the door noted nothing, so it has none to tell.
(rare (count-ended n at)
  (if (indexed-function? n) (do (counted-done n at) (if (and (walked-yet? n) (not (uncounted? n))) (counting-ends n (loadv at 0))))))
(def (call-counted f at) (if (not (only-counts? f)) (count-ended (number-of-fn f) at)))
(def (walked-yet? n) (= (fn-code (fn n)) (code-of lua-enter)))
(rare (counted-done n at)
  (let (p (prof n) f (fn n) loop (& (load4 f 32) HAS-LOOP) before (load4 p 4)
        score (if loop
                (let (now (+ (load8 FUEL 0) LOOP-FUEL) last (load2 p 2))
                  (do (store2 p 2 now) (scored! n (+ 1 (max 0 (- now last))))))
                (scored! n 1)))
    (uncounted! f 0)
    (if (or (watch? before score loop) (pays-now? n)) (hot-at n at))))
(rare (only-counted? (f val))
  (let (n (number-of f))
    (and (load8 COUNTS 0) (walked-yet? n) (uncounted? n)
         (do (uncounted! (fn n) (- (uncounted-of (fn n)) 1)) 1))))
;; Code that is made before that of a function which it calls goes there by the door, for good. So it waits for one that is at least half as far, though
;; no longer than its own work doubles: the interpreter's notes say whom its calls lead to.
(apart (waits-for-callee? n)
  (let (f (fn n) score (load4 (prof n) 4))
    (and (< score (* 2 (price-of f)))
      (rec go (i 0)
        (and (< i (fn-count f))
          (let (r (row-at (fn-rows f) i) op (if (= (row-op r) O-CALL) (row-a r) (row-op r)))
            (or (and (remembers? op) (soon-made? (site-notes (row-at (steps-of f) i)) n)) (go (+ i (row-width r))))))))))
(def (soon-made? p n)
  (let (g (load8 p 8) m (if g (number-of-fn g) (load8 p 16))) (and (>= m (load8 FIRST-LUA 0)) (< m (min (made) NONE)) (!= m n) (not (compiled? m)) (> (* 2 (load4 (prof m) 4)) (price-of (fn m))))))
(apart (hot-at n at)
  (let (p (prof n) hits (load1 p 0) f (loadv at 0)
        chg (observe-entry n at hits)
        quiet (if (or (not hits) chg) 0 (min (+ (load1 p QUIET) 1) 255)))
    (if chg (store1 p CHANGED (min (+ (load1 p CHANGED) 1) 255)))
    (store1 p QUIET quiet)
    (store1 p 0 (min (+ hits 1) 255))
    (if (and (>= hits 3) (>= quiet 2) (pays-now? n) (not (waits-for-callee? n)))
      (if (& (step-word (fn n)) 1)
        (steps-made (fn n) 0 (steps-of (fn n)))
        (do (counting-ends n f) (compile-live n at))))))
(apart (hot n (f val) (a val) (b val) (c val) (d val) (e val) (g val))
  (let (at (frame 7))
    (store8 at 0 f) (store8 at 8 a) (store8 at 16 b) (store8 at 24 c)
    (store8 at 32 d) (store8 at 40 e) (store8 at 48 g)
    (counted-done n at)
    (if (walked-yet? n) (uncounted? n))
    0))
