; string.qc: the basic string functions (lstrlib.c); patterns and format are Rust natives.

(define BYTE-MAX 255)
(define SLICE-MAX 2147483647)

; A relative start position (posrelatI): negative counts from the end, 0 and before the start
; become 1.
(define (start-pos pos len)
  (cond ((> pos 0) pos)
        ((or (= pos 0) (< pos (- 0 len))) 1)
        (else (+ (+ len pos) 1))))

; A relative end position (getendpos): clamped to the string.
(define (end-pos pos len)
  (cond ((> pos len) len)
        ((>= pos 0) pos)
        ((< pos (- 0 len)) 0)
        (else (+ (+ len pos) 1))))

(defnative (string.len ...)
  (str-len (check-str (get-va 0) 0 "string.len" (nargs))))

(defnative (string.sub ...)
  (let ((n (nargs)) (s (check-str (get-va 0) 0 "string.sub" (nargs))))
    (let ((len (str-len s)))
      (let ((first (start-pos (check-int (get-va 1) 1 "string.sub" n) len))
            (last (end-pos (opt-int (get-va 2) 2 "string.sub" -1 n) len)))
        (str-sub s first last)))))

; The bytes s[first..last] as all values.
(define (bytes-of s first last)
  (let ((parts (table)) (i first))
    (while (<= i last)
      (put! parts (+ (- i first) 1) (str-byte s i))
      (set! i (+ i 1)))
    (return* (spread* parts (+ (- last first) 1)))))

(defnative (string.byte ...)
  (let ((n (nargs)) (s (check-str (get-va 0) 0 "string.byte" (nargs))))
    (let ((len (str-len s)))
      (let ((first (start-pos (opt-int (get-va 1) 1 "string.byte" 1 n) len)))
        (let ((last (end-pos (opt-int (get-va 2) 2 "string.byte" first n) len)))
          (cond ((> first last) (return))
                ((= first last) (str-byte s first))
                ((>= (- last first) SLICE-MAX) (lib-error "string slice too long"))
                (else (bytes-of s first last))))))))

(defnative (string.char ...)
  (let ((n (nargs)) (out "") (i 0))
    (while (< i n)
      (let ((c (check-int (get-va i) i "string.char" n)))
        (if (or (< c 0) (> c BYTE-MAX)) (arg-error i "string.char" "value out of range"))
        (set! out (if (= i 0) (str-char c) (.. out (str-char c)))))
      (set! i (+ i 1)))
    out))

(defnative (string.rep ...)
  (let ((n (nargs)))
    (let ((s (check-str (get-va 0) 0 "string.rep" n))
          (count (check-int (get-va 1) 1 "string.rep" n))
          (sep (opt-str (get-va 2) 2 "string.rep" "" n)))
      (let ((out (str-rep s count sep)))
        (if out out (lib-error "resulting string too large"))))))

(defnative (string.reverse ...) (str-reverse (check-str (get-va 0) 0 "string.reverse" (nargs))))
(defnative (string.lower ...) (str-lower (check-str (get-va 0) 0 "string.lower" (nargs))))
(defnative (string.upper ...) (str-upper (check-str (get-va 0) 0 "string.upper" (nargs))))
