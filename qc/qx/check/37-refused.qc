(define (kind-refused) (-> () Law)
  (let* ((at (tmp "kindless")) (_ (%sys-write at "(let ((a (%cons 1 2))) (fn () a))")))
    (refusal-law (quote value-without-a-kind-refused) "value-without-a-kind a"
      (ran-one (list (qx) "show" "printed" at) (HANG-MS)))))
(define (clash-refused) (-> () Law)
  (let* ((dir (tmp "clash"))
         (_ (make-dir dir))
         (_ (%sys-write (%symcat dir "/a.qc") "(define (f x) x)\n"))
         (_ (%sys-write (%symcat dir "/b.qc") "(define (f x) (%add x 1))\n(f 1)\n")))
    (refusal-law (quote name-clash-refused) "f is defined twice" (ran-one (list (qx) "run" dir) (HANG-MS)))))
(define (refusal-law name why r) (-> (sym str Ran) Law)
  (let ((said (cat (list (out-of r) (err-of r)))))
    (Law name (if (%lt (%find said why 0) 0) (%symcat "accepted, and said: " (shorten said)) #t))))
(define BORDER-WRONG
  (cat
    (list "(joined (quote (half () 100 () (let ((f (fn (x) x))) (%cons f (quote ()))) ()))"
      " (quote (half () 100 () (let ((g (fn () (f 1 2))) (m%group (fn () (g)))) (%cons m%group (quote ()))) ())))")))
(define (border-refused) (-> () Law)
  (let* ((at (tmp "border-wrong"))
         (out (tmp "border-said"))
         (_ (%sys-write at BORDER-WRONG))
         (img (line-one (out-of (ran-one (list (qx) "show" "maker" "x.lua") (HANG-MS)))))
         (r (ran-one (list (starter) img at out) (HANG-MS)))
         (said (text-or-empty (%sys-read out))))
    (Law (quote group-border-broken-refused)
      (if (has-text? "border-broken" said)
        #t
        (%symcat "accepted, and said: " (shorten (cat (list said (err-of r)))))))))
(define (line-one t) (-> (str) str) (let ((k (%find t "\n" 0))) (if (%lt k 0) t (%slice t 0 k))))
