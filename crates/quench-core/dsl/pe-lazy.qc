; The first projection, with the closures of boot memory installed on demand.
;
; A closure that lives in a boot cell (a Lua table's function) is code, not data: it is stored
; into the word heap by an install (addr index closure), and the residual program must find it
; there. Installs are lazy (startup): the residual code is scanned for the cells it reads, and
; only the installs whose cell and index it may read are specialized and stored. A read whose
; cell or index is not a literal may read any closure, so it installs them all.
; The installs go into their own block, which runs before the program's own bindings.

; ---- the first projection ---------------------------------------------------------------
(define pe-budget 1000)

; The residual of e, with the installs it needs stored before it runs. `library` is () or a
; library artifact (see `pe-library`): its residual functions and memo entries are seeded first,
; so the program's calls into the library hit the memo instead of specializing again.
(define pe-program-with (fn (e installs library skip)
  (do (pe-reset!)
      (pe-seed! library)
      (let ((blk (pe-block)) (ib (pe-block)))
        (let ((r (pe e () blk (st-start pe-budget (load pe-state 2)))))
          (let ((rr (pe-residual (item r 0) blk (item r 1))))
            (let ((main (pe-close blk (item rr 0))))
              (let ((st1 (pe-install-cached library skip ib (item rr 1))))
                (let ((st2 (pe-install-lazy installs ib main st1)))
                  (do (store! pe-state 2 (st-memo st2))
                      (cons 'do (append1 (pe-reverse (load pe-state 1)) (pe-close ib main)))))))))))))

; The library's installs are stored as they are: the library needs them all in practice, and their
; residual is already specialized. Only the installs a library does not hold are looked for lazily.
(define pe-install-cached (fn (lib skip ib st)
  (if (nil? lib) st (item (pe-map-st (fn (ins s) (pe-install ins ib s)) (if (nil? skip) (item lib 4) (pe-unnamed (item lib 4))) st) 1))))
; The installs whose closure is a named definition are in the image: the run stores none of them.
(define pe-unnamed (fn (installs) (pe-reverse (fold (fn (acc ins) (if (sym? (item ins 2)) acc (cons ins acc))) () installs))))

; The library artifact is (library counter defs memo installs facts reads), as the Rust side builds
; it from `pe-library` and the facts. Seeding restores the gensym counter (names stay unique), the
; residual defs and the reads; the memo is asserted as facts when the artifact loads. The defs of a library with register code are left out of
; the artifact the program is seeded with: the memo still names them, and the program's residual
; calls them by name.
(define pe-seed! (fn (lib)
  (if (nil? lib) ()
    (do (store! pe-state 0 (item lib 1))
        (store! pe-state 1 (item lib 2))
        (store! pe-state 6 (item lib 6))))))

; The state a library is made of after a run: counter, defs, memo, installs, reads.
(define pe-library (fn () (list (load pe-state 0) (load pe-state 1) (load pe-state 2) (load pe-state 5) (pe-reads (load pe-state 1)))))

; Stores the closure of an install into its boot cell. A closure that the library already holds
; is stored as its residual text `(fn ...)`; any other closure is specialized here. Each store is
; recorded in slot 5 for the library artifact.
(define pe-install (fn (ins blk st)
  (let ((r (pe-install-value (item ins 2) blk st)))
    (let ((text (item r 0)))
      (do (store! pe-state 5 (cons (list (item ins 0) (item ins 1) text (item r 2)) (load pe-state 5)))
          (list (pe-emit blk (list 'store! (item ins 0) (item ins 1) text) 'any) (item r 1)))))))
(define pe-residual-fn? (fn (v) (and (list? v) (eq (first v) 'fn))))
; An install's closure is a named definition: a residual `fn` becomes one (its index is stable
; in the library), a name is stored as it is, and any other closure is specialized.
; The runtime's arity of a variadic closure (`VARIADIC` in the kernel).
(define pe-variadic -1)
(define pe-arity (fn (params) (if (sym? params) pe-variadic (len params))))
(define pe-install-value (fn (v blk st)
  (let ((r (if (or (sym? v) (pe-residual-fn? v)) (list v st) (pe-lift-static v blk st))))
    (let ((text (item r 0)))
      (if (pe-residual-fn? text)
        (let ((name (pe-gensym "install")))
          (do (store! pe-state 1 (cons (list 'define name text) (load pe-state 1))) (list name (item r 1) (pe-arity (item text 1)))))
        (list text (item r 1) ()))))))

; Installs the pending closures the residual code reads, then those that the closures just
; specialized read, until none is left.
(define pe-install-lazy (fn (pending ib main st)
  (let ((now (if (nil? pending) () (pe-wanted pending (fold (fn (acc r) (cons r acc)) (pe-reads (list (load pe-state 1) (pe-close ib ()) main)) (load pe-state 6))))))
    (if (nil? now) st
      (let ((after (pe-map-st (fn (ins s) (pe-install ins ib s)) now st)))
        (pe-install-lazy (pe-left now pending) ib main (item after 1)))))))

; ---- reads of boot memory in residual code ----------------------------------------------
; Each read is (cell index), a literal int or 'any when it is not a literal.
(define pe-cell-key (fn (x) (if (int? x) x 'any)))
(define pe-reads (fn (t) (pe-reads-into t ())))
(define pe-reads-into (fn (t acc)
  (if (or (not (list? t)) (nil? t)) acc
  (let ((here (if (and (eq (len t) 3) (eq (first t) 'load))
                  (cons (list (pe-cell-key (item t 1)) (pe-cell-key (item t 2))) acc) acc)))
    (fold (fn (a x) (pe-reads-into x a)) here t)))))

(define pe-key-match? (fn (key x) (if (eq key 'any) true (eq key x))))
(define pe-read-ins? (fn (reads ins)
  (any? (fn (r) (and (pe-key-match? (item r 0) (item ins 0)) (pe-key-match? (item r 1) (item ins 1)))) reads)))
(define pe-wanted (fn (pending reads)
  (fold (fn (acc ins) (if (pe-read-ins? reads ins) (cons ins acc) acc)) () pending)))
(define pe-left (fn (now pending)
  (fold (fn (acc ins) (if (any? (fn (n) (eq n ins)) now) acc (cons ins acc))) () pending)))
