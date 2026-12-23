(define (cat xs) (if (%null? xs) (%symbytes xs) (if (%null? (%cdr xs)) (%car xs) (cat (cat-pairs xs)))))
(define (cat-pairs xs) (if (%null? xs) xs (if (%null? (%cdr xs)) xs (%cons (%symcat (%car xs) (%car (%cdr xs))) (cat-pairs (%cdr (%cdr xs)))))))
