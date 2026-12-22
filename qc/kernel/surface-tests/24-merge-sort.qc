; => ((1 2 3 4 5 7 8 9) 39 8 1 9 1 9)
; Merge sort over a list, with the list helpers it needs. (An insertion sort, inserting into the sorted
; list in every pass, is quadratic and qx refuses it: append-in-loop.)
(define (merge xs ys)
  (cond ((%null? xs) ys)
        ((%null? ys) xs)
        ((<= (%car xs) (%car ys)) (%cons (%car xs) (merge (%cdr xs) ys)))
        (else (%cons (%car ys) (merge xs (%cdr ys))))))

(define (split xs as bs)
  (if (%null? xs) (list as bs) (split (%cdr xs) bs (%cons (%car xs) as))))

(define (merge-sort xs)
  (if (if (%null? xs) 1 (%null? (%cdr xs))) xs
      (let ((halves (split xs (quote ()) (quote ()))))
        (merge (merge-sort (%car halves)) (merge-sort (%car (%cdr halves)))))))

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
(define sorted (merge-sort data))
(list sorted (sum sorted) (length sorted) (sorted? sorted) (%car (reverse sorted))
      (member? 7 sorted) (max-of data))
