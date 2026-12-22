; u16.qc: the one string kind for JS and Lua. A string is a symbol of UTF-8 bytes (WTF-8: a lone surrogate is its
; 3-byte form). JS lengths and indexes count 16-bit units: a four-byte character is a surrogate pair of two units.
; Words: str-ascii? u16-len u16-at cp-at u16-slice u16->byte byte->u16 str-of-units str-of-cps. An ASCII string is the
; fast path (unit index = byte index). The walks below find a unit by a byte walk from the start; the ASCII mark and
; the position index replace the walk when they land.

(define (u16-bw c) (cond ((< c 192) 1) ((< c 224) 2) ((< c 240) 3) (else 4)))   ; byte width of the character led by c
(define (u16-units c) (if (< c 240) 1 2))                                       ; units of that character
(define (u16-high? u) (if (< u 55296) 0 (if (< u 56320) 1 0)))                  ; U+D800..U+DBFF
(define (u16-low? u) (if (< u 56320) 0 (if (< u 57344) 1 0)))                   ; U+DC00..U+DFFF
(define (u16-hi cp) (+ 55296 (%shr (- cp 65536) 10)))                           ; high surrogate of an astral cp
(define (u16-lo cp) (+ 56320 (%and (- cp 65536) 1023)))                         ; low surrogate of an astral cp
(define (u16-pair hi lo) (+ 65536 (+ (* (- hi 55296) 1024) (- lo 56320))))

; 1 when every byte of s is below 128
(define (str-ascii? s) (u16-ascii-go s 0 (%byte-len s)))
(define (u16-ascii-go s i n) (if (< i n) (if (< (%symbyte s i) 128) (u16-ascii-go s (+ i 1) n) 0) 1))

; the UTF-8 (WTF-8) bytes of cp pushed onto acc, reversed as tbuild expects
(define (u16-utf8-push cp acc)
  (cond ((< cp 128) (%cons cp acc))
        ((< cp 2048) (%cons (+ 128 (%and cp 63)) (%cons (+ 192 (%shr cp 6)) acc)))
        ((< cp 65536) (%cons (+ 128 (%and cp 63)) (%cons (+ 128 (%and (%shr cp 6) 63)) (%cons (+ 224 (%shr cp 12)) acc))))
        (else (%cons (+ 128 (%and cp 63)) (%cons (+ 128 (%and (%shr cp 6) 63))
                     (%cons (+ 128 (%and (%shr cp 12) 63)) (%cons (+ 240 (%shr cp 18)) acc)))))))
(define (u16-cp-str cp) (tbuild (u16-utf8-push cp (quote ()))))

; the code point of the character at byte b, led by c
(define (u16-cp-at-byte s b c)
  (let ((w (u16-bw c)))
    (cond ((= w 1) c)
          ((= w 2) (+ (* (- c 192) 64) (- (%symbyte s (+ b 1)) 128)))
          ((= w 3) (+ (* (- c 224) 4096) (+ (* (- (%symbyte s (+ b 1)) 128) 64) (- (%symbyte s (+ b 2)) 128))))
          (else (+ (* (- c 240) 262144) (+ (* (- (%symbyte s (+ b 1)) 128) 4096)
                                           (+ (* (- (%symbyte s (+ b 2)) 128) 64) (- (%symbyte s (+ b 3)) 128))))))))

; the units of s: the byte where the character holding unit i starts, and 1 when i is its low half: (byte . half)
(define (u16-pos s i)
  (if (str-ascii? s) (%cons (tclip i 0 (%byte-len s)) 0) (u16-pos-go s 0 0 i)))
(define (u16-pos-go s b u i)
  (let* ((c (%symbyte s b)) (n (u16-units c)))
    (cond ((< c 0) (%cons b 0))
          ((< i (+ u n)) (%cons b (if (= i u) 0 1)))
          (else (u16-pos-go s (+ b (u16-bw c)) (+ u n) i)))))

; the number of units of s
(define (u16-len s) (if (str-ascii? s) (%byte-len s) (u16-count s 0 0)))
(define (u16-count s b acc)
  (let ((c (%symbyte s b)))
    (if (< c 0) acc (u16-count s (+ b (u16-bw c)) (+ acc (u16-units c))))))

; the code unit at unit index i, or -1 outside s
(define (u16-at s i)
  (let* ((p (u16-pos s i)) (b (%car p)) (c (%symbyte s b)))
    (if (if (< i 0) 1 (< c 0)) -1
        (let ((cp (u16-cp-at-byte s b c)))
          (cond ((< cp 65536) cp)
                ((= (%cdr p) 0) (u16-hi cp))
                (else (u16-lo cp)))))))

; (cp . w): the code point starting at unit i and its width in units (1 or 2); (-1 . 0) outside s.
; A high surrogate followed by a low one is one code point, whether stored as a pair or as two WTF-8 halves.
(define (cp-at s i)
  (let* ((p (u16-pos s i)) (b (%car p)) (c (%symbyte s b)))
    (cond ((if (< i 0) 1 (< c 0)) (%cons -1 0))
          ((= (%cdr p) 1) (%cons (u16-lo (u16-cp-at-byte s b c)) 1))
          (else
           (let ((cp (u16-cp-at-byte s b c)))
             (cond ((>= cp 65536) (%cons cp 2))
                   ((if (u16-high? cp) (u16-low? (u16-at s (+ i 1))) 0) (%cons (u16-pair cp (u16-at s (+ i 1))) 2))
                   (else (%cons cp 1))))))))

; the units a..b of s, clamped into the string: a split pair or a lone surrogate is its WTF-8 3-byte form
(define (u16-slice s a b0)
  (let* ((n (u16-len s)) (a1 (tclip a 0 n)) (b (tclip b0 0 n)))
    (cond ((<= b a1) (tsub s 0 0))
          ((str-ascii? s) (tsub s a1 b))
          (else (u16-slice-go s a1 b)))))
(define (u16-slice-go s a b)
  (let* ((pa (u16-pos s a)) (pb (u16-pos s b)) (ba (%car pa)) (bb (%car pb))
         (pre (if (= (%cdr pa) 1) (u16-cp-str (u16-lo (u16-cp-at-byte s ba (%symbyte s ba)))) (tsub s 0 0)))
         (from (if (= (%cdr pa) 1) (+ ba 4) ba))
         (suf (if (= (%cdr pb) 1) (u16-cp-str (u16-hi (u16-cp-at-byte s bb (%symbyte s bb)))) (tsub s 0 0))))
    (%symcat (%symcat pre (tsub s from bb)) suf)))

; the byte where unit i begins: the first byte of the character at or after unit i (len's byte length past the end)
(define (u16->byte s i)
  (let ((p (u16-pos s i))) (if (= (%cdr p) 1) (+ (%car p) 4) (%car p))))
; the unit index of byte b: the units of the characters that start before b
(define (byte->u16 s b) (u16-count-to s 0 0 b))
(define (u16-count-to s p acc b)
  (if (< p b)
      (let ((c (%symbyte s p)))
        (if (< c 0) acc (u16-count-to s (+ p (u16-bw c)) (+ acc (u16-units c)) b)))
      acc))

; the string of code points (or code units: the same thing). A high surrogate followed by a low one is
; one character; a lone surrogate keeps its 3-byte form.
(define (u16-pair-here? cps)
  (if (%null? (%cdr cps)) 0 (if (u16-high? (%car cps)) (u16-low? (%car (%cdr cps))) 0)))
(define (u16-cps-acc cps acc)
  (cond ((%null? cps) acc)
        ((u16-pair-here? cps) (u16-cps-acc (%cdr (%cdr cps)) (u16-utf8-push (u16-pair (%car cps) (%car (%cdr cps))) acc)))
        (else (u16-cps-acc (%cdr cps) (u16-utf8-push (%car cps) acc)))))
(define (str-of-cps cps) (tbuild (u16-cps-acc cps (quote ()))))
(define (str-of-units us) (str-of-cps us))
; JS string concatenation: a trailing lone high surrogate of a meets a leading lone low surrogate of b
; (both 3-byte WTF-8, lead byte ED) and they join into the one 4-byte character; otherwise plain bytes
(define WTF8-SURROGATE-LEAD 237)
(define (u16-3byte s i) (%or (%shl (%and (%symbyte s i) 15) 12) (%or (%shl (%and (%symbyte s (+ i 1)) 63) 6) (%and (%symbyte s (+ i 2)) 63))))
(define (u16-ends-high? a n) (if (< n 3) 0 (if (%eq? (%symbyte a (- n 3)) WTF8-SURROGATE-LEAD) (u16-high? (u16-3byte a (- n 3))) 0)))
(define (u16-starts-low? b) (if (%eq? (%symbyte b 0) WTF8-SURROGATE-LEAD) (u16-low? (u16-3byte b 0)) 0))
(define (str-cat a b)
  (let ((n (%byte-len a)))
    (if (if (u16-ends-high? a n) (u16-starts-low? b) 0)
        (%symcat (%symcat (u16-slice a 0 (- (u16-len a) 1)) (u16-cp-str (u16-pair (u16-3byte a (- n 3)) (u16-3byte b 0))))
                 (u16-slice b 1 (u16-len b)))
        (%symcat a b))))
