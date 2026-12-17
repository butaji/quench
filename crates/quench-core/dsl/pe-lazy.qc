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

; The residual of e, with the installs it needs stored before it runs.
(define pe-program-with (fn (e installs)
  (do (pe-reset! pe-budget)
      (store! pe-active 0 ())
      (let ((blk (pe-block)) (ib (pe-block)))
        (let ((main (pe-close blk (pe-residual (pe e () blk) blk))))
          (do (pe-install-lazy installs ib main)
              (cons 'do (append1 (pe-reverse (load pe-state 1)) (pe-close ib main)))))))))

(define pe-install (fn (ins blk)
  (pe-emit blk (list 'store! (item ins 0) (item ins 1) (pe-lift-static (item ins 2) blk)) 'any)))

; Installs the pending closures the residual code reads, then those that the closures just
; specialized read, until none is left.
(define pe-install-lazy (fn (pending ib main)
  (let ((now (pe-wanted pending (pe-reads (list (load pe-state 1) (pe-close ib ()) main)))))
    (if (nil? now) ()
      (do (map (fn (ins) (pe-install ins ib)) now)
          (pe-install-lazy (pe-left now pending) ib main))))))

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
