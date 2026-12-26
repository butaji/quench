(define TRAINED-MS 60000)
(define (trained ready jobs outs) (-> ((seq sym) (seq (seq sym)) (seq sym)) (seq int))
  (begin (all-worked (list ready)) (all-worked jobs) (by-use (map fns-entered outs))))
(define (all-worked jobs) (-> ((seq (seq sym))) int) (worked jobs (ran-each jobs TRAINED-MS)))
(define (worked jobs rs) (-> ((seq (seq sym)) (seq Ran)) int)
  (each (fn (failed) failed)
    (map2
      (fn (job r)
        (if (= (status-of r) 0)
          0
          (die
            (cat
              (app (list "a program that shows what a run enters failed: ")
                (app (concat-map (fn (w) (list w " ")) job) (list (out-of r) (err-of r))))))))
      jobs rs)))
(define (fns-entered f) (-> (sym) (seq int))
  (map (fn (i) (if (int? i) i (die (%symcat "no list of functions in " f)))) (all-kids (one-in (%sys-read f)))))
(define (by-use runs) (-> ((seq (seq int))) (seq int))
  (let* ((times (tbl-new 4096))
         (used (fn (i) (tbl-get times i 0)))
         (z (each (fn (is) (each (fn (i) (tbl-put! times i (+ 1 (used i)))) is)) runs))
         (all (range 0 (+ 1 (fold (fn (is n) (fold max-int n is)) 0 runs)))))
    (concat-map (fn (c) (keep (fn (i) (= (used i) c)) all)) (rev (range 1 (+ 1 (len runs)))))))
