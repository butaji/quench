;; legacy: mutates
; forms.qc: a test program for the loop and call forms, run natively (qc_program!) and as bytecode
; (the bootstrap): its value is the list of each form's result.

(define (upto n c) (if (< c n) (+ c 1) nil))
(define (forin-sum n)
  (let ((s 0))
    (forin (i) (upto n 0) (set! s (+ s i)))
    s))
(define (forin-break n)
  (let ((s 0))
    (forin (i) (upto n 0) (if (> i 3) (break)) (set! s (+ s i)))
    s))
(define (forin-closures n)
  (let ((fs (list)))
    (forin (i) (upto n 0) (put! fs i (fn () i)))
    (+ ((get fs 1)) ((get fs n)))))
(define (repeat-until n)
  (let ((i 0))
    (while #t (set! i (+ i 1)) (if (>= i n) (break)))
    i))
(define (for-step) (let ((s 0)) (for (i 10 1 -3) (set! s (+ (* s 100) i))) s))
(define (root n) (for (i 1 100) (if (= (* i i) n) (return i))) -1)
(define (nothing) (if #f 1 nil))
(define (method)
  (let ((o (table)))
    (put! o "k" 5)
    (put! o "m" (fn (self x) (+ (get self "k") x)))
    (send o "m" 3)))
; Self tail calls run in constant stack, through if, cond, let, and and or: a loop of this many
; iterations, one past the VM's stack slots (vm::STACK_SLOTS), overflows any stack a call would
; grow, the VM's and a native thread's alike.
(define TAIL-DEPTH 1000001)
(define (count-if n acc) (if (= n 0) acc (count-if (- n 1) (+ acc 1))))
(define (count-cond n acc) (cond ((= n 0) acc) (else (let ((m (- n 1))) (count-cond m (+ acc 1))))))
(define (count-or n) (or (= n 0) (count-or (- n 1))))
(define (count-and n) (and (> n 0) (count-and (- n 1))))
(list (forin-sum 5) (forin-break 10) (forin-closures 4) (repeat-until 7) (for-step) (root 49) (= (nothing) nil) (method)
      (count-if TAIL-DEPTH 0) (count-cond TAIL-DEPTH 0) (count-or TAIL-DEPTH) (count-and TAIL-DEPTH))
