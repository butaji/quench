; text.qc: the text operations Lua's string library and JS's String.prototype share, on the kernel's text model
; (a string is an interned symbol). Base interface: (tlen s) (tcode s i) (tfrom codes) (tcat a b); every other
; function is written on these. Indexes 0-based, ranges [i, j); out-of-range indexes clamp into the string.
; No errors: () for no result, -1 for not found. Results are built by consing codes, then one tfrom (tbuild).
; Byte-level cuts that split a UTF-8 character fault in %symbytes (the model's rule), so keep cuts on characters.
(define (tcode s i) (%symbyte s i))                ; byte i of s, -1 past the end or for negative i
(define (tfrom codes) (%symbytes codes))           ; the symbol of a list of byte codes (0..255)
(define (tcat a b) (%symcat a b))                  ; a then b
(define (tlen s) (%byte-len s))                 ; byte count
(define (tclip x lo hi) (cond ((< x lo) lo) ((< hi x) hi) (else x)))   ; x clamped into [lo, hi]
(define (trev xs acc) (if (%null? xs) acc (trev (%cdr xs) (%cons (%car xs) acc))))  ; xs reversed onto acc
(define (tbuild acc) (%symbytes (trev acc '())))       ; codes accumulated in reverse -> symbol, one tfrom
(define (tpush-range s a b acc) (if (<= b a) acc (tpush-range s (+ a 1) b (%cons (%symbyte s a) acc))))  ; [a,b) onto acc
(define (tpush s acc) (tpush-range s 0 (%byte-len s) acc))   ; all bytes of s onto acc (push in forward order)
(define (tcodes-back s a b acc) (if (<= b a) acc (tcodes-back s a (- b 1) (%cons (%symbyte s (- b 1)) acc))))
(define (tpiece s a b) (%symbytes (tcodes-back s a b '())))  ; the substring [a, b), no clamp
(define (tcodes s i j)                             ; codes of [i, j) as a list, clamped
  (let* ((n (%byte-len s)) (a (tclip i 0 n)) (b (tclip j a n))) (tcodes-back s a b '())))
(define (tsub s i j) (%symbytes (tcodes s i j)))       ; [i, j) clamped; j < i gives ""
(define (tjoin-acc xs sep acc)                     ; xs nonempty: pieces and separators pushed in order
  (if (%null? (%cdr xs)) (tpush (%car xs) acc)
      (tjoin-acc (%cdr xs) sep (tpush sep (tpush (%car xs) acc)))))
(define (tjoin xs sep) (if (%null? xs) "" (tbuild (tjoin-acc xs sep '()))))   ; xs: list of symbols
(define (trep-acc s sep k acc)                     ; k >= 1 copies of s with sep between, onto acc
  (if (< k 2) (tpush s acc) (trep-acc s sep (- k 1) (tpush sep (tpush s acc)))))
(define (trep s n sep)                             ; n copies of s, sep between; n < 1 gives ""
  (if (if (< n 1) 1 (= 0 (+ (%byte-len s) (%byte-len sep)))) "" (tbuild (trep-acc s sep n '()))))
(define (treverse s) (%symbytes (tpush s '())))        ; codes pushed forward come out reversed
(define (tshift c lo hi d) (if (<= lo c) (if (<= c hi) (+ c d) c) c))
(define (tcase s k acc lo hi d)                    ; s with codes in [lo, hi] moved by d, from k on
  (let ((c (%symbyte s k))) (if (< c 0) acc (tcase s (+ k 1) (%cons (tshift c lo hi d) acc) lo hi d))))
(define (tupper s) (tbuild (tcase s 0 '() 97 122 -32)))   ; ASCII a-z only
(define (tlower s) (tbuild (tcase s 0 '() 65 90 32)))     ; ASCII A-Z only
(define (tmatch-at s pat k j m)                    ; 1 if pat[j, m) matches s at k+j.. (past-end never matches)
  (if (<= m j) 1 (if (= (%symbyte s (+ k j)) (%symbyte pat j)) (tmatch-at s pat k (+ j 1) m) 0)))
(define (tfind-from s pat k last m)                ; first match at k..last (inclusive), or -1
  (cond ((< last k) -1) ((tmatch-at s pat k 0 m) k) (else (tfind-from s pat (+ k 1) last m))))
(define (tfind s pat start)                        ; first index >= start (start < 0 is 0), or -1; "" at start
  (let* ((n (%byte-len s)) (m (%byte-len pat))) (tfind-from s pat (if (< start 0) 0 start) (- n m) m)))
(define (tfind-back s pat k m)                     ; last match at k or below, or -1
  (cond ((< k 0) -1) ((tmatch-at s pat k 0 m) k) (else (tfind-back s pat (- k 1) m))))
(define (tfind-last s pat start)                   ; last index <= start (clamped to len-m; start < 0 is -1), or -1
  (let* ((n (%byte-len s)) (m (%byte-len pat))) (tfind-back s pat (if (< start (- n m)) start (- n m)) m)))
(define (tprefix? s p) (if (tmatch-at s p 0 0 (%byte-len p)) #t #f))
(define (tsuffix? s p)
  (let* ((n (%byte-len s)) (m (%byte-len p))) (if (< (- n m) 0) #f (if (tmatch-at s p (- n m) 0 m) #t #f))))
(define (tcount-go s pat n m k c)                  ; matches from k on, non-overlapping; "" counts every position
  (let ((f (tfind-from s pat k (- n m) m))) (if (< f 0) c (tcount-go s pat n m (if (< 0 m) (+ f m) (+ f 1)) (+ c 1)))))
(define (tcount s pat) (let* ((n (%byte-len s)) (m (%byte-len pat))) (tcount-go s pat n m 0 0)))
(define (treplace-go s pat rep n m k acc all?)     ; copy up to the next match, write rep, continue or stop
  (let ((f (tfind-from s pat k (- n m) m)))
    (if (< f 0) (tpush-range s k n acc)
        (let ((acc2 (tpush rep (tpush-range s k f acc))))
          (cond ((if all? 0 1) (tpush-range s (+ f m) n acc2))
                ((< 0 m) (treplace-go s pat rep n m (+ f m) acc2 all?))
                ((< f n) (treplace-go s pat rep n m (+ f 1) (tpush-range s f (+ f 1) acc2) all?))
                (else acc2))))))
(define (treplace s pat rep all?)                  ; first (or every) plain occurrence of pat replaced by rep
  (let* ((n (%byte-len s)) (m (%byte-len pat))) (tbuild (treplace-go s pat rep n m 0 '() all?))))
(define (tsplit-bytes s k acc) (if (< k 0) acc (tsplit-bytes s (- k 1) (%cons (tpiece s k (+ k 1)) acc))))
(define (tsplit-go s sep n m pos acc)              ; pieces between separators, reversed in acc
  (let ((k (tfind-from s sep pos (- n m) m)))
    (if (< k 0) (trev (%cons (tpiece s pos n) acc) '())
        (tsplit-go s sep n m (+ k m) (%cons (tpiece s pos k) acc)))))
(define (tsplit s sep)                             ; JS split: "a,b," -> (a b ""); "" by "" -> (); "" by "," -> ("")
  (let ((n (%byte-len s)) (m (%byte-len sep)))
    (cond ((= m 0) (if (= n 0) '() (tsplit-bytes s (- n 1) '())))
          (else (tsplit-go s sep n m 0 '())))))
(define (tascii-space? c) (if (= c 32) #t (if (<= 9 c) (if (<= c 13) #t #f) #f)))   ; C isspace
(define (tskip-start s ws? k n) (if (< k n) (if (ws? (%symbyte s k)) (tskip-start s ws? (+ k 1) n) k) k))
(define (tskip-end s ws? e lo) (if (< lo e) (if (ws? (%symbyte s (- e 1))) (tskip-end s ws? (- e 1) lo) e) e))
(define (ttrim s ws?) (let* ((n (%byte-len s)) (a (tskip-start s ws? 0 n))) (tpiece s a (tskip-end s ws? n a))))
(define (ttrim-start s ws?) (let ((n (%byte-len s))) (tpiece s (tskip-start s ws? 0 n) n)))
(define (ttrim-end s ws?) (let ((n (%byte-len s))) (tpiece s 0 (tskip-end s ws? n 0))))
(define (tcmp-from a b k)
  (let ((x (%symbyte a k)) (y (%symbyte b k)))
    (cond ((< x 0) (if (< y 0) 0 -1)) ((< y 0) 1) ((< x y) -1) ((< y x) 1) (else (tcmp-from a b (+ k 1))))))
(define (tcmp a b) (tcmp-from a b 0))             ; -1, 0, 1 by bytes (a prefix is less)
(define (tpush-pad fill fl t cnt acc)              ; cnt bytes of fill, cycling, onto acc
  (if (<= cnt 0) acc (tpush-pad fill fl (if (< (+ t 1) fl) (+ t 1) 0) (- cnt 1) (%cons (%symbyte fill t) acc))))
(define (tpad s n fill start?)                     ; JS padStart/padEnd: fill truncated; "" fill or n <= len gives s
  (let* ((len (%byte-len s)) (fl (%byte-len fill)) (cnt (- n len)))
    (if (if (<= n len) 1 (= fl 0)) s
        (tbuild (if start? (tpush-range s 0 len (tpush-pad fill fl 0 cnt '()))
                    (tpush-pad fill fl 0 cnt (tpush-range s 0 len '())))))))
(define (tpad-start s n fill) (tpad s n fill #t))
(define (tpad-end s n fill) (tpad s n fill #f))
(define (tdigit-char d) (if (< d 10) (+ 48 d) (+ 87 d)))   ; 0..35 -> 0-9 a-z
(define (tint-digits m radix acc)                  ; digits of m (m <= 0), least significant pushed first
  (if (= m 0) acc (tint-digits (/ m radix) radix (%cons (tdigit-char (%neg (%rem m radix))) acc))))
(define (tint->text n radix)                       ; n in radix 2..36 (radix else ()), lowercase digits, - for n < 0
  (if (if (< radix 2) 1 (< 36 radix)) '()
      (let ((codes (tint-digits (if (< 0 n) (%neg n) n) radix '())))
        (tfrom (cond ((%null? codes) '(48)) ((< n 0) (%cons 45 codes)) (else codes))))))
(define (tdigit-val c)                             ; 0-9 a-z A-Z as 0..35, else -1
  (cond ((if (<= 48 c) (<= c 57) 0) (- c 48))
        ((if (<= 97 c) (<= c 122) 0) (- c 87))
        ((if (<= 65 c) (<= c 90) 0) (- c 55))
        (else -1)))
(define (tdigit c radix) (let ((v (tdigit-val c))) (if (if (<= 0 v) (< v radix) 0) v -1)))
(define (tdigits-go s k b radix v)                 ; value of the digits in [k, b), or () if one is not a digit
  (if (<= b k) v
      (let ((d (tdigit (tcode s k) radix)))
        (if (< d 0) '() (tdigits-go s (+ k 1) b radix (+ (* v radix) d))))))
(define (ttext->int s i j radix)                   ; optional - or + then radix digits in [i, j); () if none or invalid
  (let* ((n (tlen s)) (a (tclip i 0 n)) (b (tclip j a n)) (c (if (< a b) (tcode s a) 0))
         (start (+ a (if (= c 45) 1 (= c 43)))) (r (tdigits-go s start b radix 0)))
    (cond ((if (< radix 2) 1 (< 36 radix)) '()) ((<= b start) '()) ((%null? r) '())
          ((= c 45) (%neg r)) (else r))))
