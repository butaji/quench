; => 12
(define i 0)
(define n 0)
(while (< i 3)
  (set! i (+ i 1))
  (let ((j 0))
    (while (< j 4)
      (set! j (+ j 1))
      (set! n (+ n 1)))))
n
