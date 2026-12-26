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
         (best (tbl-new 4096))
         (used (fn (i) (tbl-get times i 0)))
         (put!
           (fn (n i)
             (begin (tbl-put! times i (+ 1 (used i))) (if (< n (tbl-get best i 1000000)) (tbl-put! best i n) 0))))
         (z (each (fn (is) (each (fn (i) (put! (len is) i)) is)) runs))
         (score
           (fn (i)
             (let* ((b (tbl-get best i 0)) (tier (cond ((< b 155) 4096) ((< b 500) 2048) ((< b 1000) 1024) (else 0))))
               (- (* (+ (used i) tier) 1048576) b))))
         (ids (keep (fn (i) (< 0 (used i))) (range 0 (+ 1 (fold (fn (is n) (fold max-int n is)) 0 runs))))))
    (lsort ids (fn (a b) (let ((sa (score a)) (sb (score b))) (if (= sa sb) (< a b) (< sb sa)))))))
