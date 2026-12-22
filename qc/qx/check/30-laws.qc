; ---- laws: the kernel's own properties, as data over runs ----
(define (parse-one f) (%car (%sys-parse (%sys-read f))))
(define (EVAL) (parse-one (quote qc/kernel/eval.qc)))
(define (POWER) (quote (let ((power (fn (x n) (if (%eq n 0) 1 (%mul x (power x (%sub n 1))))))) (power x n))))
(define (FACT) (quote (let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fn (x) (fact x)))))
(define (EVALUATOR-NAMES) (quote (ev ev-list ev-let ev-shift apply-args make-fn init-all lookup extend ops op-row len fill-at index-of names-of fail)))
(define (mix-call mix p d) (list (quote let) (list (list (quote mix) mix)) (list (quote mix) (list (quote quote) p) (list (quote quote) d))))

; The calls and ifs of a residual term (quote data skipped; let binders are names).
(define (faults v)
  (if (%eq? (%kind v) (quote list))
      (let ((h (%car v)))
        (if (%eq? h (quote quote)) (quote ())
            (if (%eq? h (quote let)) (append (append-all (map (fn (b) (faults (nth b 1))) (nth v 1))) (append-all (map faults (%cdr (%cdr v)))))
                (if (%eq? h (quote fn)) (append-all (map faults (%cdr (%cdr v))))
                    (if (%eq? h (quote if)) (%cons (quote if) (append-all (map faults (%cdr v))))
                        (if (%eq? (%kind h) (quote sym))
                            (if (if (= (%symbyte h 0) 37) #t (mem? h (quote (reset shift))))
                                (append-all (map faults (%cdr v)))
                                (%cons h (append-all (map faults (%cdr v)))))
                            (append-all (map faults v))))))))
      (quote ())))
(define (syms v) (if (%eq? (%kind v) (quote list)) (append-all (map syms v)) (if (%eq? (%kind v) (quote sym)) (list v) (quote ()))))
(define (base s) (text (let cut ((bs (bytes s))) (if (%null? bs) bs (if (= (%car bs) 37) (quote ()) (%cons (%car bs) (cut (%cdr bs))))))))
(define (has-quote-fn? v) (if (%eq? (%kind v) (quote list)) (if (if (%eq? (%car v) (quote quote)) (if (%null? (%cdr v)) #f (%eq? (nth v 1) (quote fn))) #f) #t (has? has-quote-fn? v)) #f))
(define (has? f xs) (if (%null? xs) #f (if (f (%car xs)) #t (has? f (%cdr xs)))))
(define (size v) (len (bytes (%sys-show v))))

;; The kernel's line cap covers the seed and the language-neutral core: every src/kernel/*.rs and the
;; qc/kernel/*.qc files that are not a language's (js*, lua*, lang.qc) or a corpus generator (gen.qc);
;; the grammars are in qc/kernel/syntax/.
(define (count-lines dir ext ok?) (sum (map (fn (f) (lines (bytes (%sys-read (%symcat dir f))))) (keep (fn (f) (if (suffix? ext f) (ok? f) #f)) (%sys-list dir)))))
(define (core? f)
  (let ((bs (bytes f)))
    (if (prefix? (bytes (quote js)) bs) #f (if (prefix? (bytes (quote lua)) bs) #f
      (case f ((lang.qc gen.qc) #f) (else #t))))))
(define (loc-cap) 3500)

;; The files (spec.qc, or it and bta.qc: the mix) as one surface file whose value is tail.
(define (offline-file name files tail)
  (let ((f (tmp name)))
    (begin (%sys-write f (cat (append (map (fn (g) (%symcat (%sys-read g) (text (quote (10))))) files) (list tail)))) f)))
; the mix: its specializer (spec.qc, clean.qc) and the binding-time analysis that drives it (facts.qc, bta.qc);
; the shared list words (words.qc) come first
(define (SPECIALIZER) (quote (qc/kernel/words.qc qc/kernel/spec.qc qc/kernel/clean.qc qc/kernel/rules.qc)))
(define (OFFLINE) (append (SPECIALIZER) (quote (qc/kernel/facts.qc qc/kernel/bta.qc))))
; atoms in v; a list's spine is walked in a loop (a residual is a long list), only nesting recurses
(define (leaves v) (if (%eq? (%kind v) (quote list)) (leaves-of v 0) 1))
(define (leaves-of xs n) (if (%null? xs) n (if (%eq? (%kind xs) (quote list)) (leaves-of (%cdr xs) (+ n (leaves (%car xs)))) (+ n 1))))
(define (count x xs) (len (keep (fn (y) (%eq? x y)) xs)))
(define (EVAL-ON-PROG) (list (quote let) (list (list (quote run) (EVAL))) (quote ((run prog) x))))
(define (p1-verdict p1 v5 v10)
  (let ((ss (syms p1)))
    (if (has? (fn (o) (case o ((%alloc %load %store %kind mix-error) #t) (else #f))) ss) (%symcat (quote frame-or-kind:) (shorten (%sys-show p1)))
        (if (has-quote-fn? p1) (%symcat (quote quote-fn:) (shorten (%sys-show p1)))
            (if (has? (fn (s) (mem? (base s) (EVALUATOR-NAMES))) ss) (%symcat (quote evaluator-names:) (shorten (%sys-show p1)))
            (if (if (= (count (quote fn) ss) 1) #f #t) (%symcat (quote not-one-fn:) (shorten (%sys-show p1)))
                (if (< (leaves (FACT)) (leaves p1)) (cat (list (quote leaves:) (itos (leaves p1)) (quote >) (itos (leaves (FACT))) (sp) (shorten (%sys-show p1))))
                    (if (if (%eq? v5 (itos 120)) (%eq? v10 (itos 3628800)) #f) #t (cat (list (quote values:) v5 (quote /) v10))))))))))
; The mix's laws: power and P1 (Jones-optimal: fact itself, no larger), P2 (the compiler
; mix(spec, ann(eval)) made by mix on its own specializer compiles fact to P1, byte for byte) and P3
; (the cogen mix(spec, ann(spec)) makes that compiler from ann(eval), byte for byte). Order: P1 and P2
; with each round of residual functions specialized in reverse order are the same, byte for byte
; (each unit is a function of its memo key alone, so units can run in parallel).
; a job's printed value read back as data (a symbol printed as "nil" stays that symbol)
(define (read-data o) (nth (%car (%sys-parse (cat (list (%symbytes (quote (40 113 117 111 116 101 32))) o (%symbytes (quote (41))))))) 1))
(define (parsed outs) (map (fn (o) (%car (%sys-parse o))) outs))
(define (bta-call bta term division) (list (quote let) (list (list (quote bta) bta)) (list (quote bta) (list (quote quote) term) (list (quote quote) division))))
(define (with-svals svals term) (list (quote let) (list (list (quote svals) (list (quote quote) svals))) term))
(define (same-or what got want) (if (%eq? got want) #t (cat (list what (shorten got) (sp) (quote want:) (shorten want)))))
(define (mix-laws)
  (let ((t1 (parsed (run-jobs (map (fn (r) (job (quote term) (quote surface) (offline-file (%car r) (nth r 1) (nth r 2)) (quote ())))
                           (list (list (quote off-mix) (OFFLINE) (quote mix)) (list (quote off-bta) (OFFLINE) (quote bta)) (list (quote off-mixr) (OFFLINE) (quote mix-reversed))
                                 (list (quote off-spec) (SPECIALIZER) (%sys-show (quote (spec ann svals))))))))))
    (let ((mix (nth t1 0)) (bta (nth t1 1)) (mixr (nth t1 2)) (spec (nth t1 3)))
      (let ((t2 (run-jobs (list (run-term (quote data) (quote off-power) (mix-call mix (POWER) (quote ((n 5)))))
                                (run-term (quote data) (quote off-p1) (mix-call mix (EVAL-ON-PROG) (list (list (quote prog) (FACT)))))
                                (run-term (quote data) (quote off-ann) (bta-call bta (EVAL-ON-PROG) (quote (prog))))
                                (run-term (quote data) (quote off-ann-spec) (bta-call bta spec (quote (ann))))
                                (run-term (quote data) (quote off-p1r) (mix-call mixr (EVAL-ON-PROG) (list (list (quote prog) (FACT)))))))))
        (let ((power (%car (%sys-parse (nth t2 0)))) (p1 (%car (%sys-parse (nth t2 1)))) (ann (read-data (nth t2 2))) (ann-spec (read-data (nth t2 3))))
          (let ((t3 (run-jobs (list (run-term (quote bc) (quote off-power-3) (list (quote let) (quote ((x 3))) power))
                                    (run-term (quote bc) (quote off-p1-5) (list (quote let) (quote ((x 5))) p1))
                                    (run-term (quote bc) (quote off-p1-10) (list (quote let) (quote ((x 10))) p1))
                                    (run-term (quote data) (quote off-p2) (mix-call mix spec (list (list (quote ann) ann))))
                                    (run-term (quote data) (quote off-p3) (mix-call mix spec (list (list (quote ann) ann-spec))))
                                    (run-term (quote data) (quote off-p2r) (mix-call mixr spec (list (list (quote ann) ann))))))))
            (let ((compiler (%car (%sys-parse (nth t3 3)))) (cogen (%car (%sys-parse (nth t3 4)))))
              (let ((t4 (run-jobs (list (run-term (quote data) (quote off-target) (with-svals (list (list (quote prog) (FACT))) compiler))
                                        (run-term (quote data) (quote off-cogen) (with-svals (list (list (quote ann) ann)) cogen))))))
                (list (list (quote mix-power)
                            (if (%null? (faults power)) (if (%eq? (nth t3 0) (itos 243)) #t (%symcat (quote power-3=) (nth t3 0)))
                                (cat (list (quote faults:) (%sys-show (faults power)) (quote in) (shorten (%sys-show power))))))
                      (list (quote mix-p1) (p1-verdict p1 (nth t3 1) (nth t3 2)))
                      (list (quote mix-p2) (same-or (quote target:) (nth t4 0) (nth t2 1)))
                      (list (quote mix-p3) (same-or (quote compiler:) (nth t4 1) (nth t3 3)))
                      (list (quote mix-order) (same-or (quote reversed:) (%symcat (nth t2 4) (nth t3 5)) (%symcat (nth t2 1) (nth t3 3)))))))))))))

; Each law: (name verdict-or-#t) after its runs. Stage 1 runs the tower and the mix term; stage 2 the
; residuals; stage 3 the residuals' values.
; The Rust in the tree, in lines: shrink-only, its limit kept in the limits file and lowered as it falls; the goal is 2,000.
(define (rust-files) (keep (fn (f) (suffix? (quote .rs) f)) (map text (split-lines (bytes (%car (run-jobs (list (list (quote find) (quote src) (quote -name) (quote *.rs))))))))))
(define (rust-lines) (sum (map (fn (f) (lines (bytes (%sys-read f)))) (rust-files))))
(define (rust-verdict n)
  (let ((lim (limit-of (quote rust-lines))))
    (if (if lim (< lim n) #f) (cat (list (itos n) (quote " > ") (itos lim) (quote " (goal 2000)")))
        (begin (if (if lim (< n lim) #t) (set-limits! (list (list (quote rust-lines) n))) 0) #t))))
(define (laws)
  (let ((loc (+ (count-lines (quote src/kernel/) (quote .rs) (fn (f) #t)) (count-lines (quote qc/kernel/) (quote .qc) core?))))
    (list (list (quote rust-lines) (rust-verdict (rust-lines)))
          (list (quote loc-cap) (if (< (loc-cap) loc) (cat (list (itos loc) (quote >) (itos (loc-cap)))) #t)))))
