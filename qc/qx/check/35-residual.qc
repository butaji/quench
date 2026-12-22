; ---- residuals: what mix leaves of an interpreter run on a program ----
; Each P1 program (p1-cases) evaluates to a function of one argument; P1 is mix(eval, program) with the argument dynamic. A finding is something of the
; interpreter that the residual still does: a bug in the interpreter or in mix, never the program's.
;   interp-name  a function the interpreter binds (name base before %) that the program doesn't
;   syntax-left  a quoted piece of the program's own code (it is still being interpreted); the
;                program's own quoted data doesn't count
;   call-of-call a call whose function is itself a call's result (a closure made at run time for
;                something known when the program is: an op wrapper, an environment thunk)
;   frame        %alloc/%load/%store that the program doesn't do (an interpreter frame or env)
;   kind-test    %kind that the program doesn't do (a dispatch on a run-time tag)
;   size         more leaves than 2x the program's
;   value        the residual's value on ARG is not VALUE
(define (binders v)
  (if (%eq? (%kind v) (quote list))
      (if (%null? v) (quote ())
          (let ((h (%car v)))
            (if (%eq? h (quote quote)) (quote ())
                (if (%eq? h (quote let)) (append (map (fn (b) (%car b)) (nth v 1)) (append-all (map binders (%cdr v))))
                    (if (%eq? h (quote fn)) (append (nth v 1) (append-all (map binders (%cdr (%cdr v)))))
                        (append-all (map binders v)))))))
      (quote ())))
(define (fn-binders v)
  (if (%eq? (%kind v) (quote list))
      (if (%null? v) (quote ())
          (let ((h (%car v)))
            (if (%eq? h (quote quote)) (quote ())
                (append (if (%eq? h (quote let)) (map (fn (b) (%car b)) (keep (fn (b) (if (%eq? (%kind (nth b 1)) (quote list)) (%eq? (%car (nth b 1)) (quote fn)) #f)) (nth v 1))) (quote ()))
                        (append-all (map fn-binders v))))))
      (quote ())))
; The first call in code v whose function is a call's result, or #f (let binders and quoted data skipped).
(define (call-of-call v)
  (if (if (%eq? (%kind v) (quote list)) (if (%null? v) #f #t) #f)
      (let ((h (%car v)))
        (cond ((%eq? h (quote quote)) #f)
              ((%eq? h (quote let)) (first-of call-of-call (append (map (fn (b) (nth b 1)) (nth v 1)) (%cdr (%cdr v)))))
              ((%eq? h (quote fn)) (first-of call-of-call (%cdr (%cdr v))))
              ((if (%eq? (%kind h) (quote list)) (if (%null? h) #f (if (%eq? (%car h) (quote fn)) #f (%eq? (%car h) (quote quote)) )) #f) #f)
              ((if (%eq? (%kind h) (quote list)) (if (%null? h) #f (if (%eq? (%car h) (quote fn)) #f #t)) #f) v)
              (else (first-of call-of-call v))))
      #f))
(define (first-of f xs) (if (%null? xs) #f (let ((r (f (%car xs)))) (if r r (first-of f (%cdr xs))))))
(define (quoted v)
  (if (%eq? (%kind v) (quote list))
      (if (%null? v) (quote ())
          (if (%eq? (%car v) (quote quote)) (%cdr v) (append-all (map quoted v))))
      (quote ())))
(define (pieces v) (if (%eq? (%kind v) (quote list)) (if (%null? v) (quote ()) (%cons (%sys-show v) (append-all (map pieces v)))) (quote ())))
(define (findings interp prog res)
  (let ((ss (syms res)) (ps (syms prog)) (own (append (binders prog) (syms prog)))
        (texts (let ((data (append-all (map pieces (quoted prog))))) (keep (fn (t) (if (mem? t data) #f #t)) (pieces prog)))))
    (let ((names (keep (fn (s) (if (mem? (base s) own) #f (mem? (base s) (fn-binders interp)))) ss))
          (left (keep (fn (q) (if (%eq? (%kind q) (quote list)) (mem? (%sys-show q) texts) #f)) (quoted res)))
          (frame (keep (fn (o) (if (mem? o ss) (if (mem? o ps) #f #t) #f)) (quote (%alloc %load %store))))
          (kind (if (mem? (quote %kind) ss) (if (mem? (quote %kind) ps) #f #t) #f)))
      (append (if (%null? names) (quote ()) (list (list (quote interp-name) (%sys-show (take (uniq names) 5)))))
        (append (if (%null? left) (quote ()) (list (list (quote syntax-left) (shorten (%sys-show (%car left))))))
          (append (if (%null? frame) (quote ()) (list (list (quote frame) (%sys-show frame))))
            (append (if kind (list (list (quote kind-test) (quote %kind))) (quote ()))
             (append (if (if (call-of-call res) (if (call-of-call prog) #f #t) #f) (list (list (quote call-of-call) (shorten (%sys-show (call-of-call res))))) (quote ()))
              (if (< (* 2 (leaves prog)) (leaves res)) (list (list (quote size) (cat (list (itos (leaves res)) (quote " leaves > 2x ") (itos (leaves prog)))))) (quote ()))))))))))
(define (uniq xs) (if (%null? xs) xs (if (mem? (%car xs) (%cdr xs)) (uniq (%cdr xs)) (%cons (%car xs) (uniq (%cdr xs))))))
; (name arg value program) of each P1 test: the program evaluates to a function of one argument, and its
; residual's value on ARG is VALUE.
(define (p1-cases)
  (quote ((01-fact 10 3628800
           (let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fn (x) (fact x))))
          (02-fib 15 610
           (let ((fib (fn (n) (if (%lt n 2) n (%add (fib (%sub n 1)) (fib (%sub n 2))))))) (fn (x) (fib x))))
          (03-sum-loop 100 4950
           (let ((loop (fn (i acc n) (if (%lt i n) (loop (%add i 1) (%add acc i) n) acc)))) (fn (x) (loop 0 0 x))))
          (04-even-odd 7 0
           (let ((even (fn (n) (if (%eq n 0) 1 (odd (%sub n 1))))) (odd (fn (n) (if (%eq n 0) 0 (even (%sub n 1)))))) (fn (x) (even x))))
          (05-closure 4 21
           (let ((adder (fn (k) (fn (m) (%add k m)))) (twice (fn (f v) (f (f v))))) (fn (x) (twice (adder 10) (%sub x 3)))))
          (06-list-sum 5 15
           (let ((build (fn (n) (if (%eq n 0) (quote ()) (%cons n (build (%sub n 1))))))
                 (sum (fn (xs) (if (%null? xs) 0 (%add (%car xs) (sum (%cdr xs)))))))
             (fn (x) (sum (build x)))))
          (07-static-table 3 9
           (let ((table (quote ((1 2) (2 4) (3 6))))
                 (look (fn (k t) (if (%eq k (%car (%car t))) (%car (%cdr (%car t))) (look k (%cdr t))))))
             (fn (x) (%add x (look 3 table))))))))
; P1 of each case with the mix (bta + spec), then each residual on its ARG.
; Returns (name verdict) rows, like the laws.
(define (residual-laws)
  (let ((t1 (run-jobs (list (job (quote qc) (quote qc) (offline-file (quote res-mix) (OFFLINE) (quote mix)) (quote ())))))
        (cases (p1-cases)))
    (let ((mixes (list (list (quote p1) (%car (%sys-parse (nth t1 0))) (fn (p) (EVAL-ON-PROG)) (fn (p) (list (list (quote prog) p)))))))
      (let ((runs (append-all (map (fn (m) (map (fn (c) (list m c)) cases)) mixes))))
        (let ((t2 (run-jobs (map (fn (r) (let ((m (nth r 0)) (c (nth r 1)))
                                           (run-term (%symcat (quote res-) (%symcat (%car m) (itos (len (member-tail c cases)))))
                                                     (mix-call (nth m 1) ((nth m 2) (nth c 3)) ((nth m 3) (nth c 3))))))
                                 runs))))
          (let ((res (map (fn (o) (if (prefix? (bytes (quote error:)) (bytes o)) o (%car (%sys-parse o)))) t2)))
            (let ((t3 (run-jobs (map (fn (i) (let ((r (nth res i)))
                                               (if (%eq? (%kind r) (quote list))
                                                   (run-term (%symcat (quote res-run-) (itos i)) (list (quote let) (list (list (quote x) (nth (nth (nth runs i) 1) 1))) r))
                                                   (list (quote true)))))
                                     (range 0 (len runs))))))
              (map (fn (i) (let ((m (nth (nth runs i) 0)) (c (nth (nth runs i) 1)) (r (nth res i)))
                             (list (cat (list (quote residual-) (%car m) (sp) (nth c 0)))
                                   (if (%eq? (%kind r) (quote list))
                                       (let ((fs (append (findings (EVAL) (nth c 3) r)
                                                         (if (%eq? (nth t3 i) (itos (nth c 2))) (quote ()) (list (list (quote value) (%symcat (nth t3 i) (%symcat (quote " not ") (itos (nth c 2))))))))))
                                         (if (%null? fs) #t (cat (map (fn (f) (cat (list (nth f 0) (quote ": ") (nth f 1) (quote "; ")))) fs))))
                                       (shorten r)))))
                   (range 0 (len runs))))))))))
(define (member-tail x xs) (if (%null? xs) xs (if (%eq? (%car xs) x) xs (member-tail x (%cdr xs)))))
