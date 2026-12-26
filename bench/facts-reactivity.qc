(define (propagate fx visits)
  (begin (%store visits 0 (%add (%load visits 0) 1)) (upd fx (%load fx A1) 2 (rd fx (%load fx A1) 1))))
(define (run-all-facts fx visits) (begin (drain-with fx (fn (u) (propagate fx visits))) (%load visits 0)))
(let ((fx (facts-context 4 4)) (visits (%alloc 1)))
  (begin
    (%store visits 0 0)
    (enq fx 0)
    (let ((initial (run-all-facts fx visits)))
      (begin
        (upd fx (%load fx A1) 1 DAT)
        (run-all-facts fx visits)
        (upd fx (%load fx A1) 1 DAT)
        (let* ((stable (run-all-facts fx visits)) (value (%car (%load (%load fx A1) 2))))
          (begin
            (upd fx (%load fx A1) 1 DYN)
            (run-all-facts fx visits)
            (list initial stable value (%load visits 0) (dyn? (%load (%load fx A1) 2))
              (equal? (%load (%load fx DEPS) 1) (quote (0)))
              (map (fn (input) (%cdr input)) (nth (bta (quote (%add x y)) (quote (x))) 2)))))))))
