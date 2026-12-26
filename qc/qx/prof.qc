(define (tab) (text (quote (9))))
(data (HitSlots bare) (HitWords (words (block (rest (or nil (pair int int)))))))
(data (HitTable bare) (HitsIn (words (block int HitSlots))))
(data (SumSlots bare) (SumWords (words (block (rest (or nil (pair sym int)))))))
(data (SumTable bare) (SumsIn (words (block int SumSlots))))
(data (TwoSlots bare) (TwoWords (words (block (rest (or nil (pair (pair sym (pair sym nil)) int)))))))
(data (TwoTable bare) (TwosIn (words (block int TwoSlots))))
(data CgFile (CgFile (total int) (rows (seq (pair sym (pair int (pair int nil))))) (hot HitTable) (vias (seq Via))))
(data Via (Via (at int) (callee sym) (to int) (runs int) (ir int)))
(data FaultSums (FaultSums (by SumTable) (fns TwoTable)))
(define (prof-report x) (case (kid x 0) ((steps) (prof-steps x)) ((rounds) (prof-rounds x)) (else (prof-whole x))))
(define (prof-whole x)
  (let ((img (kid x 1)))
    (say-image (int-in (kid x 0)) (map-vec (lines-of (read-text (%symcat (%sys-text img) ".map"))))
      (map (fn (i) (place-of (%sys-text i))) (kid x 6)) (texts-in (kid x 2)) (kid x 3) (texts-in (kid x 4)) (kid x 5)
      (%sys-text img))))
(define (tally rows) (tbl-tally rows tbl-term-hash tbl-equal?))
(define (tally-ints rows) (-> ((seq (pair int int))) HitTable) (tbl-tally rows tbl-id-hash tbl-id-eq))
(define (hits t k) (int-in (tbl-get t k 0)))
(define (hit-rows t) (map (fn (k) (%cons k (hits t k))) (tbl-keys t)))
(define (cg-hits r) (match r ((CgFile _ _ mine _) (hit-rows mine))))
(define (say-image n m places cgs deep? names lua img)
  (let* ((each-rows
           (map
             (fn (cg)
               (if (%eq? cg "")
                 (CgFile 0 (quote ()) (tally-ints (quote ())) (quote ()))
                 (cg-file cg m (code-start places))))
             cgs))
         (hot (tally-ints (concat (map cg-hits each-rows))))
         (hl (hot-list m hot))
         (sums
           (by-name
             (sort-by-name (app (hot-rows hl) (concat (map (fn (r) (match r ((CgFile _ rows _ _) rows))) each-rows))))
             (quote ()))))
    (begin
      (say-rows sums n)
      (say-kinds sums)
      (say-ops m hl (sum-counts sums 0))
      (if deep?
        (begin
          (say-lines m hl (concat (map (fn (r) (match r ((CgFile _ _ _ vs) vs))) each-rows)) img names
            (sum-counts sums 0))
          (say-allocs m hot)
          (say-faults hot hl places sums)
          (say-hot hl places sums)
          (say-board (fault-sums m places hot each-rows) names lua))
        0)
      (map (fn (r) (match r ((CgFile total _ _ _) (list total)))) each-rows))))
(define (ALLOC-OPS) (quote ("%cons" "closure" "%alloc" "%copy" "%grown" "%symcat" "%slice" "%bytes-new")))
(define (say-allocs m hot)
  (let* ((a (%car (%cdr m)))
         (fs (%car (%cdr (%cdr m))))
         (ops (%car (%cdr (%cdr (%cdr m)))))
         (sites
           (keep
             (fn (i)
               (if (< 0 (hits hot (%load a i))) (any? (fn (o) (%eq? o (%sys-text (%load ops i)))) (ALLOC-OPS)) #f))
             (range 0 (%car m))))
         (by-op (tally (map (fn (i) (%cons (%sys-text (%load ops i)) (hits hot (%load a i)))) sites)))
         (by-fn
           (tally (map (fn (i) (%cons (list (%sys-text (%load ops i)) (%load fs i)) (hits hot (%load a i)))) sites))))
    (begin
      (err (list "allocations by site (times run; most in)"))
      (let ((rows
              (map
                (fn (k)
                  (list (%sys-text (kid k 0)) (int-in (tbl-get-by by-fn k 0 tbl-term-hash tbl-equal?))
                    (%sys-text (kid k 1))))
                (tbl-keys by-fn))))
        (begin
          (each
            (fn (op)
              (err
                (list (pad 14 (itos (int-in (tbl-get-by by-op op 0 tbl-term-hash tbl-equal?)))) "  " op
                  (worst-in op rows))))
            (map (fn (k) (%sys-text k)) (tbl-keys by-op)))
          (each (fn (r) (err (list (pad 14 (itos (%car (%cdr r)))) "  " (%car r) " in " (%car (%cdr (%cdr r))))))
            (take (sort-by-count rows) 15)))))))
(data CgSeen
  (CgSeen (names (seq (pair int sym))) (own (seq (pair int int))) (calls (seq (pair int int))) (at (seq (pair int int)))
    (vias (seq RawVia))))
(data RawVia (RawVia (at int) (fn int) (to int) (runs int) (ir int)))
(define (code-start places)
  (if (%null? places) (fail "no image to profile") (lowest-start (%cdr places) (start-of (%car places)))))
(define (lowest-start ps best)
  (if (%null? ps) best (lowest-start (%cdr ps) (let ((a (start-of (%car ps)))) (if (< a best) a best)))))
(define (cg-file cg m base)
  (let* ((text (read-text cg)) (ls (lines-of text)) (k (+ 1 (max-id ls 0))) (j (%find text "summary: " 0)))
    (begin
      (remove-file cg)
      (match (cg-walk ls (CgSeen (quote ()) (quote ()) (quote ()) (quote ()) (quote ())) 0 0 0 0 m base)
        ((CgSeen names own calls at vias)
         (let ((nt (tbl-of names)))
           (CgFile (if (< j 0) 0 (dec text (+ j 9) 0)) (cg-rows nt (tally-ints own) (tally-ints calls) 0 k (quote ()))
             (tally-ints at)
             (map
               (fn (v)
                 (match v ((RawVia p f to n ir) (Via p (if (< to base) (tbl-get nt f "") (name-at to m "")) to n ir))))
               vias))))))))
(define (max-id ls m)
  (if (%null? ls)
    m
    (let ((l (%car ls)))
      (max-id (%cdr ls)
        (cond ((starts? "fn=(" l) (max m (dec l 4 0))) ((starts? "cfn=(" l) (max m (dec l 5 0))) (else m))))))
(define (max a b) (if (< a b) b a))
(define (KINDS)
  (quote (("collector, mix thread: no garbage made in a loop, then a cheaper collector" "qc gc-" "qc heap-")
          ("QC work, mix thread: P1 removes the interpreter's own steps" "qc "))))
(define (kind-of nm ks)
  (if (%null? ks) "other" (if (any? (fn (p) (starts? p nm)) (%cdr (%car ks))) (%car (%car ks)) (kind-of nm (%cdr ks)))))
(define (say-kinds rows)
  (begin
    (err (list "by kind of cost (owner: what removes it)"))
    (say-rows
      (by-name (sort-by-name (map (fn (r) (list (kind-of (%sys-text (%car r)) (KINDS)) (%car (%cdr r)) 0)) rows))
        (quote ()))
      9)))
(define (vec-of xs) (fill-list (%alloc (len-from xs 0)) xs 0))
(define (map-vec ls)
  (let ((rows (map-rows ls)))
    (list (len-from rows 0) (vec-of (map (fn (r) (match r ((MapRow a _ _ _) a))) rows))
      (vec-of (map (fn (r) (match r ((MapRow _ f _ _) f))) rows))
      (vec-of (map (fn (r) (match r ((MapRow _ _ op _) op))) rows))
      (vec-of (map (fn (r) (match r ((MapRow _ _ _ nm) nm))) rows)))))
(data MapRow (MapRow (at int) (name sym) (op sym) (let-name sym)))
(define (map-rows ls) (map map-row (keep (fn (l) (%le 0 (%find l " " 0))) ls)))
(define (map-row l)
  (let* ((sp (%find l " " 0))
         (sp2 (%find l " " (+ sp 1)))
         (end (%byte-len l))
         (sp3 (if (< sp2 0) -1 (%find l " " (+ sp2 1)))))
    (MapRow (hex l 0 sp 0) (%slice l (+ sp 1) (if (< sp2 0) end sp2))
      (if (< sp2 0) "body" (%slice l (+ sp2 1) (if (< sp3 0) end sp3))) (if (< sp3 0) "" (%slice l (+ sp3 1) end)))))
(define (hex s i n acc)
  (if (< i n) (let ((c (%symbyte s i))) (hex s (+ i 1) n (+ (* 16 acc) (if (< c 58) (- c 48) (- c 87))))) acc))
(define (below a x lo hi)
  (if (< (+ lo 1) hi) (let ((mid (/ (+ lo hi) 2))) (if (< x (%load a mid)) (below a x lo mid) (below a x mid hi))) lo))
(define (machine-name nm m)
  (if (starts? "0x" nm)
    (let ((q (%find nm (text (quote (39))) 0))) (name-at (hex nm 2 (if (< q 0) (%byte-len nm) q) 0) m nm))
    nm))
(define (name-at x0 m nm)
  (let ((a (%car (%cdr m))) (x (int-in x0)))
    (if (if (< 0 (%car m)) (< x (load-at a 0)) #t)
      nm
      (let* ((s (%sys-text (%load (%car (%cdr (%cdr m))) (below a x 0 (%car m))))) (p (%find s (text (quote (37))) 0)))
        (%symcat "qc " (if (< p 0) s (%slice s 0 p)))))))
(define (cg-named l k m seen)
  (let ((e (%find l ")" k)))
    (if (< (+ e 1) (%byte-len l))
      (match seen
        ((CgSeen names own calls at vias)
         (let ((nm (%slice l (+ e 2) (%byte-len l))))
           (CgSeen (%cons (%cons (dec l k 0) (machine-name nm m)) names) own calls at vias))))
      seen)))
(define (cg-called seen f n)
  (match seen ((CgSeen names own calls at vias) (CgSeen names own (%cons (%cons f n) calls) at vias))))
(define (cg-via seen p f to base ir)
  (match seen
    ((CgSeen names own calls at vias)
     (if (< p base)
       seen
       (CgSeen names own calls at (%cons (RawVia p f to (if (pair? calls) (%cdr (%car calls)) 0) ir) vias))))))
(define (cg-cost seen f p base ir)
  (match seen
    ((CgSeen names own calls at vias)
     (if (< p base)
       (CgSeen names (%cons (%cons f ir) own) calls at vias)
       (CgSeen names own calls (%cons (%cons p ir) at) vias)))))
(define (cost-line? c) (if (if (< 47 c) (< c 58) #f) #t (if (= c 43) #t (if (= c 45) #t (= c 42)))))
(define (cg-walk ls seen fn cfn incall pos m base)
  (if (%null? ls)
    seen
    (let* ((l (%car ls)) (rest (%cdr ls)))
      (cond
        ((starts? "fn=(" l) (cg-walk rest (cg-named l 4 m seen) (dec l 4 0) cfn incall pos m base))
        ((starts? "cfn=(" l) (cg-walk rest (cg-named l 5 m seen) fn (dec l 5 0) incall pos m base))
        ((starts? "calls=" l)
         (cg-walk rest (cg-called seen cfn (dec l 6 0)) fn cfn
           (cg-pos (%slice l (+ 1 (%find l " " 6)) (%byte-len l)) pos) pos m base))
        ((starts? "jump=" l)
         (cg-walk rest (cg-called seen -1 (dec l 5 0)) fn -1 (cg-pos (%slice l (+ 1 (%find l " " 0)) (%byte-len l)) pos)
           pos m base))
        ((if (< 0 (%byte-len l)) (cost-line? (%symbyte l 0)) #f)
         (let ((p (cg-pos l pos)))
           (cg-walk rest
             (if (< 0 incall)
               (cg-via seen p cfn incall base (if (< cfn 0) 0 (dec l (+ 1 (%find l " " 0)) 0)))
               (cg-cost seen fn p base (dec l (+ 1 (%find l " " 0)) 0)))
             fn cfn 0 (if (< 0 incall) pos p) m base)))
        (else (cg-walk rest seen fn cfn incall pos m base))))))
(define (cg-pos l pos)
  (let ((c (%symbyte l 0)) (sp (%find l " " 0)))
    (cond
      ((= c 42) pos)
      ((= c 43) (+ pos (dec l 1 0)))
      ((= c 45) (- pos (dec l 1 0)))
      ((starts? "0x" l) (hex l 2 (if (< sp 0) (%byte-len l) sp) 0))
      (else pos))))
(define (place-of img) (let ((s (read-text img))) (list (code-base s) (page-end 88) img)))
(define (place-at a places) (last-place (int-in a) (list 0 0 "") places))
(define (last-place a best places)
  (if (%null? places) best (last-place a (if (< a (start-of (%car places))) best (%car places)) (%cdr places))))
(define (start-of place) (int-in (kid place 0)))
(define (vma-of place) (- (start-of place) (int-in (kid place 1))))
(define (elf-disasm-hdr addr size) (-> (int int) sym)
  (let ((b (%bytes-new 280)))
    (begin
      (%put32 b 0 1179403647)
      (%put32 b 4 65794)
      (%put32 b 16 (if ON-ARM64 (+ 2 (* 183 65536)) (+ 2 (* 62 65536))))
      (%put32 b 20 1)
      (%put64 b 24 addr)
      (%put64 b 40 88)
      (%put32 b 52 64)
      (%put32 b 56 (* 64 65536))
      (%put32 b 60 (+ 3 (* 2 65536)))
      (%put32 b 64 1702112768)
      (%put32 b 68 771781752)
      (%put32 b 72 1953720435)
      (%put32 b 76 1650553970)
      (%put32 b 152 1)
      (%put32 b 156 1)
      (%put64 b 160 6)
      (%put64 b 168 addr)
      (%put64 b 176 280)
      (%put64 b 184 size)
      (%put64 b 200 4)
      (%put32 b 216 7)
      (%put32 b 220 3)
      (%put64 b 240 64)
      (%put64 b 248 17)
      (%put64 b 264 1)
      b)))
(define (mac-disassembled place from to) (-> ((seq (or int sym)) int int) sym)
  (let* ((s (read-text (text-in place 2)))
         (hdr (int-in (kid place 1)))
         (codes (le-word s 16))
         (end (if (< 0 codes) (min-int (%byte-len s) (+ hdr codes)) (%byte-len s)))
         (code (%slice s hdr end))
         (tmp (cat (list "/tmp/qx-dis-" (itos (%hash (text-in place 2))) "-" (process-number) ".elf")))
         (_ (%sys-write tmp (%symcat (elf-disasm-hdr (start-of place) (%byte-len code)) code)))
         (r
           (ran-one
             (app (list "objdump" "-D" (%symcat "--start-address=0x" (hexs from)))
               (app (if (= to 0) (quote ()) (list (%symcat "--stop-address=0x" (hexs to)))) (list tmp)))
             (HANG-MS))))
    (begin (remove-file tmp) (out-of r))))
(define (disassembled place from to) (-> ((seq (or int sym)) int int) sym)
  (if ON-MAC
    (mac-disassembled place from to)
    (out-of
      (ran-one
        (app
          (list "objdump" "-D" "-b" "binary" "-m" (if ON-ARM64 "aarch64" "i386:x86-64")
            (%symcat "--adjust-vma=0x" (hexs (vma-of place))) (%symcat "--start-address=0x" (hexs from)))
          (app (if (= to 0) (quote ()) (list (%symcat "--stop-address=0x" (hexs to)))) (list (text-in place 2))))
        (HANG-MS)))))
(define (hot-list m hot)
  (let* ((a (%car (%cdr m))) (n (%car m)))
    (list (vec-of (app (map (fn (i) (name-at (%load a i) m "?")) (range 0 n)) (list "other code"))) n
      (map
        (fn (x0)
          (let ((x (int-in x0))) (list (if (if (< 0 n) (< x (load-at a 0)) #t) n (below a x 0 n)) (hits hot x) x)))
        (tbl-keys hot)))))
(define (hits-by-place hl) (tally-ints (map (fn (h) (%cons (%car h) (%car (%cdr h)))) (%car (%cdr (%cdr hl))))))
(define (hot-rows hl)
  (let ((nv (%car hl)) (n (%car (%cdr hl))) (v (hits-by-place hl)))
    (keep (fn (r) (< 0 (%car (%cdr r)))) (map (fn (i) (list (%load nv i) (hits v i) 0)) (range 0 (+ n 1))))))
(define (say-ops m hl total)
  (let* ((ops (%car (%cdr (%cdr (%cdr m)))))
         (n (int-in (%car m)))
         (v (hits-by-place hl))
         (run (keep (fn (i) (< 0 (hits v i))) (range 0 (+ n 1))))
         (op-at (fn (i) (%sys-text (if (< i n) (%load ops i) "other code"))))
         (by-op (tally (map (fn (i) (%cons (op-at i) (hits v i))) run)))
         (by-fn (tally (map (fn (i) (%cons (list (op-at i) (%load (%car hl) i)) (hits v i))) run))))
    (begin
      (err (list "by QC op of the printed code (instructions run, share of the whole run, where most)"))
      (let ((fns
              (map
                (fn (k)
                  (list (%sys-text (kid k 0)) (int-in (tbl-get-by by-fn k 0 tbl-term-hash tbl-equal?))
                    (%sys-text (kid k 1))))
                (tbl-keys by-fn))))
        (each
          (fn (op)
            (let ((c (int-in (tbl-get-by by-op op 0 tbl-term-hash tbl-equal?))))
              (err
                (list (pad 14 (itos c)) " " (pad 5 (tenths (/ (* 1000 c) (if (= total 0) 1 total)))) "%  " op
                  (worst-in op fns)))))
          (take
            (msort
              (fn (a b)
                (not
                  (< (int-in (tbl-get-by by-op a 0 tbl-term-hash tbl-equal?))
                    (int-in (tbl-get-by by-op b 0 tbl-term-hash tbl-equal?)))))
              (map (fn (k) (%sys-text k)) (tbl-keys by-op)))
            15))))))
(define (MECHS)
  (quote (("tag check: a boxed value's tag tested at run time (mix: prove the type; printer: unboxed values)"
            "shr    $0x30" "$0xfff")
          ("kind check: a block header read to test its kind (mix: prove the kind at the edge)" "$0xff,")
          ("call into Rust from printed code (printer: print the op inline)" "call   *")
          ("stack slot load or store (printer: keep values in registers)" "(%rsp")
          ("heap frame load or store (printer and mix: frames in registers, closures without frames)" "(%r15")
          ("branch" "j")
          ("work" ""))))
(define (mech-of asm ms)
  (if (%null? (%cdr ms))
    (%car (%car ms))
    (if (any? (fn (p) (has-text? p asm)) (%cdr (%car ms))) (%car (%car ms)) (mech-of asm (%cdr ms)))))
(define (say-faults hot hl places sums)
  (let* ((fns (take (keep (fn (s) (starts? "qc " (%sys-text (%car s)))) (sort-by-count sums)) 12))
         (rows (concat (map (fn (s) (fn-mechs (%sys-text (%car s)) hl hot places)) fns)))
         (total (sum-counts sums 0)))
    (if (%null? rows)
      0
      (begin
        (err
          (list
            "VM faults in the 12 hottest QC functions, by machine instruction pattern (times run x instructions, share \
             of the whole run, owner)"))
        (each
          (fn (r)
            (err
              (list (pad 14 (itos (%car (%cdr r)))) " "
                (pad 5 (tenths (/ (* 1000 (int-in (%car (%cdr r)))) (if (= total 0) 1 total)))) "%  " (%car r)
                (worst-in (%car r) rows))))
          (sort-by-count (by-name (sort-by-name (map (fn (r) (list (%car r) (%car (%cdr r)) 0)) rows)) (quote ()))))))))
(define (worst-in m rows)
  (let ((mine (sort-by-count (keep (fn (r) (%eq? (%car r) m)) rows))))
    (if (%null? mine)
      ""
      (cat
        (list "; most in " (%car (%cdr (%cdr (%car mine))))
          (if (%null? (%cdr mine)) "" (%symcat ", " (%sys-text (%car (%cdr (%cdr (%car (%cdr mine)))))))))))))
(define (fn-mechs name hl hot places)
  (let ((mine
          (map (fn (h) (%car (%cdr (%cdr h))))
            (keep (fn (h) (%eq? (%load (%car hl) (%car h)) name)) (%car (%cdr (%cdr hl)))))))
    (concat
      (map (fn (p) (place-mechs name (keep (fn (a) (= (start-of p) (start-of (place-at a places)))) mine) hot p))
        places))))
(define (place-mechs name mine hot p)
  (begin
    (if (%null? mine)
      (quote ())
      (let ((asm (disassembled p (fold-min mine) (+ 1 (fold-max mine)))))
        (let ((ms
                (keep (fn (x) (< 0 (int-in (%car (%cdr x)))))
                  (map
                    (fn (l)
                      (let ((c (%find l ":" 0)))
                        (if (< c 0)
                          (list "work" 0 name)
                          (list (mech-of (asm-of l) (MECHS))
                            (int-in
                              (tbl-get hot (hex (trim-left l) 0 (- (%byte-len (trim-left l)) (- (%byte-len l) c)) 0) 0))
                            name))))
                    (lines-of asm)))))
          (map (fn (r) (list (%car r) (%car (%cdr r)) name))
            (by-name (sort-by-name (map (fn (x) (list (%car x) (%car (%cdr x)) 0)) ms)) (quote ()))))))))
(define (say-hot hl places sums)
  (each (fn (s) (hot-fn (%sys-text (%car s)) hl places))
    (take (keep (fn (s) (starts? "qc " (%sys-text (%car s)))) (sort-by-count sums)) 3)))
(define (hot-fn name hl places)
  (let* ((mine
           (msort (fn (x y) (not (< (%car (%cdr (%cdr y))) (%car (%cdr (%cdr x))))))
             (keep (fn (h) (%eq? (%load (%car hl) (%car h)) name)) (%car (%cdr (%cdr hl))))))
         (blocks
           (take
             (msort (fn (x y) (not (< (block-cost x) (block-cost y))))
               (concat
                 (map
                   (fn (p)
                     (blocks-of
                       (keep (fn (h) (= (start-of p) (start-of (place-at (%car (%cdr (%cdr h))) places)))) mine)
                       (quote ())))
                   places)))
             3)))
    (each (fn (bk) (say-block name bk places)) blocks)))
(define (block-cost bk) (* (int-in (%car bk)) (%car (%cdr (%cdr (%cdr bk))))))
(define (blocks-of hs acc)
  (if (%null? hs)
    acc
    (let ((h (%car hs)))
      (if (if (%null? acc) #f (= (int-in (%car (%car acc))) (int-in (%car (%cdr h)))))
        (let ((bk (%car acc)))
          (blocks-of (%cdr hs)
            (%cons
              (list (%car bk) (%car (%cdr bk)) (%car (%cdr (%cdr h))) (+ 1 (%car (%cdr (%cdr (%cdr bk)))))
                (%cons (%car (%cdr (%cdr h))) (%car (%cdr (%cdr (%cdr (%cdr bk)))))))
              (%cdr acc))))
        (blocks-of (%cdr hs)
          (%cons (list (%car (%cdr h)) (%car (%cdr (%cdr h))) (%car (%cdr (%cdr h))) 1 (list (%car (%cdr (%cdr h)))))
            acc))))))
(define (say-block name bk places)
  (let ((lo (%car (%cdr bk))) (hi (%car (%cdr (%cdr bk)))))
    (let ((asm (disassembled (place-at lo places) lo (+ hi 1))))
      (begin
        (err
          (list name ": block at " (hexs lo) " ran " (itos (%car bk)) " times, " (itos (%car (%cdr (%cdr (%cdr bk)))))
            " instructions, " (itos (block-cost bk)) " in all"))
        (each
          (fn (l)
            (let ((c (%find l ":" 0)))
              (if (< c 0)
                0
                (if
                  (mem? (hex (trim-left l) 0 (- (%byte-len (trim-left l)) (- (%byte-len l) c)) 0)
                    (%car (%cdr (%cdr (%cdr (%cdr bk))))))
                  (err (list "    " (asm-of l)))
                  0))))
          (lines-of asm))))))
(define (trim-left l) (let loop ((i 0)) (if (= (%symbyte l i) 32) (loop (+ i 1)) (%slice l i (%byte-len l)))))
(define (asm-of l) (-> (sym) sym)
  (let* ((t1 (%find l (tab) 0)) (t2 (if (< t1 0) -1 (%find l (tab) (+ t1 1)))))
    (cond
      ((not (< t2 0)) (%slice l (+ t2 1) (%byte-len l)))
      ((not (< t1 0)) (%slice l (+ t1 1) (%byte-len l)))
      (else l))))
(define (cg-rows names own calls i k acc)
  (if (< i k)
    (cg-rows names own calls (+ i 1) k
      (if (< 0 (+ (hits own i) (hits calls i)))
        (%cons (list (tbl-get names i "") (hits own i) (hits calls i)) acc)
        acc))
    acc))
(define (FAULTS)
  (quote (("collector" "collector work: marking, sweeping and finding free lines"
            "no garbage made in a loop; then a cheaper collector" "heap")
          ("root-frame" "GC root frame: clearing, saving and restoring shadow-stack slots on every call"
            "only a value live across an allocation that can collect needs a root slot" "printer")
          ("call" "call and return of a QC function: argument moves, entry, exit"
            "a call to a small known function is inlined by P1 (projections only)" "mix")
          ("tag" "tag test of a boxed value whose kind the code could know"
            "facts, not checks: prove the type once at the edge" "mix")
          ("kind" "block header read to test a kind" "facts, not checks: prove the kind at the edge" "mix")
          ("spill" "stack slot load or store" "keep values in registers" "printer")
          ("heap-frame" "load or store of a frame kept on the heap" "frames that never leave a call live in registers"
            "printer")
          ("rust-call" "call from printed code into a Rust op" "every QC op printed inline" "printer")
          ("alloc" "inline allocation (%cons, %alloc, closure, %symcat)"
            "no allocation in a loop for a value that does not escape" "heap")
          ("load" "%load and %car/%cdr of a field" "a load with a known base and offset is folded or kept in a register"
            "mix")
          ("store" "%store of a field" "a store to a record that does not escape is removed" "mix")
          ("compare" "compare and branch" "a compare with a known answer is folded" "mix")
          ("arith" "arithmetic and other work" "" "mix")
          ("rust-alloc" "allocation in Rust (mem, malloc)" "allocation inlined in the printed code" "printer")
          ("rust-op" "work inside Rust ops" "every QC op printed inline, no call into Rust" "printer")
          ("other" "other code (startup, libc)" "" "printer"))))
(define (fault-key nm op asm)
  (cond
    ((if (starts? "qc gc-" nm) #t (starts? "qc heap-" nm)) "collector")
    ((%eq? op "frame") "root-frame")
    ((if (has-text? "shr    $0x30" asm) #t (has-text? "$0xfff" asm)) "tag")
    ((has-text? "$0xff," asm) "kind")
    ((has-text? "call   *" asm) "rust-call")
    ((has-text? "(%rsp" asm) "spill")
    ((has-text? "(%r15" asm) "heap-frame")
    (else (op-key op))))
(define (op-key op)
  (case op
    ((call return body) "call")
    ((%cons %alloc %copy %grown closure %symcat %slice %bytes-new) "alloc")
    ((%load %car %cdr) "load")
    ((%store) "store")
    ((%eq? %eq %lt %le %null? %kindeq %feq %flt %fle) "compare")
    (else "arith")))
(define (rust-key nm)
  (let ((k (kind-of nm (KINDS))))
    (cond
      ((starts? "allocation" k) "rust-alloc")
      ((starts? "Rust op" k) "rust-op")
      ((starts? "collector" k) "collector")
      (else "other"))))
(define (fault-table m places hot) (tbl-of (concat (map (fn (p) (fault-rows m p hot)) places))))
(define (fault-rows m place hot)
  (let ((t (disassembled place (start-of place) 0)))
    (let loop ((i 0) (acc (quote ())))
      (let ((e (%find t (nl) i)))
        (if (< e 0)
          acc
          (let* ((s (past-char t i 32)) (c (%find t ":" s)) (a (if (if (< c 0) #f (< c e)) (hex t s c 0) -1)))
            (loop (+ e 1)
              (if (if (< a 0) #f (< 0 (hits hot a)))
                (%cons (%cons a (fault-key (name-at a m "?") (op-of m a) (asm-of (%slice t i e)))) acc)
                acc))))))))
(define (op-of m a)
  (let* ((n (int-in (%car m))) (at (%car (%cdr m))))
    (if (if (< 0 n) (< a (int-in (load-at at 0))) #t)
      "body"
      (%sys-text (%load (%car (%cdr (%cdr (%cdr m)))) (below at a 0 n))))))
(define (fault-sums m places hot each-rows) (map (fn (r) (faults-in (fault-triples m places hot r))) each-rows))
(define (fault-triples m places hot r)
  (let ((keys (fault-table m places hot)))
    (match r
      ((CgFile _ rows mine _)
       (app
         (map (fn (a) (list (%sys-text (tbl-get keys a "arith")) (name-at a m "other code") (hits mine a)))
           (tbl-keys mine))
         (map (fn (row) (list (rust-key (%sys-text (%car row))) (%sys-text (%car row)) (%car (%cdr row)))) rows))))))
(define (faults-in fs)
  (FaultSums (tally (map (fn (f) (%cons (%car f) (%car (%cdr (%cdr f))))) fs))
    (tally (map (fn (f) (%cons (list (%car f) (%car (%cdr f))) (%car (%cdr (%cdr f))))) fs))))
(define (fault-of s k) (match s ((FaultSums by _) (int-in (tget by k)))))
(define (tget t k) (tbl-get-by t k 0 tbl-term-hash tbl-equal?))
(define (say-board sums names lua)
  (let* ((total (fold-sum (map (fn (s) (fold-sum (map (fn (f) (fault-of s (%car f))) (FAULTS)))) sums)))
         (rows
           (msort (fn (a b) (not (< (%car (%cdr a)) (%car (%cdr b)))))
             (map (fn (f) (list f (fold-sum (map (fn (s) (fault-of s (%car f))) sums)))) (FAULTS)))))
    (begin
      (err
        (list "VM faults by kind over " (itos (len-from sums 0))
          " programs (instructions; per program: this kind alone as a multiple of the whole lua5.4 run; principle; \
           owner)"))
      (each
        (fn (r)
          (let ((f (%car r)) (c (%car (%cdr r))))
            (if (< 0 c)
              (begin
                (err
                  (list (pad 14 (itos c)) " " (pad 5 (tenths (/ (* 1000 c) (if (= total 0) 1 total)))) "%  "
                    (%sys-text (kid f 1)) " [" (%sys-text (kid f 3)) "]"))
                (if (< 0 (%byte-len (%sys-text (kid f 2))))
                  (err (list "                      rule: " (%sys-text (kid f 2))))
                  0)
                (err (list "                      " (cat (per-program (%car f) sums names lua))))
                (err (list "                      most in " (top-fns (%car f) sums))))
              0)))
        rows))))
(define (fold-sum xs) (if (%null? xs) 0 (+ (int-in (%car xs)) (fold-sum (%cdr xs)))))
(define (per-program k sums names0 lua0)
  (let ((names (all-kids names0)) (lua (all-kids lua0)))
    (if (if (%null? sums) #t (if (%null? names) #t (%null? lua)))
      (quote ())
      (let* ((c (fault-of (%car sums) k)) (l (int-in (%car lua))) (nm (base-name (%car names))))
        (%cons
          (cat (list nm " " (if (= l 0) (%symcat (itos (/ c 1000000)) "M") (%symcat (tenths (/ (* 10 c) l)) "x")) "  "))
          (per-program k (%cdr sums) (%cdr names) (%cdr lua)))))))
(define (base-name f0)
  (let ((f (%sys-text f0)))
    (let loop ((i (- (%byte-len f) 1)))
      (if (< i 0)
        (strip-ext f)
        (if (= (%symbyte f i) 47) (strip-ext (%slice f (+ i 1) (%byte-len f))) (loop (- i 1)))))))
(define (strip-ext f0) (let* ((f (%sys-text f0)) (d (%find f "." 0))) (if (< d 1) f (%slice f 0 d))))
(define (top-fns k sums)
  (let* ((all
           (tally
             (concat
               (map
                 (fn (s)
                   (match s
                     ((FaultSums _ fns)
                      (map (fn (key) (%cons (kid key 1) (int-in (tget fns key))))
                        (keep (fn (key) (%eq? (kid key 0) k)) (tbl-keys fns))))))
                 sums)))))
    (let ((top
            (take
              (msort (fn (a b) (not (< (%car (%cdr a)) (%car (%cdr b)))))
                (map (fn (n) (list (%sys-text n) (int-in (tget all n)))) (tbl-keys all)))
              3)))
      (cat (map (fn (t) (cat (list (%sys-text (%car t)) " " (itos (/ (%car (%cdr t)) 1000000)) "M  "))) top)))))
(define (lines-file img) (%symcat (if (ends? ".all" img) (%slice img 0 (- (%byte-len img) 4)) img) ".lines"))
(define (say-lines m hl vias img names total)
  (let ((t (%sys-read (lines-file img))))
    (if (%null? t)
      0
      (say-line-table m hl (outside-calls vias (lines-file img))
        (tally (map (fn (p) (%cons (%sys-text (kid p 0)) (int-in (kid p 1)))) (one-in (%sys-text t))))
        (if (pair? names) (lines-of (read-text (%car names))) (quote ())) total))))
(define (outside-calls vias lf)
  (let* ((s (read-text (%slice lf 0 (- (%byte-len lf) 6)))) (lo (code-base s)) (hi (+ lo (le-word s 16))))
    (keep (fn (w) (match w ((Via at _ to _ _) (if (< at lo) #f (if (< at hi) (if (< to lo) #t (not (< to hi))) #f)))))
      vias)))
(define (line-at m lt i)
  (if (< i (int-in (%car m))) (int-in (tget lt (%sys-text (%load (%car (%cdr (%cdr (%cdr (%cdr m))))) i)))) 0))
(define (place-index m x)
  (let ((a (%car (%cdr m))) (n (int-in (%car m)))) (if (if (< 0 n) (< x (load-at a 0)) #t) n (below a x 0 n))))
(define (op-name-at m i) (if (< i (int-in (%car m))) (%sys-text (%load (%car (%cdr (%cdr (%cdr m)))) i)) "other code"))
(data LineCost (LineCost (line int cost-line) (what sym) (ir int)))
(define (say-line-table m hl vias lt src total)
  (let* ((v (hits-by-place hl))
         (run (keep (fn (i) (< 0 (hits v i))) (range 0 (+ (int-in (%car m)) 1))))
         (ops (map (fn (i) (LineCost (line-at m lt i) (op-name-at m i) (hits v i))) run))
         (calls
           (keep (fn (c) (< 0 (cost-line c)))
             (map (fn (w) (match w ((Via at f _ _ ir) (LineCost (line-at m lt (place-index m at)) f ir)))) vias)))
         (own (tally-ints (map cost-pair ops)))
         (cl (tally-ints (map cost-pair calls)))
         (ls
           (keep (fn (l) (< 0 l))
             (tbl-keys
               (tally-ints (app (map (fn (k) (%cons k 1)) (tbl-keys own)) (map (fn (k) (%cons k 1)) (tbl-keys cl)))))))
         (cost (fn (l) (+ (hits own l) (hits cl l)))))
    (begin
      (err
        (list
          "by line of the program: where our VM spends the run (the line's printed code + what it calls in our \
           runtime; every cost is ours to remove)"))
      (let ((on (fold-sum (map cost ls))))
        (err
          (list (pad 14 (itos on)) " " (pad 5 (tenths (/ (* 1000 on) (if (= total 0) 1 total))))
            "%  on the program's lines; the rest is start-up, the collector and runtime code no line calls directly")))
      (each (fn (l) (say-line l (cost l) (hits own l) (hits cl l) total src ops calls))
        (take (msort (fn (a b) (not (< (cost a) (cost b)))) ls) 12)))))
(define (cost-pair c) (-> (LineCost) (pair int int)) (match c ((LineCost l _ ir) (%cons l ir))))
(define (say-line l c o k total src ops calls) (-> (int int int int int (seq str) (seq LineCost) (seq LineCost)) int)
  (begin
    (err
      (list (pad 14 (itos c)) " " (pad 5 (tenths (/ (* 1000 c) (if (= total 0) 1 total)))) "%  line " (itos l) ": "
        (trim-left (text-nth src (- l 1)))))
    (err
      (list "                 own " (itos o)
        (worst-of "; our op at its hottest site " (hottest l ops (LineCost l "" 0))) "; calls " (itos k)
        (worst-of "; our runtime at its hottest call " (hottest l calls (LineCost l "" 0)))))
    0))
(define (hottest l rs best) (-> (int (seq LineCost) LineCost) LineCost)
  (if (pair? rs)
    (hottest l (%cdr rs)
      (match (%car rs)
        ((LineCost l2 _ ir) (if (= l2 l) (match best ((LineCost _ _ b) (if (< b ir) (%car rs) best))) best))))
    best))
(define (worst-of what c) (-> (str LineCost) str)
  (match c ((LineCost _ w ir) (if (= ir 0) "" (cat (list what w " " (itos ir)))))))
(data Step (Step (name str step-title) (names (seq str) step-titles) (files (seq str) step-files)))
(define (STEPS) (-> () (seq Step))
  (list (Step "not in a step: shared QC helpers" (quote ()) (list "lib/list" "lib/table" "lib/names" "lib/weak"))
    (Step "process and image start" (quote ()) (list "qx/"))
    (Step "reading and lexing" (quote ()) (list "syntax/js-lex" "syntax/lua-lex" "syntax/core"))
    (Step "parsing" (quote ()) (list "syntax/" "lua-tree"))
    (Step "scope work" (quote ()) (list "lua-locals" "lua-free" "js-scope" "js-early"))
    (Step "preparing functions" (quote ())
      (list "lua-chunk" "lua-load" "lua-known" "lua-require" "js-fixed" "js-func" "js-goal" "js-module"))
    (Step "watching for hot code" (quote ()) (list "lua-hot" "js-hot" "hot.qc" "lib/warm" "idle"))
    (Step "specializing" (quote ())
      (list "mix" "bta" "spec" "descent" "grow" "facts" "frames" "move" "kin" "part" "paths" "read" "rounds" "rules"
        "simp" "slots" "steady" "told" "unread" "versions" "whole" "words" "expr" "eval" "term" "quoted" "tab" "ints"
        "alike" "apart" "branch" "maps" "agree" "ty" "safe" "slow" "surface" "residual"))
    (Step "cleaning up" (quote ()) (list "clean" "held" "spans" "carry")) (Step "printing" (quote ()) (list "qs"))
    (Step "running compiled code" (list "qc f_" "qc kq.main") (quote ()))
    (Step "builtins" (quote ())
      (list "js-lib" "js-http" "lua-lib" "lua-str" "lua-fmt" "lua-io" "lua-co" "lua-debug" "lib/"))
    (Step "interpreting" (list "qc kq.") (list "lang" "lua" "js" "shape" "layout" "tagged" "ops" "shapes"))
    (Step "marking" (list "qc gc-trace" "qc gc-words" "qc gc-globals" "qc gc-eph" "qc gc-weak" "qc gc-mark") (quote ()))
    (Step "sweeping and allocation" (list "qc kq.refill") (list "heap"))
    (Step "system calls and exit" (quote ()) (quote ()))))
(data StepCost
  (StepCost (step str cost-step) (ir int cost-ir) (seams int cost-seams) (name str cost-name) (kind str cost-kind)))
(define (work-kind k) (-> (str) str)
  (cond
    ((seam? k) "check")
    ((%eq? k "call") "call frame")
    ((%eq? k "root-frame") "call frame")
    ((%eq? k "collector") "garbage")
    ((%eq? k "alloc") "garbage")
    ((%eq? k "rust-alloc") "garbage")
    ((%eq? k "rust-call") "conversion")
    ((%eq? k "rust-op") "conversion")
    ((%eq? k "spill") "memory traffic")
    ((%eq? k "heap-frame") "memory traffic")
    ((%eq? k "load") "memory traffic")
    ((%eq? k "store") "memory traffic")
    (else "needed work")))
(define (seam? k) (-> (str) truth) (if (%eq? k "tag") #t (%eq? k "kind")))
(define (step-of nm file) (-> (str str) str) (if (starts? "qc " nm) (qc-step nm file (STEPS)) "the start program"))
(define (qc-step nm file ss) (-> (str str (seq Step)) str)
  (if (%null? ss)
    (if (%eq? file "") "not in a step: compiled code with no QC name" (%symcat "not in a step: " file))
    (let ((s (%car ss)))
      (if (if (any? (fn (p) (starts? p nm)) (step-titles s)) #t (any? (fn (p) (starts? p file)) (step-files s)))
        (step-title s)
        (qc-step nm file (%cdr ss))))))
(define (fn-files)
  (tbl-of
    (app
      (index-defs "qc/kernel"
        (app (qc-in "qc/kernel" "") (app (qc-in "qc/kernel/syntax" "syntax/") (qc-in "qc/kernel/lib" "lib/")))
        (quote ()))
      (index-defs "qc" (app (qc-in "qc" "") (qc-in "qc/qx" "qx/")) (quote ())))))
(define (qc-in d pre) (map (fn (f) (%symcat pre f)) (keep (fn (f) (ends? ".qc" f)) (texts-in (folder-names d)))))
(define (bare-name nm) (-> (sym) sym)
  (let* ((s (%slice nm 3 (%byte-len nm))) (p (%find s "/" 0))) (if (< p 0) s (%slice s 0 p))))
(define (step-cost file-of f) (-> ((-> (str) str) data) StepCost)
  (let* ((k (%sys-text (kid f 0)))
         (nm (%sys-text (kid f 1)))
         (ir (int-in (kid f 2)))
         (file (if (starts? "qc " nm) (file-of (bare-name nm)) "")))
    (StepCost (step-of nm file) ir (if (seam? k) ir 0) nm (work-kind k))))
(define (prof-steps x)
  (let* ((img (kid x 2))
         (m (map-vec (lines-of (read-text (%symcat (%sys-text img) ".map")))))
         (places (map (fn (i) (place-of (%sys-text i))) (kid x 4)))
         (r (cg-file (text-in x 3) m (code-start places)))
         (hot (tally-ints (cg-hits r)))
         (files (fn-files))
         (file-of (fn (n) (%sys-text (tbl-get files n ""))))
         (rows (map (fn (f) (step-cost file-of f)) (fault-triples m places hot r)))
         (calls
           (tbl-of
             (map (fn (q) (%cons (%car q) (kid q 2)))
               (by-name (sort-by-name (app (hot-rows (hot-list m hot)) (match r ((CgFile _ rs _ _) rs)))) (quote ())))))
         (total (fold-sum (map cost-ir rows))))
    (begin
      (err
        (list "steps of " (text-in x 1) ", whole process: " (itos total) " instructions"
          (match r
            ((CgFile all _ _ _)
             (if (= all total) ", every one in a row below" (cat (list ", but callgrind counted " (itos all))))))))
      (err (list "  instructions      %         seams  step (seams: tag and kind tests of values whose kind is known)"))
      (each
        (fn (s)
          (err
            (list (pad 14 (itos (cost-ir s))) " " (pad 6 (tenths (/ (* 1000 (cost-ir s)) (if (= total 0) 1 total))))
              "% " (pad 13 (itos (cost-seams s))) "  " (cost-step s))))
        (msort (fn (a b) (not (< (cost-ir a) (cost-ir b)))) (step-sums rows)))
      (err
        (list "rows by step, function and kind: "
          (steps-tsv (text-in x 1) (text-in x 5) rows total (fn (n) (int-in (tbl-get calls n 0))))))
      (err (list "most of what is in no step:"))
      (say-rows
        (by-name
          (sort-by-name
            (map (fn (q) (list (cost-name q) (cost-ir q) 0))
              (keep (fn (q) (starts? "not in a step" (cost-step q))) rows)))
          (quote ()))
        12)
      total)))
(define (step-sums rows) (-> ((seq StepCost)) (seq StepCost))
  (sum-steps (msort (fn (a b) (not (text<? (cost-step b) (cost-step a)))) rows) (quote ())))
(define (sum-steps rs acc) (-> ((seq StepCost) (seq StepCost)) (seq StepCost))
  (if (%null? rs)
    acc
    (let ((r (%car rs)))
      (if (if (pair? acc) (%eq? (cost-step (%car acc)) (cost-step r)) #f)
        (sum-steps (%cdr rs)
          (%cons
            (StepCost (cost-step r) (+ (cost-ir r) (cost-ir (%car acc))) (+ (cost-seams r) (cost-seams (%car acc)))
              (cost-step r) "")
            (%cdr acc)))
        (sum-steps (%cdr rs) (%cons r acc))))))
(define (steps-tsv prog mode rows total calls-of) (-> (str str (seq StepCost) int (-> (str) int)) str)
  (let* ((t (tally (map (fn (q) (%cons (list (cost-step q) (cost-name q) (cost-kind q)) (cost-ir q))) rows)))
         (ks (msort (fn (a b) (not (< (int-in (tget t a)) (int-in (tget t b))))) (tbl-keys t)))
         (out (cat (list "target/qx-steps/" (base-name prog) (if (%eq? mode "") "" ".no-jit") ".tsv")))
         (body
           (cat
             (%cons "program\tmode\tstep\tpart\tcalls\tinstructions\tshare\tkind\n"
               (map
                 (fn (k)
                   (let ((n (int-in (tget t k))))
                     (cat
                       (list prog (tab) (if (%eq? mode "") "jit" "no-jit") (tab) (text-in k 0) (tab) (text-in k 1) (tab)
                         (itos (calls-of (text-in k 1))) (tab) (itos n) (tab)
                         (tenths (/ (* 1000 n) (if (= total 0) 1 total))) "%" (tab) (text-in k 2) (nl)))))
                 ks)))))
    (begin (make-dir "target/qx-steps") (%sys-write out body) out)))
