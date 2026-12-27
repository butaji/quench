(1 program (num real text list num)
  "(data Pt (Pt (px int) (py float) (ps sym) (pl (seq int)) (pn int)))\n(define (as-int d) (-> (Term) int) (if (%eq? \
   (%kind d) (quote int)) d 0))\n(define (as-real d) (-> (Term) float) (if (%eq? (%kind d) (quote float)) d \
   0.5))\n(define (as-text d) (-> (Term) sym) (if (%eq? (%kind d) (quote sym)) d (quote no)))\n(define (at d n) (-> \
   (Term int) Term) (if (%eq? (%kind d) (quote list)) (if (%eq n 0) (%car d) (at (%cdr d) (%sub n 1))) d))\n(define \
   (ints n a) (-> (int int) (seq int)) (if (%lt n 1) (quote ()) (%cons a (ints (%sub n 1) (%add (%mul a 7) \
   n)))))\n(define (sum-of l) (-> ((seq int)) int) (if (%null? l) 0 (%add (%mul (%car l) 3) (sum-of (%cdr \
   l)))))\n(define (none-of l) (-> ((seq int)) truth) (%null? l))\n(define (head-or l n) (-> ((seq int) int) int) (if \
   (%null? l) n (%car l)))\n(define (tail-of l) (-> ((seq int)) (seq int)) (if (%null? l) l (%cdr l)))\n(define \
   (same-text s t) (-> (sym sym) truth) (%eq? s t))\n(define (churn n l) (-> (int (seq int)) (seq int)) (if (%lt n 1) \
   l (churn (%sub n 1) (%cons n (tail-of l)))))\n(define (twice f a) (-> ((-> (int) int) int) int) (f (f a)))\n(define \
   (f1 a b c x y s t p q) (-> (int int int float float sym sym (seq int) (seq int)) int)\n"
  0 ")\n(define (f2 a b c x y s t p q) (-> (int int int float float sym sym (seq int) (seq int)) float)\n" 1
  ")\n(define (f3 a b c x y s t p q) (-> (int int int float float sym sym (seq int) (seq int)) sym)\n" 2
  ")\n(define (f4 a b c x y s t p q) (-> (int int int float float sym sym (seq int) (seq int)) (seq int))\n" 3
  ")\n(define (f5 a b c x y s t p q) (-> (int int int float float sym sym (seq int) (seq int)) int)\n" 4
  ")\n(define (row a b c x y s t) (-> (int int int float float sym sym) Term)\n  (let ((p (ints 3 a)) (q (ints 5 \
   b)))\n    (list (f1 a b c x y s t p q) (%fbits (f2 a b c x y s t p q)) (f3 a b c x y s t p q) (f4 a b c x y s t p \
   q) (f5 a b c x y s t p q))))\n(define (row-of d n) (-> (Term int) Term) (row (%add (as-int (at d 0)) n) (as-int (at \
   d n)) (as-int (at d 3)) (as-real (at d (%add 4 n))) (as-real (at d 5)) (as-text (at d 8)) (as-text (at d \
   9))))\n(let ((d (at (%sys-parse \"(7 -1 9223372036854775807 4294967296 0.25 -1.5 1e300 -0.0 abc \
   longer-than-eight)\") 0))) (begin (%sys-out 1 (%sys-show (list (row-of d 1) (row-of d 2) (row-of d 3)))) (%exit \
   0)))\n")
(8 num () "a")
(8 num () "b")
(8 num () "c")
(3 num () "0")
(3 num () "1")
(2 num () "-1")
(2 num () "255")
(1 num () "9223372036854775807")
(1 num () "1152921504606846976")
(6 num (num num) "(%add " 0 " " 1 ")")
(6 num (num num) "(%sub " 0 " " 1 ")")
(4 num (num num) "(%mul " 0 " " 1 ")")
(2 num (num num) "(%div " 0 " (%add (%and " 1 " 255) 1))")
(2 num (num num) "(%rem " 0 " (%add (%and " 1 " 255) 1))")
(3 num (num num) "(%and " 0 " " 1 ")")
(3 num (num num) "(%or " 0 " " 1 ")")
(3 num (num num) "(%xor " 0 " " 1 ")")
(3 num (num num) "(%shl " 0 " (%and " 1 " 63))")
(3 num (num num) "(%shr " 0 " (%and " 1 " 63))")
(3 num (num shift) "(%shr (%shl " 0 " " 1 ") " 1 ")")
(1 shift () "1")
(2 shift () "16")
(1 shift () "32")
(1 shift () "56")
(1 shift () "63")
(6 num (test num num) "(if " 0 " " 1 " " 2 ")")
(5 num (num num) "(let ((m " 0 ")) (let ((a m)) " 1 "))")
(4 num (num num) "(let ((m " 0 ")) (let ((b m)) " 1 "))")
(3 num (real num) "(let ((m " 0 ")) (let ((x m)) " 1 "))")
(3 num (text num) "(let ((m " 0 ")) (let ((s m)) " 1 "))")
(3 num (list num) "(let ((m " 0 ")) (let ((p m)) " 1 "))")
(3 num (num num num) "(let go ((i 0) (a " 0 ") (b " 1 ")) (if (%lt i 5) (go (%add i 1) " 2 " a) (%xor a b)))")
(2 num (num real num real) "(let go ((i 0) (a " 0 ") (x " 1 ")) (if (%lt i 4) (go (%add i 1) " 2 " " 3
  ") (%xor a (%fbits x))))")
(2 num (list num list) "(let go ((i 0) (p " 0 ") (a " 1 ")) (if (%lt i 4) (go (%add i 1) " 2
  " (%add a (sum-of p))) a))")
(3 num (num num) "(let ((f (fn (a) " 0 "))) (%sub (f " 1 ") (f b)))")
(3 num (num num) "(twice (fn (a) " 0 ") " 1 ")")
(2 num (real) "(%fbits " 0 ")")
(2 num (real) "(%f2i " 0 ")")
(2 num (text) "(%byte-len " 0 ")")
(2 num (text text) "(%find " 0 " " 1 " 0)")
(2 num (text) "(%hash " 0 ")")
(3 num (list) "(sum-of " 0 ")")
(4 num (list num) "(head-or " 0 " " 1 ")")
(8 real () "x")
(8 real () "y")
(2 real () "0.0")
(2 real () "1.0")
(1 real () "-2.5")
(1 real () "1e18")
(4 real (real real) "(%fadd " 0 " " 1 ")")
(4 real (real real) "(%fsub " 0 " " 1 ")")
(3 real (real real) "(%fmul " 0 " " 1 ")")
(3 real (real real) "(%fdiv " 0 " (%fadd 1.0 (%fmul " 1 " 0.5)))")
(2 real (real) "(%fsqrt (%fmul " 0 " " 0 "))")
(2 real (real) "(%ffloor " 0 ")")
(4 real (num) "(%i2f " 0 ")")
(4 real (test real real) "(if " 0 " " 1 " " 2 ")")
(3 real (real real) "(let ((m " 0 ")) (let ((x m)) " 1 "))")
(3 real (num real) "(let ((m " 0 ")) (let ((a m)) " 1 "))")
(8 text () "s")
(8 text () "t")
(2 text () "\"\"")
(2 text () "\"z\"")
(1 text () "\"a word that is longer than one line of the heap is, so that it takes a block of its own\"")
(5 text (text text) "(%symcat " 0 " " 1 ")")
(3 text (num) "(%sys-text " 0 ")")
(4 text (test text text) "(if " 0 " " 1 " " 2 ")")
(3 text (text text) "(let ((m " 0 ")) (let ((s m)) " 1 "))")
(2 text (num text) "(let ((m " 0 ")) (let ((a m)) " 1 "))")
(8 list () "p")
(8 list () "q")
(2 list () "(quote ())")
(3 list (num) "(ints (%and " 0 " 15) a)")
(6 list (num list) "(%cons " 0 " " 1 ")")
(4 list (test list list) "(if " 0 " " 1 " " 2 ")")
(3 list (list list) "(let ((m " 0 ")) (let ((p m)) " 1 "))")
(3 list (list) "(tail-of " 0 ")")
(5 test (num num) "(%lt " 0 " " 1 ")")
(3 test (num num) "(%le " 0 " " 1 ")")
(3 test (num num) "(%eq " 0 " " 1 ")")
(3 test (real real) "(%flt " 0 " " 1 ")")
(2 test (real real) "(%fle " 0 " " 1 ")")
(2 test (real real) "(%feq " 0 " " 1 ")")
(3 test (text text) "(same-text " 0 " " 1 ")")
(2 test (list) "(none-of " 0 ")")
(2 test (test test) "(if " 0 " " 1 " #f)")
(3 test () "(%lt a b)")
(2 test () "(none-of p)")
(2 test () "(%flt x y)")
(2 list (list) "(churn 9 " 0 ")")
(3 num (num num) "(sum-of (%cons " 0 " (%cons " 1 " p)))")
(4 num (num real text list num num) "(match (Pt " 0 " " 1 " " 2 " " 3 " " 4 ") ((Pt a x s p b) " 5 "))")
(2 list (num real text list num list) "(match (Pt " 0 " " 1 " " 2 " " 3 " " 4 ") ((Pt a x s p b) " 5 "))")
(2 text (num num) "(%symbytes (%cons (%add 48 (%and " 0 " 63)) (%cons (%add 48 (%and " 1 " 63)) (quote ()))))")
(2 text (text num) "(let ((m " 0 ")) (%slice m 0 (%rem (%and " 1 " 1023) (%add (%byte-len m) 1))))")
(2 num (text) "(let ((m " 0 ")) (if (%eq (%byte-len m) 0) 7 (%symbyte m 0)))")
(3 text (num num text) "(let ((w (%bytes-new 3))) (begin (%byte-set w 0 (%add 48 (%and " 0
  " 63))) (%byte-set w 1 (%add 48 (%and " 1 " 63))) (%byte-set w 2 65) (%symcat " 2 " w)))")
(2 num (num num) "(let ((w (%bytes-new 16))) (begin (%put64 w 0 " 0 ") (%put64 w 8 " 1
  ") (%xor (%get64 w 0) (%get32 w 8))))")
(2 num (num num) "(let ((w (%bytes-new 13))) (begin (%put32 w 1 " 0 ") (%put64 w 5 " 1
  ") (%xor (%get32 w 1) (%get64 w 5))))")
