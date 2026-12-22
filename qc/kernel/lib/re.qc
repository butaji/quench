; re.qc: one backtracking matcher for Lua patterns and JS regular expressions, the Lua pattern front end, and the
; cores of string.find, gmatch and gsub. Positions are 0-based byte indexes; %symbyte gives -1 past the end, so no
; length is kept. Inside the matcher failure is #f and success is a pair.
;   nodes: (chr C) (any) (set NEG ITEMS) (seq N...) (alt A B) (rep N MIN MAX GREEDY) (group I N) (pos I)
;          (bol) (eol) (lteol) (mbol) (meol) (wordb NEG) (backref I CI) (balance X Y) (frontier SET)
;          (ahead NEG N) (behind NEG N) (named ALIST N)  (named: the JS top node; ALIST is (SYM . I) per group)
;          (ucls NEG ITEMS) (uany): the set and dot of u and v mode, which read one UTF-8 code point per step
;   set items: (C . C) ranges, class symbols, (not . CLASS) for a complemented class, (tab . BLOCK) and
;   (ntab . BLOCK) for a \p property (uni-index.qc binds them; BLOCK holds sorted inclusive ranges)
;   captures: alist of (I . VAL), VAL = (S . E) for a group, the position int for (pos I); newest first
;   prog: (NODE . NCAPS). CI 1 compares case-insensitively (ASCII); an unset backref matches the empty string.
(define (re-n n i) (if (= i 0) (%car n) (re-n (%cdr n) (- i 1))))  ; field i of a node or tuple
(define (re-in? c lo hi) (if (< c lo) 0 (if (< hi c) 0 1)))         ; 1 if lo <= c <= hi
(define (re-upper? c) (re-in? c 65 90))
(define (re-zero c) (if (< c 0) 0 c))                              ; end of subject reads as NUL
; re-class? cls c: 1 if byte c is in the C-locale class cls
(define (re-class? cls c)
  (cond ((%eq? cls (quote upper)) (re-upper? c))
        ((%eq? cls (quote lower)) (re-in? c 97 122))
        ((%eq? cls (quote digit)) (re-in? c 48 57))
        ((%eq? cls (quote alpha)) (or (re-upper? c) (re-in? c 97 122)))
        ((%eq? cls (quote alnum)) (or (re-class? (quote alpha) c) (re-in? c 48 57)))
        ((%eq? cls (quote word)) (or (re-class? (quote alnum) c) (%eq c 95)))
        ((%eq? cls (quote xdigit)) (or (re-in? c 48 57) (re-in? c 65 70) (re-in? c 97 102)))
        ((%eq? cls (quote space)) (or (= c 32) (re-in? c 9 13)))
        ((%eq? cls (quote cntrl)) (or (re-in? c 0 31) (= c 127)))
        ((%eq? cls (quote graph)) (re-in? c 33 126))
        ((%eq? cls (quote punct)) (if (re-class? (quote graph) c) (if (re-class? (quote alnum) c) 0 1) 0))
        (else 0)))
(define (re-item? it c)                                            ; 1 if set item it holds code point c
  (cond ((%eq? (%kind it) (quote sym)) (re-class? it c))
        ((%eq? (%kind (%car it)) (quote int)) (re-in? c (%car it) (%cdr it)))
        ((%eq? (%car it) (quote tab)) (uni-in? (%cdr it) c))
        ((%eq? (%car it) (quote ntab)) (if (uni-in? (%cdr it) c) 0 1))
        (else (if (re-class? (%cdr it) c) 0 1))))
(define (re-set-in items c) (cond ((%null? items) 0) ((re-item? (%car items) c) 1) (else (re-set-in (%cdr items) c))))
(define (re-set-match set c)                                       ; 1 if byte c (0..255) is in set node
  (if (re-n set 1) (if (re-set-in (re-n set 2) c) 0 1) (re-set-in (re-n set 2) c)))
(define (re-single? node)                                          ; 1 for chr, any and set
  (if (%eq? (%car node) (quote chr)) 1 (if (%eq? (%car node) (quote any)) 1 (%eq? (%car node) (quote set)))))
; code point nodes (u and v mode): ucls is a set and uany a dot that read one UTF-8 code point per step
(define (re-ucp? node) (if (%eq? (%car node) (quote ucls)) 1 (%eq? (%car node) (quote uany))))
(define (RE-ASCII) 128)                                            ; UTF-8: lead bytes from these on start longer code points
(define (RE-LEAD3) 224)
(define (RE-LEAD4) 240)
(define (RE-LEAD-MASK2) 31)                                        ; the payload bits of a lead byte of width 2, 3, 4
(define (RE-LEAD-MASK3) 15)
(define (RE-LEAD-MASK4) 7)
(define (RE-CONT-BASE) 64)                                         ; a continuation byte carries 6 bits, marked 10xxxxxx
(define (RE-CONT-MASK) 63)
(define (RE-CONT-TAG) 128)
(define (RE-CONT-TAG-MASK) 192)
(define (re-cp-lead b w) (cond ((= w 2) (%and b (RE-LEAD-MASK2))) ((= w 3) (%and b (RE-LEAD-MASK3))) (else (%and b (RE-LEAD-MASK4)))))
(define (re-cp-width b) (cond ((< b (RE-ASCII)) 1) ((< b (RE-LEAD3)) 2) ((< b (RE-LEAD4)) 3) (else 4)))
(define (re-cp-more s j n acc)                                     ; n continuation bytes from j
  (if (= n 0) acc (re-cp-more s (+ j 1) (- n 1) (+ (* acc (RE-CONT-BASE)) (%and (%symbyte s j) (RE-CONT-MASK))))))
(define (re-cp-decode s i)                                         ; the code point at i, -1 past the end
  (let ((b (%symbyte s i)))
    (cond ((< b 0) -1)
          ((< b (RE-ASCII)) b)
          (else (let ((w (re-cp-width b))) (re-cp-more s (+ i 1) (- w 1) (re-cp-lead b w)))))))
(define (re-cp-back s e)                                           ; the start of the code point before e
  (let ((q (- e 1))) (if (= (%and (%symbyte s q) (RE-CONT-TAG-MASK)) (RE-CONT-TAG)) (re-cp-back s q) q)))
(define (re-ucp-step node s i)                                     ; the width of the code point at i that node holds, 0 if none
  (let ((c (re-cp-decode s i)))
    (if (< c 0) 0
        (if (if (%eq? (%car node) (quote uany)) 1 (re-set-match node c)) (re-cp-width (%symbyte s i)) 0))))
(define (re-hit? node c)                                           ; 1 if single-byte node matches byte c (-1: none)
  (cond ((< c 0) 0)
        ((%eq? (%car node) (quote chr)) (= c (re-n node 1)))
        ((%eq? (%car node) (quote any)) 1)
        (else (re-set-match node c))))
; a repetition of a single-byte node: count the bytes it matches from i, at most mx (-1: no cap)
(define (re-count sub s i mx n)
  (if (if (< mx 0) 1 (< n mx)) (if (re-hit? sub (%symbyte s (+ i n))) (re-count sub s i mx (+ n 1)) n) n))
(define (re-greedy sub s i caps k n mn)                            ; k after n bytes, then fewer down to mn
  (if (< n mn) #f (let ((r (k (+ i n) caps))) (if r r (re-greedy sub s i caps k (- n 1) mn)))))
(define (re-lazy sub s i caps k n mx)                              ; k after n bytes, then one more byte
  (or (k (+ i n) caps)
      (if (if (< mx 0) 1 (< n mx)) (if (re-hit? sub (%symbyte s (+ i n))) (re-lazy sub s i caps k (+ n 1) mx) #f) #f)))
(define (re-iter node s i caps k cnt)                              ; one more iteration of a general rep
  (re-match (re-n node 1) s i caps
            (fn (j c) (if (if (= j i) (<= (re-n node 2) cnt) 0) #f (re-gen node s j c k (+ cnt 1))))))
(define (re-more node s i caps k cnt)
  (if (if (< (re-n node 3) 0) 1 (< cnt (re-n node 3))) (re-iter node s i caps k cnt) #f))
(define (re-gen node s i caps k cnt)                               ; general rep after cnt iterations; an empty
  (if (< cnt (re-n node 2))                                        ; iteration past MIN is refused (no loops)
      (re-iter node s i caps k cnt)
      (if (re-n node 4) (or (re-more node s i caps k cnt) (k i caps)) (or (k i caps) (re-more node s i caps k cnt)))))
(define (re-ucount sub s e n mx)                                   ; (END . N): the code points sub holds from e, at most mx
  (let ((w (if (if (< mx 0) 1 (< n mx)) (re-ucp-step sub s e) 0)))
    (if (< 0 w) (re-ucount sub s (+ e w) (+ n 1) mx) (%cons e n))))
(define (re-ugreedy s e n mn caps k)                               ; k after the n code points before e, then fewer down to mn
  (if (< n mn) #f
      (let ((r (k e caps)))
        (cond (r r) ((= n 0) #f) (else (re-ugreedy s (re-cp-back s e) (- n 1) mn caps k))))))
(define (re-ulazy sub s e n mn mx caps k)                          ; k after the code points from e, one more each time
  (if (< n mn)
      (let ((w (re-ucp-step sub s e))) (if (< 0 w) (re-ulazy sub s (+ e w) (+ n 1) mn mx caps k) #f))
      (or (k e caps)
          (if (if (< mx 0) 1 (< n mx))
              (let ((w (re-ucp-step sub s e))) (if (< 0 w) (re-ulazy sub s (+ e w) (+ n 1) mn mx caps k) #f))
              #f))))
(define (re-urep node s i caps k)                                  ; a repetition of a code point node
  (let ((sub (re-n node 1)) (mn (re-n node 2)) (mx (re-n node 3)))
    (if (re-n node 4)
        (let ((ec (re-ucount sub s i 0 mx))) (re-ugreedy s (%car ec) (%cdr ec) mn caps k))
        (re-ulazy sub s i 0 mn mx caps k))))
(define (re-rep node s i caps k)                                   ; single-byte subs get the tight loops
  (let ((sub (re-n node 1)) (mn (re-n node 2)) (mx (re-n node 3)))
    (cond ((re-ucp? sub) (re-urep node s i caps k))
          ((if (re-single? sub) 0 1) (re-gen node s i caps k 0))
          ((re-n node 4) (re-greedy sub s i caps k (re-count sub s i mx 0) mn))
          ((< (re-count sub s i mn 0) mn) #f)
          (else (re-lazy sub s i caps k mn mx)))))
(define (re-seq items s i caps k)
  (if (%null? items) (k i caps)
      (re-match (%car items) s i caps (fn (j c) (re-seq (%cdr items) s j c k)))))
(define (re-cap caps i)                                            ; newest entry of capture i, or 0
  (cond ((%null? caps) 0) ((= (%car (%car caps)) i) (%car caps)) (else (re-cap (%cdr caps) i))))
(define (re-capval caps i) (let ((e (re-cap caps i))) (if e (%cdr e) (quote ()))))
(define (re-capvals caps i n) (if (< n i) (quote ()) (%cons (re-capval caps i) (re-capvals caps (+ i 1) n))))
(define (re-fold c ci) (if (if ci (re-upper? c) 0) (%add c 32) c))  ; ASCII case folding when ci
(define (re-same? s a b len m ci)                                  ; do the len bytes at a and b agree
  (cond ((%eq m len) 1)
        ((%eq (re-fold (%symbyte s (%add a m)) ci) (re-fold (%symbyte s (%add b m)) ci)) (re-same? s a b len (%add m 1) ci))
        (else 0)))
(define (re-backref I ci s i caps k)                               ; an unset group matches the empty string
  (let ((e (re-cap caps I)))
    (if e
        (if (%eq? (%kind (%cdr e)) (quote list))
            (let* ((v (%cdr e)) (len (%sub (%cdr v) (%car v))))
              (if (re-same? s (%car v) i len 0 ci) (k (%add i len) caps) #f))
            #f)
        (k i caps))))
; %bxy: the index just past the close matching the open at i-1, or -1; d = open depth
(define (re-bal s j x y d)
  (let ((c (%symbyte s j)))
    (cond ((< c 0) -1)
          ((= c y) (if (= d 1) (+ j 1) (re-bal s (+ j 1) x y (- d 1))))
          ((= c x) (re-bal s (+ j 1) x y (+ d 1)))
          (else (re-bal s (+ j 1) x y d)))))
(define (re-balance node s i caps k)
  (if (= (%symbyte s i) (re-n node 1))
      (let ((e (re-bal s (+ i 1) (re-n node 1) (re-n node 2) 1))) (if (< e 0) #f (k e caps)))
      #f))
(define (re-frontier set s i caps k)                               ; %f[set]: prev not in set, cur in set
  (if (re-set-match set (re-zero (%symbyte s (- i 1)))) #f
      (if (re-set-match set (re-zero (%symbyte s i))) (k i caps) #f)))
(define (re-word-at s j) (re-class? (quote word) (%symbyte s j)))
(define (re-newline? c) (if (%eq c 10) 1 (%eq c 13)))
(define (re-final-lt? s i)                                         ; the bytes from i: none, or one line terminator sequence
  (let ((c (%symbyte s i)) (d (%symbyte s (+ i 1))))
    (cond ((< c 0) 1)
          ((%eq c 10) (< d 0))
          ((%eq c 13) (if (< d 0) 1 (if (%eq d 10) (< (%symbyte s (+ i 2)) 0) 0)))
          ((%eq c 226) (if (%eq d 128) (if (re-in? (%symbyte s (+ i 2)) 168 169) (< (%symbyte s (+ i 3)) 0) 0) 0))
          (else 0))))
(define (re-wordb node s i caps k)                                 ; \b (NEG 0) or \B (NEG 1) at i
  (let ((same (%eq (re-word-at s (%sub i 1)) (re-word-at s i))))
    (if (%eq (re-n node 1) same) (k i caps) #f)))
(define (re-ahead node s i caps k)                                 ; (?=...) and (?!...): no bytes consumed
  (let ((r (re-match (re-n node 2) s i caps (fn (j c) (%cons j c)))))
    (if (%eq (re-n node 1) 0)
        (if r (k i (%cdr r)) #f)
        (if r #f (k i caps)))))
(define (re-behind-from body s i caps j)                           ; some start j..i of a match of body that ends at i
  (if (%lt j 0) #f
      (or (re-match body s j caps (fn (e c) (if (%eq e i) (%cons e c) #f)))
          (re-behind-from body s i caps (%sub j 1)))))
(define (re-behind node s i caps k)                                ; (?<=...) and (?<!...)
  (let ((r (re-behind-from (re-n node 2) s i caps i)))
    (if (%eq (re-n node 1) 0)
        (if r (k i (%cdr r)) #f)
        (if r #f (k i caps)))))
(define (re-match node s i caps k)                                 ; k(j caps) on each way the node matches at i
  (cond ((re-ucp? node) (let ((w (re-ucp-step node s i))) (if (< 0 w) (k (+ i w) caps) #f)))
        ((re-single? node) (if (re-hit? node (%symbyte s i)) (k (+ i 1) caps) #f))
        ((%eq? (%car node) (quote seq)) (re-seq (%cdr node) s i caps k))
        ((%eq? (%car node) (quote alt)) (or (re-match (re-n node 1) s i caps k) (re-match (re-n node 2) s i caps k)))
        ((%eq? (%car node) (quote rep)) (re-rep node s i caps k))
        ((%eq? (%car node) (quote group))
         (re-match (re-n node 2) s i caps (fn (j c) (k j (%cons (%cons (re-n node 1) (%cons i j)) c)))))
        ((%eq? (%car node) (quote pos)) (k i (%cons (%cons (re-n node 1) i) caps)))
        ((%eq? (%car node) (quote bol)) (if (= i 0) (k i caps) #f))
        ((%eq? (%car node) (quote eol)) (if (< (%symbyte s i) 0) (k i caps) #f))
        ((%eq? (%car node) (quote backref)) (re-backref (re-n node 1) (re-n node 2) s i caps k))
        ((%eq? (%car node) (quote lteol)) (if (re-final-lt? s i) (k i caps) #f))
        ((%eq? (%car node) (quote mbol)) (if (if (%eq i 0) 1 (re-newline? (%symbyte s (%sub i 1)))) (k i caps) #f))
        ((%eq? (%car node) (quote meol)) (if (if (%lt (%symbyte s i) 0) 1 (re-newline? (%symbyte s i))) (k i caps) #f))
        ((%eq? (%car node) (quote wordb)) (re-wordb node s i caps k))
        ((%eq? (%car node) (quote ahead)) (re-ahead node s i caps k))
        ((%eq? (%car node) (quote behind)) (re-behind node s i caps k))
        ((%eq? (%car node) (quote named)) (re-match (re-n node 2) s i caps k))
        ((%eq? (%car node) (quote balance)) (re-balance node s i caps k))
        ((%eq? (%car node) (quote frontier)) (re-frontier (re-n node 1) s i caps k))
        (else #f)))
; (re-at prog s i): the first match of prog anchored at i, as (END . CAPS), or #f
(define (re-at prog s i) (re-match (%car prog) s i (quote ()) (fn (j c) (%cons j c))))
; first match at or after i (only at i when anchored) whose end is not last: (START END CAPS) or ()
(define (re-scan prog s i anchored last)
  (let ((r (re-at prog s i)))
    (cond ((if r (if (= (%car r) last) 0 1) 0) (list i (%car r) (re-capvals (%cdr r) 1 (%cdr prog))))
          ((if anchored 1 (< (%symbyte s i) 0)) (quote ()))
          (else (re-scan prog s (+ i 1) anchored last)))))
; (re-exec prog s start anchored): (START END CAPS) or () ; END exclusive, CAPS in capture order
(define (re-exec prog s start anchored) (re-scan prog s start anchored -1))
; ---- Lua pattern front end: (lua-pat pat) -> (NODE . NCAPS) or (error . MESSAGE)
(define LP-CLASSES (quote ((97 alpha) (99 cntrl) (100 digit) (103 graph) (108 lower) (112 punct)
                           (115 space) (117 upper) (119 alnum) (120 xdigit))))  ; key: lowercase class letter
(define (lp-err m) (%cons (quote error) m))
(define (lp-tab key tab) (cond ((%null? tab) 0) ((= (%car (%car tab)) key) (%car tab)) (else (lp-tab key (%cdr tab)))))
(define (lp-cls c)                                                 ; class symbol of class letter c (any case), or 0
  (let ((e (lp-tab (if (re-upper? c) (+ c 32) c) LP-CLASSES))) (if e (%car (%cdr e)) 0)))
(define (re-err? r) (%eq? (%kind (%car r)) (quote sym)))            ; parse tuples: (VAL P N); errors (error . MSG)
(define (lp-quant node P p n)                                      ; apply a following * + - ? to a single-byte node
  (let ((c (%symbyte P p)))
    (cond ((= c 42) (list (list (quote rep) node 0 -1 #t) (+ p 1) n))
          ((= c 43) (list (list (quote rep) node 1 -1 #t) (+ p 1) n))
          ((= c 45) (list (list (quote rep) node 0 -1 #f) (+ p 1) n))
          ((= c 63) (list (list (quote rep) node 0 1 #t) (+ p 1) n))
          (else (list node p n)))))
(define (lp-setesc d)                                              ; a %d inside [...]: class, complement or byte
  (let ((cls (lp-cls d))) (if cls (if (re-upper? d) (%cons (quote not) cls) cls) (%cons d d))))
(define (lp-more item P p) (let ((r (lp-items P p 0))) (if (re-err? r) r (list (%cons item (re-n r 0)) (re-n r 1)))))
; the items of a [set] from p (first: a ] there is literal): (ITEMS P) or error
(define (lp-items P p first)
  (let ((c (%symbyte P p)) (d (%symbyte P (+ p 1))) (e (%symbyte P (+ p 2))))
    (cond ((< c 0) (lp-err "malformed pattern (missing ']')"))
          ((if (= c 93) (= first 0) 0) (list (quote ()) (+ p 1)))
          ((= c 37) (if (< d 0) (lp-err "malformed pattern (ends with '%')") (lp-more (lp-setesc d) P (+ p 2))))
          ((if (= d 45) (if (< e 0) 0 (if (= e 93) 0 1)) 0) (lp-more (%cons c e) P (+ p 3)))
          (else (lp-more (%cons c c) P (+ p 1))))))
(define (lp-set P p)                                               ; p after '[': (SET P) or error
  (let* ((neg (= (%symbyte P p) 94)) (r (lp-items P (if neg (+ p 1) p) 1)))
    (if (re-err? r) r (list (list (quote set) (if neg #t #f) (re-n r 0)) (re-n r 1)))))
(define (lp-setatom P p n)
  (let ((r (lp-set P p))) (if (re-err? r) r (lp-quant (re-n r 0) P (re-n r 1) n))))
(define (lp-frontier P p n)                                        ; p at the '[' of %f[set]
  (if (= (%symbyte P p) 91)
      (let ((r (lp-set P (+ p 1)))) (if (re-err? r) r (list (list (quote frontier) (re-n r 0)) (re-n r 1) n)))
      (lp-err "missing '[' after '%f' in pattern")))
(define (lp-escape P p n)                                          ; p at a %
  (let ((d (%symbyte P (+ p 1))) (c (%symbyte P (+ p 2))) (e (%symbyte P (+ p 3))))
    (cond ((< d 0) (lp-err "malformed pattern (ends with '%')"))
          ((= d 98) (if (if (< c 0) 1 (< e 0)) (lp-err "malformed pattern (missing arguments to '%b')")
                        (list (list (quote balance) c e) (+ p 4) n)))
          ((= d 102) (lp-frontier P (+ p 2) n))
          ((re-in? d 48 57)
           (if (if (< d 49) 1 (< n (- d 48))) (lp-err (%symcat "invalid capture index %" (%symbytes (list d))))
               (list (list (quote backref) (- d 48) 0) (+ p 2) n)))
          ((lp-cls d) (lp-quant (list (quote set) (if (re-upper? d) #t #f) (list (lp-cls d))) P (+ p 2) n))
          (else (lp-quant (list (quote chr) d) P (+ p 2) n)))))
(define (lp-group P p n)                                           ; p at '(' (not ()): capture n+1
  (let ((r (lp-seq P (+ p 1) (+ n 1))))
    (cond ((re-err? r) r)
          ((= (%symbyte P (re-n r 1)) 41)
           (list (list (quote group) (+ n 1) (%cons (quote seq) (re-n r 0))) (+ (re-n r 1) 1) (re-n r 2)))
          (else (lp-err "unfinished capture")))))
(define (lp-item P p n)                                            ; one item at p: (NODE P N) or error
  (let ((c (%symbyte P p)) (d (%symbyte P (+ p 1))))
    (cond ((= c 40) (if (= d 41) (list (list (quote pos) (+ n 1)) (+ p 2) (+ n 1)) (lp-group P p n)))
          ((if (= c 36) (< d 0) 0) (list (quote (eol)) (+ p 1) n))
          ((= c 37) (lp-escape P p n))
          ((= c 91) (lp-setatom P (+ p 1) n))
          ((= c 46) (lp-quant (quote (any)) P (+ p 1) n))
          (else (lp-quant (list (quote chr) c) P (+ p 1) n)))))
(define (lp-seq P p n)                                             ; items up to ')' or the end: (NODES P N)
  (if (if (< (%symbyte P p) 0) 1 (= (%symbyte P p) 41)) (list (quote ()) p n)
      (let ((r (lp-item P p n)))
        (if (re-err? r) r
            (let ((rest (lp-seq P (re-n r 1) (re-n r 2))))
              (if (re-err? rest) rest (list (%cons (re-n r 0) (re-n rest 0)) (re-n rest 1) (re-n rest 2))))))))
(define (lua-pat-at P p)                                           ; compile P from byte p (no anchor handling)
  (let ((r (lp-seq P p 0)))
    (cond ((re-err? r) r)
          ((= (%symbyte P (re-n r 1)) 41) (lp-err "invalid pattern capture"))
          (else (%cons (%cons (quote seq) (re-n r 0)) (re-n r 2))))))
(define (lua-anchored? pat) (= (%symbyte pat 0) 94))               ; a leading ^ anchors find and gsub
(define (lua-pat pat) (lua-pat-at pat (if (lua-anchored? pat) 1 0)))
; ---- Lua cores. Captures come out as symbols (substrings) or ints (positions); gsub builds its
; result as a reversed list of bytes, joined once.
(define (pat-find s pat init)                                      ; () or (START END CAPS); init past the end: ()
  (let ((prog (lua-pat pat)))
    (cond ((re-err? prog) prog)
          ((if (< init 1) 0 (< (%symbyte s (- init 1)) 0)) (quote ()))
          (else (re-scan prog s init (lua-anchored? pat) -1)))))
(define (pat-gmatch-next s pat pos last)                           ; next match from pos not ending at last
  (let ((prog (lua-pat-at pat 0))) (if (re-err? prog) prog (re-scan prog s pos 0 last))))
(define (re-rev xs acc) (if (%null? xs) acc (re-rev (%cdr xs) (%cons (%car xs) acc))))
(define (re-push acc s a b) (if (< a b) (re-push (%cons (%symbyte s a) acc) s (+ a 1) b) acc))
(define (re-push-rest acc s a)                                     ; bytes of s from a to its end
  (let ((c (%symbyte s a))) (if (< c 0) acc (re-push-rest (%cons c acc) s (+ a 1)))))
(define (re-push-sym acc v k)                                      ; bytes of symbol v from index k
  (let ((c (%symbyte v k))) (if (< c 0) acc (re-push-sym (%cons c acc) v (+ k 1)))))
(define (re-substr s a b) (%symbytes (re-rev (re-push (quote ()) s a b) (quote ()))))
(define (lp-subval s v) (if (%eq? (%kind v) (quote list)) (re-substr s (%car v) (%cdr v)) v))
(define (lp-subs s vals) (if (%null? vals) (quote ()) (%cons (lp-subval s (%car vals)) (lp-subs s (%cdr vals)))))
(define (lp-repl acc s prog a e caps repl)                         ; acc plus the replacement of s[a..e)
  (let ((v (repl (if (= (%cdr prog) 0) (list (re-substr s a e)) (lp-subs s (re-capvals caps 1 (%cdr prog)))))))
    (if v (re-push-sym acc v 0) (re-push acc s a e))))
(define (lp-finish s src acc n) (%cons (%symbytes (re-rev (re-push-rest acc s src) (quote ()))) n))
; Lua 5.4 str_gsub loop: a match whose end is the previous match end is skipped (one byte copied)
(define (lp-gsub prog s anch repl max src last n acc)
  (if (if (< max 0) 0 (<= max n)) (lp-finish s src acc n)
      (let ((r (re-at prog s src)))
        (if (if r (if (= (%car r) last) 0 1) 0)
            (let* ((e (%car r)) (acc2 (lp-repl acc s prog src e (%cdr r) repl)))
              (if anch (lp-finish s e acc2 (+ n 1)) (lp-gsub prog s anch repl max e e (+ n 1) acc2)))
            (if (< (%symbyte s src) 0) (lp-finish s src acc n)
                (let ((acc2 (%cons (%symbyte s src) acc)))
                  (if anch (lp-finish s (+ src 1) acc2 n) (lp-gsub prog s anch repl max (+ src 1) last n acc2))))))))
(define (pat-gsub s pat repl max)                                  ; (RESULT . COUNT); max -1: no limit
  (let ((prog (lua-pat pat)))
    (if (re-err? prog) prog (lp-gsub prog s (lua-anchored? pat) repl max 0 -1 0 (quote ())))))
