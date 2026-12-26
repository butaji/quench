(define (integer n) (-> (int) int) n)
(let ((x 42))
  ((fn (x y) (integer y)) (let ((name (quote inner))) name) x))
