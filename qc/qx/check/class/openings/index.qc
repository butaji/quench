(data (Pads bare) (InPads (words (block (times 3 int)))))
(sig third (-> (Pads) int))
(define (third p) (%load p 2))
