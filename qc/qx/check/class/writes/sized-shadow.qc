(data (Vec (made make)) (Vec (rest items int)))
(define (make n) (-> (int) (new Vec))
  (let ((v (%alloc n))) (begin (let fill ((i 0)) (if (%lt i n) (begin (%store v i 7) (fill (%add i 1))) 0)) (let ((v (%alloc 0))) v))))
(%store (make 1) 0 8)
