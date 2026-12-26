(data (Pads bare) (InPads (words (block (times 3 int)))))
(sig third (-> (Pads) int))
(define (third p) (%add (%load p 1) (%load p 2)))
