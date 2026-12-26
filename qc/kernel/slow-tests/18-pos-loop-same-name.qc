(define (sum-list xs) (let loop ((ys xs) (acc 0)) (if (%null? ys) acc (loop (%cdr ys) (%add acc (%car ys))))))
(define (count-list xs) (let loop ((ys xs) (n 0)) (if (%null? ys) n (loop (%cdr ys) (%add n 1)))))
(%add (sum-list (quote (1 2 3))) (count-list (quote (4 5))))
