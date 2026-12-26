(data Placed (Placed (code Code) (at int) (lets (seq sym)) (ops (seq sym))))
(data (OutText state) (OutText (bytes sym) (size int) (at int)))
(define SHIMS (quote (kq_fault kq_alloc kq_op0 kq_op1 kq_op2 kq_op3 kq_seg_suspend kq_seg_resume)))
(define STUB 16)
;; Code that no form can say, printed as bytes: its name, its bytes, where in them the state's words stand, and where
;; the call of kq.apply1.
(data Printed (Printed (name sym) (bytes (seq int)) (words (seq (pair int int))) (calls (seq (pair int sym)))))
;; kq_sys: the system call A0 with A1 to A5, and the state's word S-SIXTH as the sixth. What it gives is the kernel's
;; own answer.
;; kq_start: keeps the registers on this stack and their place at A0, and calls the function A2 on the stack that ends
;; at A1, or on this one when A1 is 0. With A3, that is the frame the collector goes on in behind the call.
;; kq_switch: keeps them the same way and goes on where the place A1 was kept, giving A2 there.
;; kq_here: where the caller's frame lies. While the caller waits for a call, the word below it is where that call goes
;; on, and the frame's map lies there.
;; kq_c: the C function at A0 with the ten words at A1: six in registers and four on the stack, which is where C looks
;; for them.
;; kq_c_back: where the system's loader goes on when its program is ready. The program's name ends in the place of the
;; stack to go back to, as kq_switch kept it.
;; kq_signal: what the system calls when a guard page is written to.
(define (PRINTED) (-> () (seq Printed))
  (list
    (Printed (quote kq_sys)
      (quote (72 137 248 72 137 247 72 137 214 72 137 202 77 137 194 77 137 200 77 139 141 0 0 0 0 15 5 195))
      (list (%cons 21 (S-SIXTH))) (quote ()))
    (Printed (quote kq_start)
      (quote (85 83 65 84 65 85 65 86 65 87 72 137 39 72 133 201 116 7 73 137 141 0 0 0 0 72 137 215 72 137 242 73 139
               181 0 0 0 0 72 131 236 8 72 133 210 116 3 72 137 212 232 0 0 0 0 72 131 196 8 65 95 65 94 65 93 65 92 91
               93 195))
      (list (%cons 21 (S-FRAMES)) (%cons 34 (S-NIL-WORD))) (quote ((51 . kq.apply1))))
    (Printed (quote kq_switch)
      (quote (85 83 65 84 65 85 65 86 65 87 72 137 39 72 137 244 65 95 65 94 65 93 65 92 91 93 72 137 208 195))
      (quote ()) (quote ()))
    (Printed (quote kq_signal)
      (quote (72 131 236 8 72 139 70 16 73 137 133 0 0 0 0 73 139 133 0 0 0 0 72 139 184 0 0 0 0 73 139 181 0 0 0 0 232
               0 0 0 0 72 131 196 8 195))
      (list (%cons 11 (S-FAULT-AT)) (%cons 18 (S-FAR)) (%cons 32 (S-NIL-WORD))) (quote ((37 . kq.apply1))))
    (Printed (quote kq_here) (quote (72 141 68 36 8 195)) (quote ()) (quote ()))
    (Printed (quote kq_back) (quote (184 15 0 0 0 15 5)) (quote ()) (quote ()))
    (Printed (quote kq_c)
      (quote (85 72 137 229 72 131 228 240 255 118 72 255 118 64 255 118 56 255 118 48 73 137 251 72 139 62 72 139 86 16
               72 139 78 24 76 139 70 32 76 139 78 40 72 139 118 8 49 192 65 255 211 201 195))
      (quote ()) (quote ()))
    (Printed (quote kq_c_back) (quote (72 139 68 36 8 72 139 96 8 65 95 65 94 65 93 65 92 91 93 195)) (quote ())
      (quote ()))))
;; The entry of a helper for a register: the register changes places with the one that the helper takes, and has
;; afterwards what the helper gives. The map behind the call says that no root lies here.
(define (place-entry name r) (-> (sym int) sym) (%symcat name (%symcat (quote "@") (%sys-show r))))
(define (entry-of name r) (-> (sym int) Printed)
  (let* ((high (%shr r 3))
         (low (%and r 7))
         (swap (if (%eq r RDI) (quote ()) (list (%or 72 high) 135 (%or 248 low))))
         (n (len swap)))
    (Printed (place-entry name r)
      (app swap
        (%cons 232
          (app (quote (0 0 0 0 169 0 0 0 0))
            (app swap (list (%or 73 (%shl high 2)) 139 (%or 133 (%shl low 3)) 0 0 0 0 195)))))
      (list1 (%cons (%add 13 (%mul 2 n)) (S-RESULT))) (list1 (%cons (%add n 1) name)))))
(define (ENTRIES) (-> () (seq Printed))
  (concat-map (fn (name) (map (fn (r) (entry-of name r)) (keep (fn (r) (in-set? INT-REGS r)) REG-ORDER))) (IN-PLACE)))
(define (printed-code p) (-> (Printed) Compiled)
  (let ((t (%symbytes (%load p 1))))
    (begin
      (each (fn (w) (put-word! t (%car w) (%sub (%mul 8 (%cdr w)) BIAS) 4)) (%load p 2))
      (if (%eq? (%load p 0) (quote kq_signal)) (put-word! t 25 (%mul 8 (%add (FAR-OVERFLOW) 1)) 4) 0)
      (Compiled (Code (%load p 0) t (map (fn (c) (Reloc (%car c) #f (%cdr c) -4)) (%load p 3)) (quote ())) (quote ())
        (quote ())))))
(define (printed-for ms) (-> ((seq Compiled)) (seq Compiled))
  (map printed-code
    (keep (fn (p) (any? (fn (m) (any? (fn (r) (%eq? (%load r 2) (%load p 0))) (%load (%load m 0) 2))) ms))
      (app (ENTRIES) (PRINTED)))))
(define (unit-code cx fs state) (-> (PCx (seq data) int) (seq Compiled))
  (let* ((bs (map (fn (f) (simplified cx f state)) fs)) (z (spare! (block-from (map (fn (b) (%load b 0)) bs)))))
    (let ((calm (calm-fns (map (fn (b) (%load b 0)) bs))))
      (map (fn (b) (Compiled (compiled (%load b 0) state calm) (%load b 1) (%load b 2))) bs))))
(define (compiled-name m) (-> (Compiled) sym) (%load (%load m 0) 0))
(define (in-rank ms ranks) (-> ((seq Compiled) (seq int)) (seq Compiled))
  (if (pair? ranks)
    (let* ((by (tab-new (len ms)))
           (n (fold (fn (m i) (begin (tab-set by i (list1 m)) (%add i 1))) 0 ms))
           (taken (fn (i) (once-ranked by i))))
      (app (concat-map taken ranks) (concat-map taken (range 0 n))))
    ms))
(define (once-ranked by i) (-> ((Tab int (seq Compiled)) int) (seq Compiled))
  (fills by)
  (let ((e (tab-get by i))) (if (pair? e) (let ((m (%cdr e))) (begin (tab-set by i (quote ())) m)) (quote ()))))
;; The unit's main runs once, before all else: it lies behind all else, and a program that is kept with what main made
;; leaves it out.
(define (main-last ms) (-> ((seq Compiled)) (seq Compiled)) (app (keep (fn (m) (not (main? m))) ms) (keep main? ms)))
(define (main? m) (-> (Compiled) truth) (%eq? (compiled-name m) (quote main)))
(define (aligned n) (-> (int) int) (%and (%add n 3) -4))
(define (placed-from ms at) (-> ((seq Compiled) int) (seq Placed))
  (if (pair? ms)
    (let* ((m (%car ms)) (here (aligned at)))
      (%cons (Placed (%load m 0) here (%load m 1) (%load m 2))
        (placed-from (%cdr ms) (%add here (%byte-len (%load (%load m 0) 1))))))
    (quote ())))
(define (shims-at t xs at) (-> ((Tab sym int) (seq sym) int) int)
  (fills t)
  (if (pair? xs) (begin (tab-set t (%car xs) at) (shims-at t (%cdr xs) (%add at STUB))) 0))
(define (blob-size ps n) (-> ((seq Placed) int) int)
  (fold (fn (p n) (max-int n (%add (%load p 1) (%byte-len (%load (%load p 0) 1))))) n ps))
(define (place-named where x) (-> ((Tab sym int) sym) int)
  (let ((e (tab-get where x))) (if (pair? e) (%cdr e) (fail (list (quote no-address) x)))))
(define (poured! blob where base p) (-> (sym (Tab sym int) int Placed) int)
  (let* ((c (%load p 0)) (bytes (%load c 1)) (at (%load p 1)))
    (begin
      (move-bytes! bytes 0 blob at (%byte-len bytes))
      (each
        (fn (r)
          (let* ((site (%add at (%load r 0))) (to (place-asked where r)))
            (if (%load r 1)
              (put-word! blob site to (place-bytes (%load r 3)))
              (let ((far (%sub to (%add base site))))
                (if (fits-32? far) (put-word! blob site far 4) (fail (list (quote out-of-range) (%load r 2))))))))
        (%load c 2)))))
(define (literal? r to) (-> (Reloc int) truth) (if (%load r 1) (%eq (%and to 1) 1) #f))
(define (literals ps where) (-> ((seq Placed) (Tab sym int)) (seq (pair int int)))
  (concat-map
    (fn (p)
      (concat-map
        (fn (r)
          (let ((to (place-asked where r)))
            (if (literal? r to) (list1 (%cons (%add (%load p 1) (%load r 0)) (%sub to 1))) (quote ()))))
        (%load (%load p 0) 2)))
    ps))
(define (place-asked where r) (-> ((Tab sym int) Reloc) int) (%add (place-named where (%load r 2)) (%load r 3)))
(define (linked-unit ms syms base ranks) (-> ((seq Compiled) (seq data) int (seq int)) Linked)
  (let* ((where (tab-new (%add (len ms) (%add (len syms) 16))))
         (from (%add STUB (%mul STUB (len SHIMS))))
         (ps (placed-from (main-last (in-rank (app ms (printed-for ms)) ranks)) from)))
    (begin
      (each (fn (s) (begin (tab-set where (name-in-term (kid s 0)) (int-in-term (kid s 1))) 0)) syms)
      (shims-at where SHIMS (%add base STUB))
      (each (fn (p) (begin (tab-set where (%load (%load p 0) 0) (%add base (%load p 1))) 0)) ps)
      (let ((blob (%bytes-new (blob-size ps from))))
        (begin
          (each (fn (p) (poured! blob where base p)) ps)
          (put-word! blob 0 (%sub (place-named where (quote main)) base) 4)
          (put-word! blob 4 (%sub (place-named where (quote kq.apply1)) base) 4)
          (Linked blob ps where))))))
(data Linked (Linked (blob sym) (parts (seq Placed)) (where (Tab sym int))))
(define (say-byte! o n) (-> (OutText int) int)
  (changes o)
  (let ((at (%load o 2)))
    (begin
      (if (%eq at (%load o 1))
        (let ((new (%bytes-new (%mul 2 at))))
          (begin (move-bytes! (%load o 0) 0 new 0 at) (%store o 0 new) (%store o 1 (%mul 2 at))))
        0)
      (%byte-set (%load o 0) at n)
      (%store o 2 (%add at 1))
      0)))
(define (say-text! o t i) (-> (OutText sym int) int)
  (changes o)
  (if (%lt i (%byte-len t)) (begin (say-byte! o (%symbyte t i)) (say-text! o t (%add i 1))) 0))
(define (say-hex! o n) (-> (OutText int) int)
  (changes o)
  (begin
    (if (%lt 15 n) (say-hex! o (%shr n 4)) 0)
    (let ((d (%and n 15))) (say-byte! o (if (%lt d 10) (%add 48 d) (%add 87 d))))))
(define (names-row xs) (-> ((seq sym)) Names)
  (if (pair? xs) (InNames (block-from xs)) (InNames (block-from (list1 "")))))
(data (Names bare) (InNames (words (block (rest sym)))))
(define (line-map base ps) (-> (int (seq Placed)) sym)
  (let ((o (OutText (%bytes-new 65536) 65536 0)))
    (begin (each (fn (p) (part-lines! o (%add base (%load p 1)) p)) ps) (%slice (%load o 0) 0 (%load o 2)))))
(define (part-lines! o at p) (-> (OutText int Placed) int)
  (changes o)
  (let* ((c (%load p 0)) (name (%load c 0)) (lets (names-row (%load p 2))) (ops (names-row (%load p 3))))
    (begin
      (say-hex! o at)
      (say-byte! o 32)
      (say-text! o name 0)
      (say-byte! o 10)
      (each
        (fn (r)
          (let* ((k (%sub (%load r 1) 1)) (l (%shr k 16)))
            (begin
              (say-hex! o (%add at (%load r 0)))
              (say-byte! o 32)
              (say-text! o name 0)
              (say-byte! o 32)
              (say-text! o (%load ops (%and k 65535)) 0)
              (if (%lt 0 l) (begin (say-byte! o 32) (say-text! o (base-of (%load lets (%sub l 1))) 0)) 0)
              (say-byte! o 10))))
        (%load c 3)))))
(define (say-num! o n) (-> (OutText int) int)
  (changes o)
  (if (%lt n 128) (say-byte! o n) (begin (say-byte! o (%or (%and n 127) 128)) (say-num! o (%shr n 7)))))
;; Where each function lies, how long it is, and the places in it that hold an address: as 4 bytes from there, as a
;; whole word, or as its 4 bytes.
(define (part-sites ps) (-> ((seq Placed)) sym)
  (let ((o (OutText (%bytes-new 65536) 65536 0)))
    (begin
      (each
        (fn (p)
          (let ((c (%load p 0)))
            (begin
              (say-num! o (%load p 1))
              (say-num! o (%byte-len (%load c 1)))
              (say-num! o (len (%load c 2)))
              (each
                (fn (r) (say-num! o (%add (%mul 4 (%load r 0)) (if (%load r 1) (if (bare-place? (%load r 3)) 2 1) 0))))
                (%load c 2)))))
        ps)
      (%slice (%load o 0) 0 (%load o 2)))))
(define (code-place where base c) (-> ((Tab sym int) int data) data)
  (list (kid c 0) (%sub (place-named where (name-in-term (kid c 1))) base)))
(define (export-row where r) (-> ((Tab sym int) data) data)
  (if (%eq? (kid r 1) (quote const))
    r
    (let* ((label (name-in-term (kid r 2)))
           (at
             (case (kid r 1)
               ((fn) (list (place-named where (fobj-name label)) (place-named where label)))
               ((helper) (place-named where label))
               (else (place-named where (gsym label))))))
      (%cons (kid r 0) (%cons (kid r 1) (%cons at (kids-from r 2)))))))
