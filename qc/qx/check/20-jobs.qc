; ---- jobs ----
(define (limit) 60000)
(define (qx) (%car (%sys-args)))
; Tier bin runs the quench binary that `qx build` made at the run's start (BIN), as a user would.
(define (BIN) (%symcat (dir-of (qx)) (quote qx-check-quench)))
; The directory part of a path, with its final slash.
(define (dir-of p)
  (let cut ((r (rev-onto (bytes p) (quote ()))))
    (if (%null? r) "" (if (= (%car r) 47) (tfrom (rev-onto r (quote ()))) (cut (%cdr r))))))
(define (job tier kind file args)
  (if (%eq? tier (quote bin)) (app (list (BIN) file) args) (app (list (qx) (quote job) tier kind file) args)))
(define (outcome r)
  (let ((status (num-nth r 0)))
    (if (= status 0) (num-nth r 2)
        (if (= status -1) (%symcat (quote timeout-after-ms-) (itos (num-nth r 1)))
            ; a job that stops with nothing on stderr (a fault in machine code) said why on stdout
            (if (%null? (bytes (num-nth r 3))) (num-nth r 2) (%symcat (quote error:) (tfrom (line (bytes (num-nth r 3))))))))))
; The jobs' results: (status ms stdout stderr) each, in job order.
(define (run-all js) (map (fn (i) (map (fn (f) (%sys-result i f)) (quote (0 1 2 3 4)))) (range 0 (%sys-run js (limit)))))
(define (run-jobs js) (map outcome (run-all js)))
(define (TMP) (quote /tmp/qx-check-))
(define (tmp name) (cat (list (TMP) name (quote .kq))))
; The value of KQ datum t on tier, through a temp file.
(define (run-term tier name t)
  (let ((f (tmp name))) (%sys-write f (%sys-show t)) (job tier (quote kq) f (quote ()))))

; ---- selection ----
(define (WORDS) (%cdr (%sys-args)))
(define (picked? corpus tier) (if (%null? (WORDS)) #t (if (mem? corpus (WORDS)) #t (mem? tier (WORDS)))))

; ---- cells: one per corpus and tier ----
; A cell: (corpus tier ((file want job) ...)); a random program's want is its bc job's outcome.
(define (cells-of row)
  (let ((fs (files row)) (name (num-nth row 0)) (kind (num-nth row 2)) (args (num-nth row 6)))
    (let ((cases (map (fn (f) (list f (want-of row f))) fs)))
      (keep (fn (c) (picked? name (num-nth c 1)))
            (map (fn (tier) (list name tier (map (fn (c) (list (%car c) (num-nth c 1) (job-in row tier kind (%car c) args))) cases)))
                 (app (num-nth row 5) (if (%eq? (num-nth row 4) (quote bc)) (quote (oracle)) (quote ()))))))))
(define (job-in row tier kind f args)
  (if (if (< 7 (len row)) (%eq? (num-nth row 7) (quote in-dir)) #f)
      (%cons (num-nth row 1) (job tier kind (tfrom (drop-n (bytes f) (len (bytes (num-nth row 1))))) args))
      (job tier kind f args)))
(define (oracle-tier c) (if (%eq? (num-nth c 1) (quote oracle)) (list (num-nth c 0) (num-nth c 1) (map (fn (k) (list (num-nth k 0) (num-nth k 1) (app (take (num-nth k 2) 2) (%cons (quote bc) (drop-n (num-nth k 2) 3))))) (num-nth c 2))) c))
(define (CELLS) (map oracle-tier (append-all (map cells-of (CORPORA)))))
(define (append-all xss) (if (%null? xss) (quote ()) (app (%car xss) (append-all (%cdr xss)))))
