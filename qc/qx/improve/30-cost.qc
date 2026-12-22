; ---- cost and results: every candidate's programs run at once, in two passes ----
; Pass 1 expands each program to its KQ term (`qx job term surface`, after the slow.qc rules); pass 2 runs
; the term under `qx prof` (`job bc kq`), one kernel run, so the cost is exact and the same on every run:
; the kernel instructions of the program, per function. A result is (OUT TOTAL COSTS), OUT the outcome,
; TOTAL the instructions, COSTS a table function -> instructions; or #f when a pass failed.
(define (qx) (%car (%sys-args)))
(define (JOB-LIMIT-MS) 30000)
(define (TMP) (quote /tmp/qx-improve-))
(define (tmp i ext) (cat (list (TMP) (itos i) ext)))
(define (run-jobs js) (let ((n (%sys-run js (JOB-LIMIT-MS)))) (map (fn (i) (list (%sys-result i 0) (%sys-result i 2) (%sys-result i 3))) (range 0 n))))
; texts: program texts; their results in order
(define (measure texts)
  (let ((n (len texts)))
    (begin
      (each (fn (i) (%sys-write (tmp i (quote .qc)) (nth texts i))) (range 0 n))
      (let ((terms (run-jobs (map (fn (i) (list (qx) "job" "term" "surface" (tmp i (quote .qc)))) (range 0 n)))))
        (begin
          (each (fn (i) (%sys-write (tmp i (quote .kq)) (let ((r (nth terms i))) (if (= (%car r) 0) (nth r 1) (quote "(quote expand-failed)"))))) (range 0 n))
          (map result (run-jobs (map (fn (i) (list (qx) "prof" "job" "bc" "kq" (tmp i (quote .kq)))) (range 0 n)))))))))
(define (result r)
  (if (= (%car r) 0)
      (let ((ws (after-total (%sys-parse (nth r 2)))))
        (if (%null? ws) #f (list (nth r 1) (nth ws 1) (costs (drop-n ws (PROF-HEADER-WORDS))))))
      #f))
; prof's stderr: "total N instructions in M functions", then rows of 6 words
; (INSTRUCTIONS ENTRIES entries PER per FUNCTION)
(define (PROF-HEADER-WORDS) 6)
(define (PROF-ROW-WORDS) 6)
(define (after-total ws) (cond ((%null? ws) ws) ((%eq? (%car ws) (quote total)) ws) (else (after-total (%cdr ws)))))
(define (costs ws)
  (let ((t (tbl-new 0)))
    (let go ((ws ws))
      (if (if (pair? ws) (pair? (drop-n ws (- (PROF-ROW-WORDS) 1))) #f)
          (let ((name (nth ws (- (PROF-ROW-WORDS) 1))))
            (begin (tbl-put! t name (+ (%car ws) (tbl-get t name 0))) (go (drop-n ws (PROF-ROW-WORDS)))))
          t))))
; the results of one subject's programs summed: (OUTS TOTAL COSTS), #f if any failed
(define (sum-results rs)
  (if (has? (fn (r) (%eq? r #f)) rs) #f
      (let ((t (tbl-new 0)))
        (begin (each (fn (r) (each (fn (k) (tbl-put! t k (+ (tbl-get (nth r 2) k 0) (tbl-get t k 0)))) (tbl-keys (nth r 2)))) rs)
               (list (map (fn (r) (%car r)) rs) (sum (map (fn (r) (nth r 1)) rs)) t)))))
(define (has? f xs) (if (%null? xs) #f (if (f (%car xs)) #t (has? f (%cdr xs)))))
