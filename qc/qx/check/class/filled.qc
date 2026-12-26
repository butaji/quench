(data (Slots (made slots-new)) (Slots (count int) (rest texts (seq sym))))
(define HEAD 1)
(define (slots-new n)
  (let ((b (%alloc (%add HEAD n))))
    (begin
      (%store b 0 n)
      (let fill ((i 0)) (if (%lt i n) (begin (%store b (%add HEAD i) (quote ())) (fill (%add i 1))) b)))))
(define (main n) (match (slots-new n) ((Slots c _) c)))
(main 1)
