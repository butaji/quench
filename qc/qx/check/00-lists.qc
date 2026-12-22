; qx check: every check of Quench, one QC program on the kernel. A check is data: a corpus row names its
; files, how a file becomes a term (its kind), where its expected output comes from, and the tiers that
; must show it; a law is a function of the corpora's outputs. Jobs are processes (`qx job TIER KIND
; FILE`), all run at once by %sys-run, each killed past LIMIT. `qx check WORD...` keeps the cells whose
; corpus or tier is one of the words. The value is 0 when everything passed.

; ---- lists and text ----
(define (each f xs) (if (%null? xs) 0 (begin (f (%car xs)) (each f (%cdr xs)))))
(define (take xs n) (if (if (%null? xs) 1 (= n 0)) (quote ()) (%cons (%car xs) (take (%cdr xs) (- n 1)))))
(define (bytes s) (let loop ((i 0) (acc (quote ()))) (let ((b (%symbyte s i))) (if (< b 0) (rev-onto acc (quote ())) (loop (+ i 1) (%cons b acc))))))
; the text of the items in order; an item that is not text (a random program's number) is shown
(define (cat xs) (if (%null? xs) (tfrom (quote ())) (%symcat (as-text (%car xs)) (cat (%cdr xs)))))
(define (as-text x) (if (%eq? (%kind x) (quote sym)) x (%sys-show x)))
(define (digits n acc) (if (< n 10) (%cons (+ 48 n) acc) (digits (/ n 10) (%cons (+ 48 (- n (* 10 (/ n 10)))) acc))))
(define (itos n) (if (< n 0) (%symcat (quote -) (itos (- 0 n))) (tfrom (digits n (quote ())))))
(define (prefix? p xs) (if (%null? p) #t (if (%null? xs) #f (if (= (%car p) (%car xs)) (prefix? (%cdr p) (%cdr xs)) #f))))
(define (suffix? s x) (prefix? (rev-onto (bytes s) (quote ())) (rev-onto (bytes x) (quote ()))))
(define (line bs) (if (%null? bs) bs (if (= (%car bs) 10) (quote ()) (%cons (%car bs) (line (%cdr bs))))))
(define (lines bs) (if (%null? bs) 0 (+ (if (= (%car bs) 10) 1 0) (lines (%cdr bs)))))
(define (trim bs) (rev-onto (let drop ((r (rev-onto bs (quote ())))) (if (%null? r) r (case (%car r) ((32 13) (drop (%cdr r))) (else r)))) (quote ())))
(define (unescape bs)
  (if (%null? bs) bs
      (if (if (= (%car bs) 92) (if (%null? (%cdr bs)) #f #t) #f)
          (let ((c (%car (%cdr bs))))
            (%cons (if (= c 110) 10 (if (= c 116) 9 c)) (unescape (%cdr (%cdr bs)))))
          (%cons (%car bs) (unescape (%cdr bs))))))
(define (say xs) (%write 1 (cat xs)))
(define (sp) (tfrom (quote (32))))
(define (shorten s) (let ((bs (bytes s))) (if (< (len bs) 300) s (%symcat (tfrom (take bs 300)) (quote ...)))))
