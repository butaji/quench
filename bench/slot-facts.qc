(define (bump a i) (let ((old (%load a i))) (begin (%store a i (%add 1 old)) (%add old (%load a i)))))
(define (choose a i j flag)
  (let* ((base (%load a 0)) (v (if flag (%load a i) (%load a j)))) (%add base (%add v (%load a i)))))
(let ((a (%alloc 3)))
  (begin
    (%store a 1 10)
    (let* ((x (bump a 1)) (y (bump a 1))) (%add (%add x y) (%add (choose a 1 0 0) (choose a 1 0 1))))))
