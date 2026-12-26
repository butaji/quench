(data (Labels (made labels-new)) (Labels (head sym) (rest texts sym)))
(define (labels-new n) (-> (int) (new Labels))
  (let ((v (%alloc (%add 1 n))))
    (begin
      (%slot! v 0 "head")
      (let fill ((i 0)) (if (%lt i n) (begin (%slot! v (%add 1 i) "text") (fill (%add i 1))) v)))))
(%slot (labels-new 1) 1)
