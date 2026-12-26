(data (Vec (made make)) (Vec (rest items sym)))
(define (make n) (-> (int) (new Vec))
  (let ((v (%alloc n)))
    (if (%eq n 0)
      v
      (begin (let fill ((i 0)) (if (%lt i n) (begin (%store v i (%slice "abc" 0 2)) (fill (%add i 1))) 0)) v))))
(%store (make 2) 1 "b")
