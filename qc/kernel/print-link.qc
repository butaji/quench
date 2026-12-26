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
(define (a64-bytes ws) (-> ((seq int)) (seq int))
  (if (pair? ws)
    (let ((w (%car ws)))
      (%cons (%and w 255)
        (%cons (%and (%shr w 8) 255)
          (%cons (%and (%shr w 16) 255) (%cons (%and (%shr w 24) 255) (a64-bytes (%cdr ws)))))))
    (quote ())))
(define (a64-patch-state! t at disp) (-> (sym int int) int)
  (let* ((insn (a64-get32 t at)) (load (%and (%shr insn 22) 1)) (rn (%and (%shr insn 5) 31)) (rt (%and insn 31)))
    (put-word! t at
      (if (%le 0 disp)
        (%or (if (%eq load 1) 4181721088 4177526784) (%or (%shl (%shr disp 3) 10) (%or (%shl rn 5) rt)))
        (%or (if (%eq load 1) 4164943872 4160749568) (%or (%shl (%and disp 511) 12) (%or (%shl rn 5) rt))))
      4)))
(define A64-STUBS
  (quote ((kq_sys
            ((2852127728 2852127720)
             2852193248
             2852258785
             2852324322
             2852389859
             2852455396
             4181721701
             ((3556773889 1409286211 3405775840) 3556769793)
             3596551104)
            ((24 S-SIXTH)) ())
          (kq_start
            (3506553855 2835403763 2835471349 2835538935 2835606521 2835674107 2835741693 2432754672 4177526800
              3019898947 4177527395 2852193264 2852258784 4181721697 3019898960 2432696863 2483027968 2839598067
              2839665653 2839733239 2839800825 2839868411 2839935997 2432812031 3596551104)
            ((40 S-FRAMES) (52 S-NIL-WORD)) ((64 kq.apply1)))
          (kq_switch
            (3506553855 2835403763 2835471349 2835538935 2835606521 2835674107 2835741693 2432754672 4177526800
              (()
               (4181728304 4043310623 1409286465 4181729328 3506446353 3943760415 1409286337 4181727280 2432753727
                 3573758879 3573759967 3592356352))
              3506495551 2839598067 2839665653 2839733239 2839800825 2839868411 2839935997 2432812031 2852258784
              3596551104)
            () ())
          (kq_signal
            (2847767549 2432697341 2835444723 4177531892 2852258804 (4181727888 3573751839) (4181743123 4181764755)
              3537895484 (4181724208 4181723184) 4177527408 4181721712 4181721600 4181721697 2483027968 4181721713
              3019899345 4177527423 3544235011 4177527395 4181721696 4181721697 268435856 (4181727874 2853438434)
              (4177528896 4177550400) (4177529921 4177551425) (4177548371 4177569875) (4177557596 4177579100)
              (4177560657 4177582161) (4177561680 4177583184) 4181726196 2839639027 2831383549 3596551104 2483027968
              3558866944)
            ((36 S-FAULT-AT)
             (40 S-FAR)
             (48 S-NIL-WORD)
             (56 S-SPARE)
             (64 S-SPARE)
             (72 S-FRAMES)
             (76 S-RESULT)
             (80 S-NIL-WORD))
            ((52 kq.apply1) (132 kq.apply1)))
          (kq_here (2432697312 3596551104) () ())
          (kq_back ((3596551104 (3531608424 3556769793))) () ())
          (kq_c
            (((3506521087 2835643389 2432762877) (3506471935 2835446781 2432713725))
             2852127728
             2852193265
             (2839620137 2839816745)
             2835360745
             ((2839685673 2835426281 2839751209 2835491817 2839816745 2835557353) ())
             2839545376
             2839612962
             2839680548
             2839748134
             3594453504
             ((2839837693 2432779263) (2839641085 2432730111))
             3596551104)
            () ())
          (kq_c_back
            ((()
              (4181723120 4181722640 3506496031 2839598067 2839665653 2839733239 2839800825 2839868411 2839935997
                2432812031))
             3596551104)
            () ()))))
(define (a64-words xs mac) (-> ((seq Term) truth) (seq int))
  (if (pair? xs)
    (let ((x (%car xs)) (rest (a64-words (%cdr xs) mac)))
      (if (%eq? (%kind x) (quote int))
        (%cons (int-in-term x) rest)
        (let ((p (kid x (if mac 0 1))))
          (if (%eq? (%kind p) (quote int)) (%cons (int-in-term p) rest) (app (map int-in-term (all-kids p)) rest)))))
    (quote ())))
(define (a64-state-word s) (-> (sym) int)
  (case s
    ((S-SIXTH) (S-SIXTH))
    ((S-FRAMES) (S-FRAMES))
    ((S-NIL-WORD) (S-NIL-WORD))
    ((S-FAULT-AT) (S-FAULT-AT))
    ((S-FAR) (S-FAR))
    ((S-SPARE) (S-SPARE))
    ((S-RESULT) (S-RESULT))
    (else (fail (list (quote no-state-word) s)))))
(define (A64-PRINTED) (-> () (seq Printed))
  (let ((mac (mac?)))
    (map
      (fn (row)
        (Printed (name-in-term (kid row 0)) (a64-bytes (a64-words (all-kids (kid row 1)) mac))
          (map (fn (w) (%cons (int-in-term (kid w 0)) (a64-state-word (name-in-term (kid w 1)))))
            (all-kids (kid row 2)))
          (map (fn (c) (%cons (int-in-term (kid c 0)) (name-in-term (kid c 1)))) (all-kids (kid row 3)))))
      (all-kids A64-STUBS))))
(define (PRINTED) (-> () (seq Printed))
  (if (arm64?)
    (A64-PRINTED)
    (list
      (Printed (quote kq_sys)
        (quote (72 137 248 72 137 247 72 137 214 72 137 202 77 137 194 77 137 200 77 139 141 0 0 0 0 15 5 195))
        (list (%cons 21 (S-SIXTH))) (quote ()))
      (Printed (quote kq_start)
        (quote (85 83 65 84 65 85 65 86 65 87 72 137 39 72 133 201 116 7 73 137 141 0 0 0 0 72 137 215 72 137 242 73 139
                 181 0 0 0 0 72 131 236 8 72 133 210 116 3 72 137 212 232 0 0 0 0 72 131 196 8 65 95 65 94 65 93 65 92
                 91 93 195))
        (list (%cons 21 (S-FRAMES)) (%cons 34 (S-NIL-WORD))) (quote ((51 . kq.apply1))))
      (Printed (quote kq_switch)
        (quote (85 83 65 84 65 85 65 86 65 87 72 137 39 72 137 244 65 95 65 94 65 93 65 92 91 93 72 137 208 195))
        (quote ()) (quote ()))
      (Printed (quote kq_signal)
        (quote (72 131 236 8 72 139 70 16 73 137 133 0 0 0 0 73 139 133 0 0 0 0 72 139 184 0 0 0 0 73 139 181 0 0 0 0
                 232 0 0 0 0 72 131 196 8 195))
        (list (%cons 11 (S-FAULT-AT)) (%cons 18 (S-FAR)) (%cons 32 (S-NIL-WORD))) (quote ((37 . kq.apply1))))
      (Printed (quote kq_here) (quote (72 141 68 36 8 195)) (quote ()) (quote ()))
      (Printed (quote kq_back) (quote (184 15 0 0 0 15 5)) (quote ()) (quote ()))
      (Printed (quote kq_c)
        (quote (85 72 137 229 72 131 228 240 255 118 72 255 118 64 255 118 56 255 118 48 73 137 251 72 139 62 72 139 86
                 16 72 139 78 24 76 139 70 32 76 139 78 40 72 139 118 8 49 192 65 255 211 201 195))
        (quote ()) (quote ()))
      (Printed (quote kq_c_back) (quote (72 139 68 36 8 72 139 96 8 65 95 65 94 65 93 65 92 91 93 195)) (quote ())
        (quote ())))))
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
  (let ((t (%symbytes (%load p 1))) (a64 (arm64?)))
    (begin
      (each
        (fn (w)
          (let ((disp (%sub (%mul 8 (%cdr w)) BIAS)))
            (if a64 (a64-patch-state! t (%car w) disp) (put-word! t (%car w) disp 4))))
        (%load p 2))
      (if (%eq? (%load p 0) (quote kq_signal))
        (let ((disp (%mul 8 (%add (FAR-OVERFLOW) 1)))) (if a64 (a64-patch-state! t 44 disp) (put-word! t 25 disp 4)))
        0)
      (Compiled
        (Code (%load p 0) t (map (fn (c) (Reloc (%car c) #f (%cdr c) (if a64 0 -4) 0)) (%load p 3)) (quote ())
          (quote ()))
        (quote ()) (quote ())))))
(define (printed-for ms) (-> ((seq Compiled)) (seq Compiled))
  (let ((asked (marked (concat-map (fn (m) (map (fn (r) (%load r 2)) (%load (%load m 0) 2))) ms))))
    (map printed-code (keep (fn (p) (marked? asked (%load p 0))) (if (arm64?) (PRINTED) (app (ENTRIES) (PRINTED)))))))
(define (compiled-name m) (-> (Compiled) sym) (%load (%load m 0) 0))
(define (push-reloc by used r q0 q1)
  (-> ((Tab sym Compiled) (Tab sym int) Reloc (seq Compiled) (seq Compiled)) (pair (seq Compiled) (seq Compiled)))
  (fills used)
  (let* ((x (%load r 2)) (e (tab-get by x)))
    (if (if (pair? e) (not (pair? (tab-get used x))) #f)
      (if (%load r 1) (%cons q0 (%cons (%cdr e) q1)) (begin (tab-set used x 1) (%cons (%cons (%cdr e) q0) q1)))
      (%cons q0 q1))))
(define (rank-relocs by used rs q0 q1)
  (-> ((Tab sym Compiled) (Tab sym int) (seq Reloc) (seq Compiled) (seq Compiled)) (pair (seq Compiled) (seq Compiled)))
  (fills used)
  (if (pair? rs)
    (let ((p (push-reloc by used (%car rs) q0 q1))) (rank-relocs by used (%cdr rs) (%car p) (%cdr p)))
    (%cons q0 q1)))
(define (rank-bfs by used f0 b0 q1 seeds acc)
  (-> ((Tab sym Compiled) (Tab sym int) (seq Compiled) (seq Compiled) (seq Compiled) (seq Compiled) (seq Compiled))
    (seq Compiled))
  (fills used)
  (cond
    ((pair? f0)
     (let* ((m (%car f0)) (p (rank-relocs by used (%load (%load m 0) 2) b0 q1)))
       (rank-bfs by used (%cdr f0) (%car p) (%cdr p) seeds (%cons m acc))))
    ((pair? b0) (rank-bfs by used (rev b0) (quote ()) q1 seeds acc))
    ((pair? q1)
     (let* ((m (%car q1)) (x (compiled-name m)))
       (if (pair? (tab-get used x))
         (rank-bfs by used f0 b0 (%cdr q1) seeds acc)
         (begin (tab-set used x 1) (rank-bfs by used (list1 m) (quote ()) (%cdr q1) seeds acc)))))
    ((pair? seeds)
     (let* ((m (%car seeds)) (x (compiled-name m)))
       (if (pair? (tab-get used x))
         (rank-bfs by used f0 b0 q1 (%cdr seeds) acc)
         (begin (tab-set used x 1) (rank-bfs by used (list1 m) (quote ()) q1 (%cdr seeds) acc)))))
    (else (rev acc))))
(define (by-names by xs) (-> ((Tab sym Compiled) (seq sym)) (seq Compiled))
  (concat-map (fn (x) (let ((e (tab-get by x))) (if (pair? e) (list1 (%cdr e)) (quote ())))) xs))
(define (ranked-pick by used i) (-> ((Tab int Compiled) (Tab sym int) int) (seq Compiled))
  (fills used)
  (let ((e (tab-get by i)))
    (if (pair? e)
      (let* ((m (%cdr e)) (x (compiled-name m)))
        (if (pair? (tab-get used x)) (quote ()) (begin (tab-set used x 1) (list1 m))))
      (quote ()))))
(define (bfs-seeds by-name by-idx used) (-> ((Tab sym Compiled) (Tab int Compiled) (Tab sym int)) (seq Compiled))
  (fills used)
  (let ((rm (by-names by-name (quote (run-main)))))
    (if (pair? rm)
      (begin (tab-set used (quote run-main) 1) rm)
      (let ((km (by-names by-name (quote (kq.main)))))
        (if (pair? km) (begin (tab-set used (quote kq.main) 1) km) (ranked-pick by-idx used 0))))))
(define (in-rank ms ranks codes) (-> ((seq Compiled) (seq int) (seq sym)) (seq Compiled))
  (cond
    ((%null? ranks) ms)
    ((if (%eq (%car ranks) 0) (%null? (%cdr ranks)) #f) ms)
    (else
      (let* ((by-name (tab-new (len ms)))
             (by-idx (tab-new (len ms)))
             (used (tab-new (len ms)))
             (z (fold (fn (m i) (begin (tab-set by-name (compiled-name m) m) (tab-set by-idx i m) (%add i 1))) 0 ms))
             (first
               (if (%lt (%car ranks) 0)
                 (bfs-seeds by-name by-idx used)
                 (concat-map (fn (i) (ranked-pick by-idx used i)) ranks))))
        (rank-bfs by-name used first (quote ()) (quote ()) (app (by-names by-name codes) ms) (quote ()))))))
;; The unit's main runs once, before all else: it lies behind all else.
(define (main-last ms) (-> ((seq Compiled)) (seq Compiled)) (app (keep (fn (m) (not (main? m))) ms) (keep main? ms)))
(define (main? m) (-> (Compiled) truth) (%eq? (compiled-name m) (quote main)))
(define (aligned n) (-> (int) int) (if (arm64?) (%and (%add n 7) -8) (%and (%add n 3) -4)))
(define (placed-from ms at) (-> ((seq Compiled) int) (seq Placed))
  (if (pair? ms)
    (let* ((m (%car ms)) (here (if (jumped-to? (%load m 0)) at (aligned at))))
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
(define (a64-fits? bits n) (-> (int int) truth) (let ((m (%shl 1 (%sub bits 1)))) (if (%le (%sub 0 m) n) (%lt n m) #f)))
(define (a64-pc-fits? bits far) (-> (int int) truth) (if (%eq (%and far 3) 0) (a64-fits? bits (%shr far 2)) #f))
(define (a64-patch-pc! blob site insn far name bits shift keep) (-> (sym int int int sym int int int) int)
  (if (a64-pc-fits? bits far)
    (put-word! blob site (%or (%and insn keep) (%shl (%and (%shr far 2) (%sub (%shl 1 bits) 1)) shift)) 4)
    (fail (list (quote out-of-range) name))))
(define (a64-patch-adrp! blob site insn pc to name) (-> (sym int int int int sym) int)
  (let* ((page (%shr (%sub (%and to -4096) (%and pc -4096)) 12))
         (insn2 (a64-get32 blob (%add site 4)))
         (scale (case (%shr insn2 22) ((997 1013) 3) ((580) 0) (else -1))))
    (cond
      ((not (a64-fits? 21 page)) (fail (list (quote out-of-range) name)))
      ((if (%lt scale 0) #t (not (%eq (%and to (%sub (%shl 1 scale) 1)) 0))) (fail (list (quote bad-reloc) name)))
      (else
        (begin
          (put-word! blob site
            (%or (%and insn 2415919135) (%or (%shl (%and page 3) 29) (%shl (%and (%shr page 2) 524287) 5))) 4)
          (put-word! blob (%add site 4) (%or (%and insn2 4290774015) (%shl (%shr (%and to 4095) scale) 10)) 4))))))
(define (a64-patch-reloc! blob site pc to far name) (-> (sym int int int int sym) int)
  (let ((insn (a64-get32 blob site)))
    (cond
      ((%eq (%and (%shr insn 26) 31) 5) (a64-patch-pc! blob site insn far name 26 0 4227858432))
      ((%eq (%and (%shr insn 24) 251) 88) (a64-patch-pc! blob site insn far name 19 5 4278190111))
      ((%eq (%and (%shr insn 24) 159) 144) (a64-patch-adrp! blob site insn pc to name))
      (else (fail (list (quote bad-reloc) name))))))
(data (Veneers state) (Veneers (size int) (list (seq (pair int int)))))
(define (veneer-for vs to) (-> ((seq (pair int int)) int) int)
  (if (pair? vs) (if (%eq (%cdr (%car vs)) to) (%car (%car vs)) (veneer-for (%cdr vs) to)) 0))
(define (a64-veneers-relocs bytes at base rs where vtab vlist vn)
  (-> (sym int int (seq Reloc) (Tab sym int) (Tab sym int) (seq (pair int int)) int) Veneers)
  (fills vtab)
  (if (pair? rs)
    (let ((r (%car rs)))
      (if (%load r 1)
        (a64-veneers-relocs bytes at base (%cdr rs) where vtab vlist vn)
        (let* ((site (%add at (%load r 0))) (insn (a64-get32 bytes (%load r 0))))
          (if (%eq (%and (%shr insn 26) 31) 5)
            (let* ((pc (%add base site)) (to (place-asked where r)) (far (%sub to pc)))
              (if (a64-pc-fits? 26 far)
                (a64-veneers-relocs bytes at base (%cdr rs) where vtab vlist vn)
                (let ((has (if (%eq (%load r 3) 0) (pair? (tab-get vtab (%load r 2))) (%lt 0 (veneer-for vlist to)))))
                  (if has
                    (a64-veneers-relocs bytes at base (%cdr rs) where vtab vlist vn)
                    (begin
                      (if (%eq (%load r 3) 0) (tab-set vtab (%load r 2) (%add base vn)) 0)
                      (a64-veneers-relocs bytes at base (%cdr rs) where vtab (%cons (%cons vn to) vlist)
                        (%add vn 16)))))))
            (a64-veneers-relocs bytes at base (%cdr rs) where vtab vlist vn)))))
    (Veneers vn vlist)))
(define (a64-veneers ps where base vn vtab vlist)
  (-> ((seq Placed) (Tab sym int) int int (Tab sym int) (seq (pair int int))) Veneers)
  (fills vtab)
  (if (pair? ps)
    (let* ((p (%car ps))
           (c (%load p 0))
           (res (a64-veneers-relocs (%load c 1) (%load p 1) base (%load c 2) where vtab vlist vn)))
      (a64-veneers (%cdr ps) where base (%load res 0) vtab (%load res 1)))
    (Veneers vn vlist)))
(define (a64-branch-to vtab vlist blob site pc to r) (-> ((Tab sym int) (seq (pair int int)) sym int int int Reloc) int)
  (let* ((insn (a64-get32 blob site))
         (far (%sub to pc))
         (to2
           (if (%eq (%and (%shr insn 26) 31) 5)
             (if (a64-pc-fits? 26 far)
               to
               (if (%eq (%load r 3) 0) (place-named vtab (%load r 2)) (%add (%sub pc site) (veneer-for vlist to))))
             to)))
    (a64-patch-reloc! blob site pc to2 (%sub to2 pc) (%load r 2))))
(define (poured! blob where base vtab vlist p)
  (-> (sym (Tab sym int) int (Tab sym int) (seq (pair int int)) Placed) int)
  (let* ((c (%load p 0)) (bytes (%load c 1)) (at (%load p 1)))
    (begin
      (move-bytes! bytes 0 blob at (%byte-len bytes))
      (each
        (fn (r)
          (let* ((site (%add at (%load r 0))) (to (place-asked where r)))
            (if (%load r 1)
              (put-word! blob site to (if (arm64?) 8 (place-bytes (%load r 3))))
              (let ((pc (%add base site)))
                (if (arm64?)
                  (a64-branch-to vtab vlist blob site pc to r)
                  (let ((far (%sub to pc)))
                    (if (fits-32? far) (put-word! blob site far 4) (fail (list (quote out-of-range) (%load r 2))))))))))
        (%load c 2)))))
(define (print-literal? r to) (-> (Reloc int) truth) (if (%load r 1) (%eq (%and to 1) 1) #f))
(define (literals ps where) (-> ((seq Placed) (Tab sym int)) (seq (pair int int)))
  (concat-map
    (fn (p)
      (concat-map
        (fn (r)
          (let ((to (place-asked where r)))
            (if (print-literal? r to) (list1 (%cons (%add (%load p 1) (%load r 0)) (%sub to 1))) (quote ()))))
        (%load (%load p 0) 2)))
    ps))
(define (place-asked where r) (-> ((Tab sym int) Reloc) int) (%add (place-named where (%load r 2)) (%load r 3)))
(define (linked-unit ms syms base ranks codes) (-> ((seq Compiled) (seq Term) int (seq int) (seq sym)) Linked)
  (let* ((where (tab-new (%add (len ms) (%add (len syms) 16))))
         (from (%add STUB (%mul STUB (len SHIMS))))
         (ps (placed-from (main-last (in-rank (main-last (app ms (printed-for ms))) ranks codes)) from)))
    (begin
      (each (fn (s) (begin (tab-set where (name-in-term (kid s 0)) (int-in-term (kid s 1))) 0)) syms)
      (shims-at where SHIMS (%add base STUB))
      (each (fn (p) (begin (tab-set where (%load (%load p 0) 0) (%add base (%load p 1))) 0)) ps)
      (let* ((end0 (blob-size ps from))
             (vtab (tab-new 32))
             (vs
               (if (arm64?)
                 (a64-veneers ps where base (%and (%add end0 7) -8) vtab (quote ()))
                 (Veneers end0 (quote ()))))
             (blob (%bytes-new (%load vs 0))))
        (begin
          (each (fn (p) (poured! blob where base vtab (%load vs 1) p)) ps)
          (each
            (fn (v)
              (let ((off (%car v)) (to (%cdr v)))
                (begin
                  (put-word! blob off 1476395088 4)
                  (put-word! blob (%add off 4) 3592356352 4)
                  (put-word! blob (%add off 8) to 8))))
            (%load vs 1))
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
(define (names-row xs) (-> ((seq sym)) PrintNames)
  (if (pair? xs) (InNames (block-from xs)) (InNames (block-from (list1 "")))))
(data (PrintNames bare) (InNames (words (block (rest sym)))))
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
                (fn (r)
                  (say-num! o
                    (%add (%mul 32 (%load r 0))
                      (%add (%mul 4 (%load r 4)) (if (%load r 1) (if (bare-place? (%load r 3)) 2 1) 0)))))
                (%load c 2)))))
        ps)
      (%slice (%load o 0) 0 (%load o 2)))))
(define (code-place where base c) (list (kid c 0) (%sub (place-named where (name-in-term (kid c 1))) base)))
(define (export-row where r)
  (if (%eq? (kid r 1) (quote const))
    r
    (let* ((label (name-in-term (kid r 2)))
           (at
             (case (kid r 1)
               ((fn) (list (place-named where (fobj-name label)) (place-named where label)))
               ((helper) (place-named where label))
               (else (place-named where (gsym label))))))
      (%cons (kid r 0) (%cons (kid r 1) (%cons at (kids-from r 2)))))))
