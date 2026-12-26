;; A large program is compared part by part. Names are bound once on each side, so a part of one side meets the part of
;; the other that binds the same name.
;; What is proven for a part holds for every value of its free names, so the parts around it see a call of an unknown
;; function of those names.
(define PART-MOST 6000)
(define PART-WHOLE 24000)
(define PART-LEAST 12)
(define PART-PLAIN 100)
(define PART-CALLS 2000)
(define PART-OPENS 400)
(define PART-END "the end")
(define (ag-large? t) (-> (data) truth) (%lt PART-MOST (cells-to t 0 PART-MOST)))
(data Bound-in (Bound-in (names (seq sym)) (exprs (seq data))))
(data Chain (Chain (links (seq Bound-in))))
(data Two-lines (Two-lines (before (seq Bound-in)) (after (seq Bound-in))))
(data (Tally state) (Tally (tries int) (names int) (plain Tree)))
(data PartNotes (PartNotes (spent (-> () int)) (name (-> () sym)) (plain (-> () Tree)) (keep (-> (sym data) int))))
(data PartCx
  (PartCx (why (-> (data data) (seq sym))) (notes PartNotes) (common (seq data)) (gone (seq data)) (new (seq data))
    (bound Tree)))
(data Places (Places (made Tree) (used Tree)))
(data Window
  (Window (before (seq Bound-in)) (after (seq Bound-in)) (bs (seq Bound-in)) (as (seq Bound-in)) (i int) (j int)))
(data Around (Around (odd Tree) (rooms Tree)))
(data Until (Until (own int) (other int)))
(data On-chain (On-chain (done (seq Bound-in)) (end data)))
(data On-links (On-links (done (seq Bound-in)) (put Tree)))
(data Nested (Nested (done (seq Bound-in)) (own Tree) (args (seq data))))
(data Frees (Frees (seen Tree) (found (seq sym))))
(define (first-name xs) (-> ((seq sym)) sym) (if (%null? xs) "" (%car xs)))
(define (last-link ks) (-> ((seq Bound-in)) Bound-in)
  (if (%null? ks) (Bound-in (quote ()) (quote ())) (if (%null? (%cdr ks)) (%car ks) (last-link (%cdr ks)))))
(define (parts-agree? st both) (-> (sxb Sides) truth)
  (match both
    ((Sides b a)
     (if (if (if (names-once? b) (names-once? a) #f) (if (level-safe? b) (level-safe? a) #f) #f)
       (match (chained b)
         ((Chain bs)
          (match (chained a)
            ((Chain as)
             (let* ((fs (chain-fns bs))
                    (gs (chain-fns as))
                    (was (fns-by-name fs))
                    (known (fns-by-name gs))
                    (p
                      (PartCx (fn (x y) (agreed-whole st (Sides x y))) (part-notes PART-CALLS)
                        (keep (fn (f) (same-door? known f)) fs) (keep (fn (f) (not (same-door? known f))) fs)
                        (keep (fn (g) (not (same-door? was g))) gs) (binders-of a (binders-of b (Bare))))))
               (if
                 (all?
                   (fn (f)
                     (match (at-name known (ag-bound f))
                       ((Late _ _ g)
                        (if (same-door? known f) (part-same? (without-fn p (ag-bound f)) (Sides (kid f 1) g)) #t))
                       (else #t)))
                   fs)
                 (part-same? p (Sides (chain-term (chain-rest bs)) (chain-term (chain-rest as))))
                 #f))))))
       #f))))
;; A function that takes another number of values than before is not one function on both sides: each side opens its
;; own.
(define (same-door? others f) (-> (Tree data) truth)
  (match (at-name others (ag-bound f))
    ((Late _ _ g) (%eq (len (all-kids (kid g 1))) (len (all-kids (kid (kid f 1) 1)))))
    (else #f)))
(define (fns-by-name fs) (-> ((seq data)) Tree)
  (fold (fn (g in) (put-name in (ag-bound g) (Late 0 (quote ()) (kid g 1)))) (Bare) fs))
(define (part-notes most) (-> (int) PartNotes)
  (let ((c (Tally most 0 (Bare))))
    (PartNotes (fn () (let ((n (%load c 0))) (if (%lt n 1) 1 (begin (%store c 0 (%sub n 1)) 0))))
      (fn () (let ((n (%load c 1))) (begin (%store c 1 (%add n 1)) (%symcat "part " (num->sym n))))) (fn () (%load c 2))
      (fn (x t) (begin (%store c 2 (put-name (%load c 2) x (Late 0 (quote ()) t))) 0)))))
(define (parts-spent? notes) (-> (PartNotes) truth) (match notes ((PartNotes spent _ _ _) (%eq (spent) 1))))
(define (parts-plain notes) (-> (PartNotes) Tree) (match notes ((PartNotes _ _ plain _) (plain))))
(define (part-named notes t still) (-> (PartNotes data truth) sym)
  (match notes ((PartNotes _ name _ keep-as) (let ((x (name))) (begin (if still (keep-as x t) 0) x)))))
(define (binders-of t r) (-> (data Tree) Tree) (match (level-binders t (Binders r 0)) ((Binders names _) names)))
(define (without-fn p f) (-> (PartCx sym) PartCx)
  (match p
    ((PartCx why notes common gone new bound)
     (PartCx why notes (keep (fn (b) (not (%eq? (ag-bound b) f))) common) gone new bound))))
(define (part-same? p both) (-> (PartCx Sides) truth)
  (match both ((Sides b a) (match (parted p (Around (Bare) (Bare)) both) ((Sides b2 a2) (ag-equal? b2 a2))))))
(define (chained t) (-> (data) Chain)
  (match (chain-on t (quote ()))
    ((On-chain done end) (Chain (rev-onto done (list1 (Bound-in (list1 PART-END) (list1 end))))))))
(define (chain-on t done) (-> (data (seq Bound-in)) On-chain)
  (cond
    ((not (head-is? t (quote let))) (On-chain done t))
    ((if (ag-one-let? t) (not (ag-fn? (ag-binding t))) #f)
     (match (chain-on (ag-rhs t) done)
       ((On-chain more e) (chain-on (kid t 2) (%cons (Bound-in (list1 (ag-bound (ag-binding t))) (list1 e)) more)))))
    (else
      (let ((ps (all-kids (kid t 1))))
        (chain-on (kid t 2) (%cons (Bound-in (map ag-bound ps) (map (fn (b) (kid b 1)) ps)) done))))))
;; What AFTER works out in the place where it is used, and BEFORE under a name of its own just before, gets that name in
;; AFTER too.
;; Only the first work of a line may move out: what stands behind work that stays would run too early.
(define (named-apart bs as) (-> ((seq Bound-in) (seq Bound-in)) (seq Bound-in))
  (let ((mb (places-made bs (Bare))))
    (match
      (fold (fn (k s) (match s ((On-links done own) (worked-line k mb done own))))
        (On-links (quote ()) (places-used as 0 (places-made as (Bare)))) as)
      ((On-links done _) (rev done)))))
(define (worked-line k mb done own) (-> (Bound-in Tree (seq Bound-in) Tree) On-links)
  (match k
    ((Bound-in xs es)
     (match
       (match (if (one? xs) (at-name mb (first-name xs)) (Absent))
         ((Late _ _ d)
          (let ((e (kid es 0)))
            (if (opens-alike? (Sides d e))
              (worked-args (head-is? e (quote if)) (ag-rest d) (ag-rest e) mb done own (list1 (kid e 0)))
              (Nested done own (quote ())))))
         (else (Nested done own (quote ()))))
       ((Nested done2 own2 got) (On-links (%cons (if (%null? got) k (Bound-in xs (list1 (rev got)))) done2) own2))))))
(define (worked-args test? ds es mb done own got)
  (-> (truth (seq data) (seq data) Tree (seq Bound-in) Tree (seq data)) Nested)
  (if (if (%null? es) #t (%null? ds))
    (Nested done own got)
    (let ((d (%car ds)) (e (%car es)))
      (cond
        ((if (pair? e) (if (quoted? e) #t (head-is? e (quote fn))) #t)
         (if test? (Nested done own (rev-onto es got)) (worked-args #f (%cdr ds) (%cdr es) mb done own (%cons e got))))
        ((if (sym? d) (if (out-in? mb d) (not (out-in? own d)) #f) #f)
         (match (worked-line (Bound-in (list1 d) (list1 e)) mb done (put-name own d (Unset)))
           ((On-links done2 own2)
            (if test?
              (Nested done2 own2 (rev-onto (%cdr es) (%cons d got)))
              (worked-args #f (%cdr ds) (%cdr es) mb done2 own2 (%cons d got))))))
        (else (Nested done own (rev-onto es got)))))))
(define (opens-alike? both) (-> (Sides) truth)
  (match both
    ((Sides d e)
     (if (if (if (pair? d) (pair? e) #f) (if (sym? (%car e)) (%eq? (%car d) (%car e)) #f) #f)
       (case (%car e) ((let fn shift reset quote) #f) (else (%eq (len (all-kids d)) (len (all-kids e)))))
       #f))))
(define (chain-term ks) (-> ((seq Bound-in)) data)
  (if (%null? ks)
    ks
    (match (%car ks)
      ((Bound-in xs es)
       (if (%null? (%cdr ks))
         (kid es 0)
         (list3 (quote let) (map (fn (p) (list2 (%car p) (%cdr p))) (zip xs es)) (chain-term (%cdr ks))))))))
(define (links-fns? k) (-> (Bound-in) truth)
  (match k ((Bound-in xs es) (if (%eq? (first-name xs) PART-END) #f (all? (fn (e) (head-is? e (quote fn))) es)))))
(define (chain-fns ks) (-> ((seq Bound-in)) (seq data))
  (if (if (%null? ks) #f (links-fns? (%car ks)))
    (match (%car ks)
      ((Bound-in xs es) (app (map (fn (p) (list2 (%car p) (%cdr p))) (zip xs es)) (chain-fns (%cdr ks)))))
    (quote ())))
(define (chain-rest ks) (-> ((seq Bound-in)) (seq Bound-in))
  (if (if (%null? ks) #f (links-fns? (%car ks))) (chain-rest (%cdr ks)) ks))
;; BEFORE and AFTER with every proven part replaced by one call on both sides.
(define (parted p near both) (-> (PartCx Around Sides) Sides)
  (match both
    ((Sides b a)
     (cond
       ((ag-equal? b a) (part-put-back p near b))
       ((if (head-is? b (quote let)) #t (head-is? a (quote let)))
        (match (chained b) ((Chain bs) (match (chained a) ((Chain as) (part-chain p near bs (named-apart bs as)))))))
       ((not (if (pair? b) (pair? a) #f)) both)
       ((if (quoted? b) #t (quoted? a)) both)
       ((if (%eq? (%car b) (%car a)) #f (rooms-same? near both)) (parted p near (Sides b (%cons (%car b) (%cdr a)))))
       ((if (part-binds? b) #t (part-binds? a))
        (if (if (%eq? (%car b) (%car a)) (ag-equal? (kid b 1) (kid a 1)) #f)
          (match (parted p near (Sides (kid b 2) (kid a 2)))
            ((Sides x y) (Sides (list3 (%car b) (kid b 1) x) (list3 (%car a) (kid a 1) y))))
          both))
       ((if (%eq (len (all-kids b)) (len (all-kids a)))
          (if (pair? (%car b)) (pair? (%car a)) (%eq? (%car b) (%car a)))
          #f)
        (match (parted-all p near (all-kids b) (all-kids a)) ((Sides x y) (settled p near (Sides x y)))))
       (else (settled p near both))))))
(define (part-binds? t) (-> (data) truth) (if (head-is? t (quote fn)) #t (head-is? t (quote shift))))
(define (parted-all p near bs as) (-> (PartCx Around (seq data) (seq data)) Sides)
  (if (if (%null? bs) #t (%null? as))
    (Sides bs as)
    (match (parted p near (Sides (%car bs) (%car as)))
      ((Sides x y) (match (parted-all p near (%cdr bs) (%cdr as)) ((Sides xs ys) (Sides (%cons x xs) (%cons y ys))))))))
(define (part-put-back p near b) (-> (PartCx Around data) Sides)
  (match near ((Around odd _) (let ((h (part-hidden p odd b))) (Sides h h)))))
(define (settled p near both) (-> (PartCx Around Sides) Sides)
  (match both
    ((Sides b a)
     (if (if (ag-equal? b a) #t (match near ((Around odd _) (part-proven? p odd both))))
       (part-put-back p near b)
       both))))
(define (part-proven? p odd both) (-> (PartCx Tree Sides) truth)
  (match both
    ((Sides b a)
     (cond
       ((%lt PART-WHOLE (cells-to b (cells-to a 0 PART-WHOLE) PART-WHOLE)) #f)
       ((says-any? odd a (says-any? odd b #f)) #f)
       ((part-tried? p both) #t)
       (else
         (match p
           ((PartCx _ notes _ _ _ _)
            (let* ((shown (parts-plain notes)) (b2 (part-shown shown b)) (a2 (part-shown shown a)))
              (if (if (ag-equal? b b2) (ag-equal? a a2) #f) #f (part-tried? p (Sides b2 a2)))))))))))
(define (part-tried? p both) (-> (PartCx Sides) truth)
  (match both
    ((Sides b a)
     (match p
       ((PartCx why notes _ _ _ _)
        (if (parts-spent? notes) #f (match (part-opened p both) ((Sides x y) (%null? (why x y))))))))))
;; A hidden part that only reads and tests comes back as it was: it may say of a value what the proof needs.
(define (part-shown shown t) (-> (Tree data) data)
  (cond
    ((not (pair? t)) t)
    ((%eq? (%car t) (quote quote)) t)
    (else
      (match (if (sym? (%car t)) (at-name shown (%car t)) (Absent))
        ((Late _ _ e) (part-shown shown e))
        (else (map (fn (x) (part-shown shown x)) t))))))
(define (says-any? r t so) (-> (Tree data truth) truth)
  (cond
    (so so)
    ((sym? t) (out-in? r t))
    ((not (pair? t)) #f)
    ((%eq? (%car t) (quote quote)) #f)
    (else (fold (fn (x in) (says-any? r x in)) #f t))))
;; A part as a call of an unknown function of the names it takes from the program around it.
(define (part-hidden p odd t) (-> (PartCx Tree data) data)
  (cond
    ((not (pair? t)) t)
    ((quoted? t) t)
    ((%lt (cells-to t 0 PART-LEAST) PART-LEAST) t)
    ((part-binds? t) (list3 (%car t) (kid t 1) (part-hidden p odd (kid t 2))))
    ((says-any? odd t #f) t)
    (else
      (match p
        ((PartCx _ notes _ _ _ bound)
         (%cons (part-named notes t (if (%lt (cells-to t 0 PART-PLAIN) PART-PLAIN) (plain-still? t) #f))
           (part-free-names t bound)))))))
(define (part-free-names t bound) (-> (data Tree) (seq sym))
  (let ((own (binders-of t (Bare)))) (match (free-in t bound own (Frees (Bare) (quote ()))) ((Frees _ xs) xs))))
(define (free-in t bound own s) (-> (data Tree Tree Frees) Frees)
  (cond
    ((sym? t)
     (match s
       ((Frees seen xs)
        (cond
          ((out-in? own t) s)
          ((not (out-in? bound t)) s)
          ((out-in? seen t) s)
          (else (Frees (put-name seen t (Unset)) (%cons t xs)))))))
    ((not (pair? t)) s)
    ((%eq? (%car t) (quote quote)) s)
    (else (fold (fn (x in) (free-in x bound own in)) s t))))
;; Functions that only one side has, and small ones that one side calls less often, stand open.
(define (part-opened p both) (-> (PartCx Sides) Sides)
  (match both
    ((Sides b a)
     (match p
       ((PartCx _ _ common gone new _)
        (let ((fs
                (keep
                  (fn (f)
                    (if (%lt (cells-to f 0 PART-OPENS) PART-OPENS)
                      (not (%eq (occ (ag-bound f) b) (occ (ag-bound f) a)))
                      #f))
                  common)))
          (Sides (part-with (app fs (fns-reached gone b)) b) (part-with (app fs (fns-reached new a)) a))))))))
(define (part-with fs t) (-> ((seq data) data) data) (if (%null? fs) t (list3 (quote let) fs t)))
(define (fns-reached fs t) (-> ((seq data) data) (seq data))
  (if (any? (fn (f) (says-name? (ag-bound f) t)) fs) fs (quote ())))
(define (part-chain p near bs0 as0) (-> (PartCx Around (seq Bound-in) (seq Bound-in)) Sides)
  (let* ((bs (unvalued bs0 (places-made as0 (Bare))))
         (as (unvalued as0 (places-made bs0 (Bare))))
         (mb (places-made bs (Bare)))
         (ma (places-made as (Bare)))
         (own (odd-names bs ma (odd-names as mb (odd-blocks bs as))))
         (pb (Places mb (places-used bs 0 (Bare))))
         (pa (Places ma (places-used as 0 (Bare)))))
    (match near
      ((Around odd rooms)
       (match (links-parted p (Around (tree-joined own odd) rooms) bs as ma)
         ((Two-lines b2 a2)
          (match (windows p odd own pb pa (lines-both bs b2) (lines-both as a2) 0 0)
            ((Two-lines b3 a3)
             (let ((b (chain-term (lines-hidden b3))) (a (chain-term (lines-hidden a3))))
               (match (settled p near (Sides b a))
                 ((Sides x y)
                  (if (ag-equal? x y)
                    (Sides x y)
                    (if (part-proven? p odd (Sides (chain-term (lines-raw b3)) (chain-term (lines-raw a3))))
                      (part-put-back p near b)
                      (one-by-one p near (block-names bs (block-names as (odd-blocks bs as) own) own)
                        (Sides x y)))))))))))))))
;; Several blocks changed: one at a time, through programs in which some have changed and the others have not.
(define (block-names ks r own) (-> ((seq Bound-in) Tree Tree) Tree)
  (fold
    (fn (k in)
      (match k
        ((Bound-in xs es)
         (if (if (head-is? (kid es 0) (quote %alloc)) (out-in? own (first-name xs)) #f)
           (put-name in (first-name xs) (Unset))
           in))))
    r ks))
(define (tree-names r xs) (-> (Tree (seq sym)) (seq sym))
  (match r
    ((Bare) xs)
    ((Leaf _ ss) (app (map (fn (s) (%car s)) ss) xs))
    ((Two-ways a b) (tree-names a (tree-names b xs)))))
(define (one-by-one p near blocks both) (-> (PartCx Around Tree Sides) Sides)
  (match both
    ((Sides b a)
     (let ((xs (tree-names blocks (quote ()))))
       (if (if (%null? xs) #t (%null? (%cdr xs)))
         both
         (if (ag-equal? (each-changed p near xs both) a) (part-put-back p near b) both))))))
(define (each-changed p near xs both) (-> (PartCx Around (seq sym) Sides) data)
  (match both
    ((Sides b a)
     (if (%null? xs)
       b
       (let ((m (block-changed (first-name xs) both)))
         (cond
           ((ag-equal? m b) (each-changed p near (%cdr xs) both))
           ((if (ag-equal? m a) (pair? (%cdr xs)) #f) b)
           (else
             (match (parted p near (Sides b m))
               ((Sides x y) (if (ag-equal? x y) (each-changed p near (%cdr xs) (Sides m a)) b))))))))))
;; B with the places that say X as they are in A.
(define (block-changed x both) (-> (sym Sides) data)
  (match both
    ((Sides b a)
     (cond
       ((ag-equal? b a) b)
       ((if (says-name? x b) #f (not (says-name? x a))) b)
       ((if (head-is? b (quote let)) #t (head-is? a (quote let)))
        (match (chained b)
          ((Chain bs)
           (match (chained a)
             ((Chain as) (chain-term (lines-changed x bs as (places-made bs (Bare)) (places-made as (Bare)))))))))
       ((if (pair? b) (if (pair? a) (if (quoted? b) #f (%eq (len b) (len a))) #f) #f)
        (map (fn (q) (block-changed x (Sides (%car q) (%cdr q)))) (zip b a)))
       (else a)))))
(define (lines-changed x bs as mb ma) (-> (sym (seq Bound-in) (seq Bound-in) Tree Tree) (seq Bound-in))
  (cond
    ((%null? bs) as)
    ((%null? as) bs)
    (else
      (match (%car bs)
        ((Bound-in xs es)
         (match (%car as)
           ((Bound-in ys gs)
            (cond
              ((not (out-in? mb (first-name ys))) (%cons (%car as) (lines-changed x bs (%cdr as) mb ma)))
              ((not (out-in? ma (first-name xs)))
               (if (%eq? (first-name xs) x)
                 (lines-changed x (%cdr bs) as mb ma)
                 (%cons (%car bs) (lines-changed x (%cdr bs) as mb ma))))
              ((not (%eq? (first-name xs) (first-name ys))) as)
              (else
                (%cons
                  (if (%eq? (first-name xs) x)
                    (%car as)
                    (Bound-in xs (map (fn (q) (block-changed x (Sides (%car q) (%cdr q)))) (zip es gs))))
                  (lines-changed x (%cdr bs) (%cdr as) mb ma)))))))))))
;; Each line in two forms: with its proven parts hidden, and as it was, for a proof that needs what a part says of its
;; value.
(define (lines-both raw hidden) (-> ((seq Bound-in) (seq Bound-in)) (seq Bound-in))
  (map (fn (q) (match (%car q) ((Bound-in xs es) (match (%cdr q) ((Bound-in _ hs) (Bound-in xs (list2 hs es)))))))
    (zip raw hidden)))
(define (lines-hidden ks) (-> ((seq Bound-in)) (seq Bound-in)) (lines-form ks 0))
(define (lines-raw ks) (-> ((seq Bound-in)) (seq Bound-in)) (lines-form ks 1))
(define (lines-form ks n) (-> ((seq Bound-in) int) (seq Bound-in))
  (map (fn (k) (match k ((Bound-in xs es) (Bound-in xs (all-kids (kid es n)))))) ks))
(define (places-made ks r) (-> ((seq Bound-in) Tree) Tree) (places-from ks 0 r))
(define (places-from ks i r) (-> ((seq Bound-in) int Tree) Tree)
  (if (%null? ks)
    r
    (match (%car ks)
      ((Bound-in xs es)
       (places-from (%cdr ks) (%add i 1)
         (fold (fn (q in) (put-name in (%car q) (Late i (quote ()) (%cdr q)))) r (zip xs es)))))))
(define (places-used ks i r) (-> ((seq Bound-in) int Tree) Tree)
  (if (%null? ks)
    r
    (match (%car ks) ((Bound-in _ es) (places-used (%cdr ks) (%add i 1) (fold (fn (e in) (place-uses e i in)) r es))))))
(define (place-uses t i r) (-> (data int Tree) Tree)
  (cond
    ((sym? t) (put-name r t (Late i (quote ()) 0)))
    ((not (pair? t)) r)
    ((%eq? (%car t) (quote quote)) r)
    (else (fold (fn (x in) (place-uses x i in)) r t))))
(define (place-at r x) (-> (Tree sym) int) (match (at-name r x) ((Late i _ _) i) (else -1)))
(define (tree-joined xs r) (-> (Tree Tree) Tree)
  (match xs
    ((Bare) r)
    ((Leaf _ ss) (fold (fn (s in) (put-name in (%car s) (Unset))) r ss))
    ((Two-ways a b) (tree-joined a (tree-joined b r)))))
;; Names that only one side has, and blocks that only one side makes: what mentions them can't be compared on its own.
(define (odd-names ks others r) (-> ((seq Bound-in) Tree Tree) Tree)
  (fold
    (fn (k in) (match k ((Bound-in xs _) (fold (fn (x r2) (if (out-in? others x) r2 (put-name r2 x (Unset)))) in xs))))
    r ks))
(define (odd-blocks bs as) (-> ((seq Bound-in) (seq Bound-in)) Tree)
  (let ((mb (places-made bs (Bare))) (ma (places-made as (Bare)))) (blocks-only bs ma (blocks-only as mb (Bare)))))
(define (blocks-only ks others r) (-> ((seq Bound-in) Tree Tree) Tree)
  (fold
    (fn (k in)
      (match k
        ((Bound-in xs es)
         (if (head-is? (kid es 0) (quote %alloc))
           (match (at-name others (first-name xs))
             ((Late _ _ e) (if (head-is? e (quote %alloc)) in (put-name in (first-name xs) (Unset))))
             (else in))
           in))))
    r ks))
;; A plain value whose name the other side lacks stands where the name is, and so does a function that is named once.
(define (unvalued ks others) (-> ((seq Bound-in) Tree) (seq Bound-in)) (unvalued-on ks others (places-twice ks) (Bare)))
(define (unvalued-on ks others twice values) (-> ((seq Bound-in) Tree Tree Tree) (seq Bound-in))
  (if (%null? ks)
    ks
    (match (%car ks)
      ((Bound-in xs es0)
       (let* ((es (map (fn (e) (level-renamed e values)) es0)) (x (first-name xs)) (e (kid es 0)))
         (if
           (if (one? xs)
             (if (out-in? others x)
               #f
               (if (if (pair? e) (quoted? e) #t) #t (if (head-is? e (quote fn)) (not (out-in? twice x)) #f)))
             #f)
           (unvalued-on (%cdr ks) others twice (put-name values x (Late 0 (quote ()) e)))
           (%cons (Bound-in xs es) (unvalued-on (%cdr ks) others twice values))))))))
(define (places-twice ks) (-> ((seq Bound-in)) Tree)
  (match
    (fold (fn (k in) (match k ((Bound-in _ es) (fold (fn (e s) (twice-in e #f s)) in es)))) (Places (Bare) (Bare)) ks)
    ((Places _ twice) twice)))
(define (twice-in t inside s) (-> (data truth Places) Places)
  (cond
    ((sym? t)
     (match s
       ((Places once twice)
        (if (if inside #t (out-in? once t))
          (Places once (put-name twice t (Unset)))
          (Places (put-name once t (Unset)) twice)))))
    ((not (pair? t)) s)
    ((%eq? (%car t) (quote quote)) s)
    (else (let ((in? (if inside #t (part-binds? t)))) (fold (fn (x s2) (twice-in x in? s2)) s t)))))
(define (links-parted p near bs as ma) (-> (PartCx Around (seq Bound-in) (seq Bound-in) Tree) Two-lines)
  (match (links-on p near bs ma (quote ()) (Bare))
    ((On-links done put)
     (Two-lines (rev done)
       (map
         (fn (k)
           (match k
             ((Bound-in xs es)
              (if (one? xs) (match (at-name put (first-name xs)) ((Late _ _ e) (Bound-in xs (list1 e))) (else k)) k))))
         as)))))
(define (links-on p near bs ma done put) (-> (PartCx Around (seq Bound-in) Tree (seq Bound-in) Tree) On-links)
  (if (%null? bs)
    (On-links done put)
    (match (%car bs)
      ((Bound-in xs es)
       (match near
         ((Around odd rooms)
          (let ((x (first-name xs))
                (next (if (one? xs) (Around odd (rooms-after rooms (first-name xs) (kid es 0))) near)))
            (match (if (one? xs) (at-name ma x) (Absent))
              ((Late _ _ e)
               (match (parted p near (Sides (kid es 0) e))
                 ((Sides h g)
                  (links-on p next (%cdr bs) ma (%cons (Bound-in xs (list1 h)) done)
                    (put-name put x (Late 0 (quote ()) g))))))
              (else (links-on p next (%cdr bs) ma (%cons (%car bs) done) put))))))))))
;; A block has the room it was made with, and the room that an access at a known place has shown.
(define (rooms-after rooms x e) (-> (Tree sym data) Tree)
  (let ((b (kid e 1)) (at (ag-place e 2)))
    (cond
      ((ag-exact? e (quote %alloc) 2) (if (%eq? (%kind b) (quote int)) (put-name rooms x (Sort (quote ptr) b)) rooms))
      ((not (rooms-access? e)) rooms)
      ((not (sym? b)) rooms)
      ((%lt at (rooms-of rooms b)) rooms)
      (else (put-name rooms b (Sort (quote ptr) (%add at 1)))))))
(define (rooms-of rooms x) (-> (Tree data) int) (if (sym? x) (match (at-name rooms x) ((Sort _ n) n) (else 0)) 0))
(define (rooms-access? e) (-> (data) truth)
  (if (if (pair? e) (sym? (%car e)) #f) (case (plain-slot (%car e)) ((%load %store) #t) (else #f)) #f))
(define (rooms-same? near both) (-> (Around Sides) truth)
  (match both
    ((Sides a b)
     (match near
       ((Around _ rooms)
        (if (if (rooms-access? a) (rooms-access? b) #f)
          (if (if (%eq? (plain-slot (%car a)) (plain-slot (%car b))) (ag-equal? (kid a 1) (kid b 1)) #f)
            (if (ag-equal? (kid a 2) (kid b 2)) (within? (ag-place a 2) 0 (%sub (rooms-of rooms (kid a 1)) 1)) #f)
            #f)
          #f))))))
;; Windows: from one place where both sides stand level to the next one, with every use of the names that only one side
;; has.
(define (windows p odd own pb pa bs as i j)
  (-> (PartCx Tree Tree Places Places (seq Bound-in) (seq Bound-in) int int) Two-lines)
  (if (if (%null? bs) #t (%null? as))
    (Two-lines bs as)
    (match (window-from own pb pa (Until i j) (Window (quote ()) (quote ()) bs as i j))
      ((Window wb wa bs2 as2 i2 j2)
       (match (windows p odd own pb pa bs2 as2 i2 j2)
         ((Two-lines xs ys)
          (let* ((b (rev wb))
                 (a (rev wa))
                 (end (window-end pb pa own b i2 j2))
                 (as-term (fn (ks n) (chain-term (app (lines-form ks n) end)))))
            (if
              (if (ag-equal? (as-term b 0) (as-term a 0))
                #t
                (if (part-proven? p odd (Sides (as-term b 0) (as-term a 0)))
                  #t
                  (part-proven? p odd (Sides (as-term b 1) (as-term a 1)))))
              (Two-lines (app b xs) (app b ys))
              (Two-lines (app b xs) (app a ys))))))))))
(define (window-from own pb pa to w) (-> (Tree Places Places Until Window) Window)
  (match to
    ((Until ib ja)
     (match w
       ((Window wb wa bs as i j)
        (cond
          ((if (%null? bs) #f (%le i ib))
           (match (link-needs own (%car bs) pb pa)
             ((Until o t)
              (window-from own pb pa (Until (max-int ib o) (max-int ja t))
                (Window (%cons (%car bs) wb) wa (%cdr bs) as (%add i 1) j)))))
          ((if (%null? as) #f (%le j ja))
           (match (link-needs own (%car as) pa pb)
             ((Until o t)
              (window-from own pb pa (Until (max-int ib t) (max-int ja o))
                (Window wb (%cons (%car as) wa) bs (%cdr as) i (%add j 1))))))
          (else w)))))))
(define (link-needs own k mine other) (-> (Tree Bound-in Places Places) Until)
  (match k
    ((Bound-in xs _)
     (match mine
       ((Places _ used)
        (match other
          ((Places made _)
           (fold
             (fn (x in)
               (match in
                 ((Until o t)
                  (Until (if (out-in? own x) (max-int o (place-at used x)) o) (max-int t (place-at made x))))))
             (Until -1 -1) xs))))))))
(define (window-end pb pa own ks i j) (-> (Places Places Tree (seq Bound-in) int int) (seq Bound-in))
  (match pb
    ((Places _ ub)
     (match pa
       ((Places _ ua)
        (if (match (last-link ks) ((Bound-in xs _) (%eq? (first-name xs) PART-END)))
          (quote ())
          (list1
            (Bound-in (list1 PART-END)
              (list1
                (%cons "part on"
                  (fold
                    (fn (k in)
                      (match k
                        ((Bound-in xs _)
                         (app
                           (keep
                             (fn (x)
                               (if (out-in? own x) #f (if (%lt (place-at ub x) i) (not (%lt (place-at ua x) j)) #t)))
                             xs)
                           in))))
                    (quote ()) ks)))))))))))
