; => ((1 2 3 4 5 7 8 9) 39 8 1 9 1 9)
; Insertion sort over a list, with the list helpers it needs.
(define (insert x xs)
  (cond ((%null? xs) (list x))
        ((<= x (%car xs)) (%cons x xs))
        (else (%cons (%car xs) (insert x (%cdr xs))))))

(define (insertion-sort xs)
  (let loop ((rest xs) (acc (quote ())))
    (if (%null? rest)
        acc
        (loop (%cdr rest) (insert (%car rest) acc)))))

(define (length xs)
  (let loop ((ys xs) (n 0))
    (if (%null? ys) n (loop (%cdr ys) (+ n 1)))))

(define (reverse xs)
  (let loop ((ys xs) (acc (quote ())))
    (if (%null? ys) acc (loop (%cdr ys) (%cons (%car ys) acc)))))

(define (sum xs)
  (let ((total 0))
    (let loop ((ys xs))
      (if (%null? ys)
          total
          (begin
            (set! total (+ total (%car ys)))
            (loop (%cdr ys)))))))

(define (sorted? xs)
  (cond ((%null? xs) 1)
        ((%null? (%cdr xs)) 1)
        ((> (%car xs) (%car (%cdr xs))) 0)
        (else (sorted? (%cdr xs)))))

(define (member? x xs)
  (cond ((%null? xs) 0)
        ((%eq? (%car xs) x) 1)
        (else (member? x (%cdr xs)))))

(define (max-of xs)
  (let loop ((ys (%cdr xs)) (best (%car xs)))
    (if (%null? ys)
        best
        (loop (%cdr ys) (if (> (%car ys) best) (%car ys) best)))))

(define data (list 5 2 9 1 8 3 7 4))
(define sorted (insertion-sort data))
(list sorted (sum sorted) (length sorted) (sorted? sorted) (%car (reverse sorted))
      (member? 7 sorted) (max-of data))
