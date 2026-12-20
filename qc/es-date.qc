; es-date.qc: 100% Pure QuenchCode Date & civil calendar (UTC).

(define ES-DATE-BRAND (table))
(define ES-DATE-DAY-MS 86400000)
(define ES-DATE-MAX-MS 8640000000000000)
(define ES-DATE-DAYS "SunMonTueWedThuFriSat")
(define ES-DATE-MONTHS "JanFebMarAprMayJunJulAugSepOctNovDec")

(define (es-date-finite? v) (and (es-num? v) (js-float-is-finite v)))

(define (es-date-time-clip t)
  (if (or (not (es-date-finite? t)) (> (if (< t 0) (- 0 t) t) ES-DATE-MAX-MS)) ES-NAN
      (let ((tr (es-trunc t))) (if (= tr 0) 0 tr))))

(define (es-date-require this)
  (rawget (es-require-slot this ES-DATE-BRAND "this is not a Date object") ES-PRIM-VAL))

(define (es-days-from-civil y m d)
  (let ((y1 (if (<= m 2) (- y 1) y)) (mp (+ m (if (> m 2) -3 9))))
    (let ((era (es-idiv y1 400)) (doy (+ (es-idiv (+ (* 153 mp) 2) 5) d -1)))
      (let ((yoe (- y1 (* era 400))))
        (+ (* era 146097) (* yoe 365) (es-idiv yoe 4) (- (es-idiv yoe 100)) doy -719468)))))

(define (es-civil-from-days z)
  (let ((z1 (+ z 719468)))
    (let ((era (es-idiv z1 146097)))
      (let ((doe (- z1 (* era 146097))))
        (let ((yoe (es-idiv (+ doe (- (es-idiv doe 1460)) (es-idiv doe 36524) (- (es-idiv doe 146096))) 365)))
          (let ((y (+ yoe (* era 400))) (doy (- doe (+ (* 365 yoe) (es-idiv yoe 4) (- (es-idiv yoe 100))))))
            (let ((mp (es-idiv (+ (* 5 doy) 2) 153)))
              (let ((d (+ doy (- (es-idiv (+ (* 153 mp) 2) 5)) 1)) (m (+ mp (if (< mp 10) 3 -9))))
                (es-args-3 (if (<= m 2) (+ y 1) y) m d)))))))))

(define (es-date-parts ms)
  (let ((days (ES-MATH-FLOOR (/ ms ES-DATE-DAY-MS))))
    (let ((rem (- ms (* days ES-DATE-DAY-MS)))
          (ymd (es-civil-from-days days))
          (dow (let ((r (es-mod (+ days 4) 7))) (if (< r 0) (+ r 7) r))))
      (record "0" (es-arg ymd 0) "1" (- (es-arg ymd 1) 1) "2" (es-arg ymd 2) "3" dow
              "4" (es-idiv rem 3600000) "5" (es-mod (es-idiv rem 60000) 60)
              "6" (es-mod (es-idiv rem 1000) 60) "7" (es-mod rem 1000) "length" 8))))

(define (es-date-get-part d idx)
  (let ((v (es-date-require d)))
    (if (not (es-date-finite? v)) ES-NAN (es-arg (es-date-parts v) idx))))

(define (es-date-pad4-iso n)
  (cond ((< n 0) (.. "-" (es-pad-zero (- 0 n) 6)))
        ((> n 9999) (.. "+" (es-pad-zero n 6)))
        (else (es-pad-zero n 4))))
(define (es-date-pad4-str n) (if (< n 0) (.. "-" (es-pad-zero (- 0 n) 4)) (es-pad-zero n 4)))
(define (es-date-slice3 s idx) (js-str-slice s (* idx 3) (+ (* idx 3) 3)))
(define (es-date-hms p) (.. (es-pad-zero (es-arg p 4) 2) ":" (es-pad-zero (es-arg p 5) 2) ":" (es-pad-zero (es-arg p 6) 2)))

(define (es-date-fmt-iso ms)
  (let ((p (es-date-parts ms)))
    (.. (es-date-pad4-iso (es-arg p 0)) "-" (es-pad-zero (+ (es-arg p 1) 1) 2) "-" (es-pad-zero (es-arg p 2) 2)
        "T" (es-date-hms p) "." (es-pad-zero (es-arg p 7) 3) "Z")))

(define (es-date-fmt-utc ms)
  (let ((p (es-date-parts ms)))
    (.. (es-date-slice3 ES-DATE-DAYS (es-arg p 3)) ", " (es-pad-zero (es-arg p 2) 2) " "
        (es-date-slice3 ES-DATE-MONTHS (es-arg p 1)) " " (es-date-pad4-str (es-arg p 0)) " " (es-date-hms p) " GMT")))

(define (es-date-fmt-date ms)
  (let ((p (es-date-parts ms)))
    (.. (es-date-slice3 ES-DATE-DAYS (es-arg p 3)) " " (es-date-slice3 ES-DATE-MONTHS (es-arg p 1)) " "
        (es-pad-zero (es-arg p 2) 2) " " (es-date-pad4-str (es-arg p 0)))))

(define (es-date-fmt-time ms) (.. (es-date-hms (es-date-parts ms)) " GMT+0000 (Coordinated Universal Time)"))
(define (es-date-fmt-str ms) (.. (es-date-fmt-date ms) " " (es-date-fmt-time ms)))

(define (es-date-all-finite? a i n)
  (let loop ((j i)) (js-tick) (or (>= j n) (and (es-date-finite? (es-arg a j)) (loop (+ j 1))))))

(define (es-date-ms-from-arr p)
  (if (not (es-date-all-finite? p 0 8)) ES-NAN
      (let ((yi (es-trunc (es-arg p 0))) (mi0 (es-trunc (es-arg p 1))) (di (es-trunc (es-arg p 2)))
            (hi (es-trunc (es-arg p 4))) (mii (es-trunc (es-arg p 5)))
            (si (es-trunc (es-arg p 6))) (msi (es-trunc (es-arg p 7))))
        (let ((ym (+ yi (ES-MATH-FLOOR (/ mi0 12)))) (mm (let ((r (es-mod mi0 12))) (if (< r 0) (+ r 12) r))))
          (let ((day (+ (es-days-from-civil ym (+ mm 1) 1) (- di 1)))
                (time (+ (* hi 3600000.0) (* mii 60000.0) (* si 1000.0) (+ msi 0.0))))
            (es-date-time-clip (+ (* day 86400000.0) time)))))))

(define (es-date-ms-from-parts y m0 d h mi s ms)
  (es-date-ms-from-arr (record "0" y "1" m0 "2" d "3" 0 "4" h "5" mi "6" s "7" ms "length" 8)))

(define (es-date-set-parts obj y m0 d h mi s ms)
  (let ((nt (es-date-ms-from-parts y m0 d h mi s ms))) (rawset obj ES-PRIM-VAL nt) nt))

; ---- unified parameterized set* engine ----

(define (es-date-coerce-n args i n out)
  (let loop ((j i)) (js-tick) (if (>= j n) out (do (es-arr-push out (es-to-num (es-arg args j))) (loop (+ j 1))))))

(define (es-date-apply-set p vals i idx n)
  (let loop ((j i) (k idx)) (js-tick) (when (< j n) (es-arr-set p k (es-arg vals j)) (loop (+ j 1) (+ k 1)))))

(define (es-date-set-field obj args start-idx max-args allow-invalid)
  (let ((v (es-date-require obj)) (argc (es-arg-len args)))
    (let ((n (if (< argc max-args) argc max-args)))
      (let ((coerced (es-date-coerce-n args 0 (if (= n 0) 1 n) (es-arr-new))))
        (cond ((and (not allow-invalid) (not (es-date-finite? v))) ES-NAN)
              ((not (es-date-all-finite? coerced 0 (es-arr-len coerced))) (do (rawset obj ES-PRIM-VAL ES-NAN) ES-NAN))
              (else (let ((p (es-date-parts (if (es-date-finite? v) v 0))))
                      (es-date-apply-set p coerced 0 start-idx (es-arr-len coerced))
                      (let ((nt (es-date-ms-from-arr p))) (rawset obj ES-PRIM-VAL nt) nt))))))))

; ---- ISO 8601 / toString / toUTCString Date.parse ----

(define (es-date-parse-digits s pos count acc)
  (let loop ((p pos) (c count) (a acc))
    (js-tick)
    (cond ((= c 0) a) ((>= p (js-str-len s)) -1)
          (else (let ((cc (js-str-char-code-at s p)))
                  (if (or (< cc 48) (> cc 57)) -1 (loop (+ p 1) (- c 1) (+ (* a 10) (- cc 48)))))))))

(define (es-date-scale-frac count acc)
  (match count (0 0) (1 (* acc 100)) (2 (* acc 10)) (_ acc)))

(define (es-date-parse-frac s pos len count acc)
  (let loop ((p pos) (c count) (a acc))
    (js-tick)
    (if (>= p len) (es-args-2 p (es-date-scale-frac c a))
        (let ((cc (js-str-char-code-at s p)))
          (cond ((or (< cc 48) (> cc 57)) (es-args-2 p (es-date-scale-frac c a)))
                ((< c 3) (loop (+ p 1) (+ c 1) (+ (* a 10) (- cc 48))))
                (else (loop (+ p 1) c a)))))))

(define (es-date-leap-year? y) (or (= (es-mod y 400) 0) (and (= (es-mod y 4) 0) (not (= (es-mod y 100) 0)))))
(define (es-date-days-in-month y m) (match m (2 (if (es-date-leap-year? y) 29 28)) (4 30) (6 30) (9 30) (11 30) (_ 31)))

(define (es-date-parse-tz s pos len bare-ok)
  (if (>= pos len) (es-args-2 #t 0)
      (let ((ch (js-str-char-at s pos)))
        (cond ((or (= ch "Z") (= ch "z")) (es-args-2 (= (+ pos 1) len) 0))
              ((or (= ch "+") (= ch "-"))
               (let ((sign (if (= ch "+") -1 1)) (hh (es-date-parse-digits s (+ pos 1) 2 0)) (p1 (+ pos 3)))
                 (cond ((or (< hh 0) (> hh 23)) (es-args-2 #f 0))
                       ((>= p1 len) (es-args-2 bare-ok (* sign (* hh 3600000))))
                       (else (let ((p2 (if (= (js-str-char-at s p1) ":") (+ p1 1) p1)))
                               (let ((mm (es-date-parse-digits s p2 2 0)))
                                 (if (or (< mm 0) (> mm 59) (not (= (+ p2 2) len))) (es-args-2 #f 0)
                                     (es-args-2 #t (* sign (+ (* hh 3600000) (* mm 60000)))))))))))
              (else (es-args-2 #f 0))))))

(define (es-date-parse-opt s p len is-ms)
  (if (and (< p len) (= (js-str-char-at s p) (if is-ms "." ":")))
      (if is-ms
          (let ((fr (es-date-parse-frac s (+ p 1) len 0 0)))
            (if (= (es-arg fr 0) (+ p 1)) (es-args-2 -1 p) (es-args-2 (es-arg fr 1) (es-arg fr 0))))
          (let ((sv (es-date-parse-digits s (+ p 1) 2 0)))
            (if (or (< sv 0) (> sv 59)) (es-args-2 -1 p) (es-args-2 sv (+ p 3)))))
      (es-args-2 0 p)))

(define (es-date-parse-time s pos len y m d)
  (let ((ch (js-str-char-at s pos)) (hh (es-date-parse-digits s (+ pos 1) 2 0)) (p1 (+ pos 3)))
    (if (or (not (or (= ch "T") (= ch "t") (= ch " "))) (< hh 0) (> hh 24)
            (>= p1 len) (not (= (js-str-char-at s p1) ":"))) ES-NAN
        (let ((mi (es-date-parse-digits s (+ p1 1) 2 0)) (sp (es-date-parse-opt s (+ p1 3) len #f)))
          (let ((sec (es-arg sp 0)) (mp (es-date-parse-opt s (es-arg sp 1) len #t)))
            (let ((ms (es-arg mp 0)) (tz (es-date-parse-tz s (es-arg mp 1) len #f)))
              (if (or (< mi 0) (> mi 59) (< sec 0) (< ms 0)
                      (and (= hh 24) (or (> mi 0) (> sec 0) (> ms 0))) (not (es-arg tz 0))) ES-NAN
                  (let ((base (es-date-ms-from-parts y (- m 1) d hh mi sec ms)))
                    (if (not (es-date-finite? base)) ES-NAN (es-date-time-clip (+ base (es-arg tz 1))))))))))))

(define (es-date-parse-iso-year s)
  (let ((c0 (js-str-char-at s 0)))
    (if (or (= c0 "+") (= c0 "-"))
        (let ((ay (es-date-parse-digits s 1 6 0)))
          (if (or (< ay 0) (and (= c0 "-") (= ay 0))) (es-args-3 #f 0 0)
              (es-args-3 #t (if (= c0 "-") (- 0 ay) ay) 7)))
        (let ((ay (es-date-parse-digits s 0 4 0)))
          (if (< ay 0) (es-args-3 #f 0 0) (es-args-3 #t ay 4))))))

(define (es-date-parse-iso s)
  (let ((len (js-str-len s)))
    (if (< len 4) ES-NAN
        (let ((yp (es-date-parse-iso-year s)))
          (if (not (es-arg yp 0)) ES-NAN
              (let ((y (es-arg yp 1)) (p1 (es-arg yp 2)))
                (cond ((>= p1 len) (es-date-ms-from-parts y 0 1 0 0 0 0))
                      ((not (= (js-str-char-at s p1) "-")) (es-date-parse-time s p1 len y 1 1))
                      (else (let ((m (es-date-parse-digits s (+ p1 1) 2 0)) (p2 (+ p1 3)))
                              (cond ((or (< m 1) (> m 12)) ES-NAN)
                                    ((>= p2 len) (es-date-ms-from-parts y (- m 1) 1 0 0 0 0))
                                    ((not (= (js-str-char-at s p2) "-")) (es-date-parse-time s p2 len y m 1))
                                    (else (let ((d (es-date-parse-digits s (+ p2 1) 2 0)) (p3 (+ p2 3)))
                                            (cond ((or (< d 1) (> d (es-date-days-in-month y m))) ES-NAN)
                                                  ((>= p3 len) (es-date-ms-from-parts y (- m 1) d 0 0 0 0))
                                                  (else (es-date-parse-time s p3 len y m d)))))))))))))))

(define (es-date-parse-month-name s)
  (let ((idx (js-str-index-of ES-DATE-MONTHS s 0)))
    (if (or (< idx 0) (not (= (js-str-len s) 3)) (not (= (es-mod idx 3) 0))) -1 (+ (es-idiv idx 3) 1))))

(define (es-date-parse-hms-base s y m d hi mi-i si)
  (if (or (< m 1) (< d 1) (> d (es-date-days-in-month y m)) (< y 0)) ES-NAN
      (let ((hh (es-date-parse-digits s hi 2 0)) (mi (es-date-parse-digits s mi-i 2 0)) (sec (es-date-parse-digits s si 2 0)))
        (if (or (< hh 0) (> hh 24) (< mi 0) (> mi 59) (< sec 0) (> sec 59)) ES-NAN
            (es-date-ms-from-parts y (- m 1) d hh mi sec 0)))))

(define (es-date-parse-tostring s)
  (let ((len (js-str-len s)))
    (if (or (< len 24) (not (= (js-str-char-at s 3) " ")) (not (= (js-str-char-at s 7) " "))
            (not (= (js-str-char-at s 10) " ")) (not (= (js-str-char-at s 15) " "))) ES-NAN
        (let ((base (es-date-parse-hms-base s (es-date-parse-digits s 11 4 0)
                      (es-date-parse-month-name (js-str-slice s 4 7)) (es-date-parse-digits s 8 2 0) 16 19 22)))
          (if (not (es-date-finite? base)) ES-NAN
              (if (and (>= len 33) (= (js-str-slice s 25 28) "GMT"))
                  (let ((tz (es-date-parse-tz (js-str-slice s 28 33) 0 5 #t)))
                    (if (not (es-arg tz 0)) base (es-date-time-clip (+ base (es-arg tz 1)))))
                  base))))))

(define (es-date-parse-utc s)
  (if (or (< (js-str-len s) 29) (not (= (js-str-char-at s 3) ",")) (not (= (js-str-char-at s 4) " "))
          (not (= (js-str-char-at s 7) " ")) (not (= (js-str-char-at s 11) " "))
          (not (= (js-str-char-at s 16) " ")) (not (= (js-str-slice s 26 29) "GMT"))) ES-NAN
      (es-date-parse-hms-base s (es-date-parse-digits s 12 4 0)
        (es-date-parse-month-name (js-str-slice s 8 11)) (es-date-parse-digits s 5 2 0) 17 20 23)))

; Implementation-defined fallback: [+-]Y{1,6}-M{1,2}-D{1,2}[ H{1,2}:m{1,2}[:s{1,2}[.f]]][tz]
(define (es-date-num s p mx)
  (let loop ((q p) (a 0))
    (js-tick)
    (let ((cc (if (< q (js-str-len s)) (js-str-char-code-at s q) 0)))
      (if (and (< (- q p) mx) (>= cc 48) (<= cc 57)) (loop (+ q 1) (+ (* a 10) (- cc 48)))
          (es-args-2 (if (= q p) -1 a) q)))))

(define (es-date-at? s p ch) (and (< p (js-str-len s)) (= (js-str-char-at s p) ch)))

(define (es-date-parse-loose-time s p len y m d)
  (let ((hr (es-date-num s p 2)))
    (let ((mn (es-date-num s (+ (es-arg hr 1) 1) 2)) (has-m (es-date-at? s (es-arg hr 1) ":")))
      (let ((has-s (es-date-at? s (es-arg mn 1) ":")))
        (let ((sc (if has-s (es-date-num s (+ (es-arg mn 1) 1) 2) (es-args-2 0 (es-arg mn 1)))))
          (let ((fr (if (and has-s (es-date-at? s (es-arg sc 1) ".")) (es-date-parse-frac s (+ (es-arg sc 1) 1) len 0 0)
                        (es-args-2 (es-arg sc 1) 0))))
            (let ((hh (es-arg hr 0)) (mi (es-arg mn 0)) (sec (es-arg sc 0)) (ms (es-arg fr 1))
                  (tz (es-date-parse-tz s (es-arg fr 0) len #t)))
              (if (or (not has-m) (< hh 0) (> hh 24) (< mi 0) (> mi 59) (< sec 0) (> sec 59) (not (es-arg tz 0))
                      (and (= hh 24) (> (+ (+ mi sec) ms) 0))) ES-NAN
                  (let ((base (es-date-ms-from-parts y (- m 1) d hh mi sec ms)))
                    (if (es-date-finite? base) (es-date-time-clip (+ base (es-arg tz 1))) ES-NAN))))))))))

(define (es-date-parse-loose s)
  (let ((len (js-str-len s)) (neg (es-date-at? s 0 "-")))
    (let ((yr (es-date-num s (if (or neg (es-date-at? s 0 "+")) 1 0) 6)))
      (let ((mo (es-date-num s (+ (es-arg yr 1) 1) 2)))
        (let ((dy (es-date-num s (+ (es-arg mo 1) 1) 2)))
          (let ((y (if neg (- 0 (es-arg yr 0)) (es-arg yr 0))) (m (es-arg mo 0)) (d (es-arg dy 0)) (p (es-arg dy 1)))
            (cond ((or (< (es-arg yr 0) 0) (not (es-date-at? s (es-arg yr 1) "-")) (not (es-date-at? s (es-arg mo 1) "-"))
                       (< m 1) (> m 12) (< d 1) (> d (es-date-days-in-month y m))) ES-NAN)
                  ((>= p len) (es-date-ms-from-parts y (- m 1) d 0 0 0 0))
                  ((es-date-at? s p " ") (es-date-parse-loose-time s (+ p 1) len y m d))
                  (else ES-NAN))))))))

(define (es-date-or r s f) (if (es-nan? r) (f s) r))

(define (es-date-parse v)
  (let ((s (js-str-trim (es-to-str v))))
    (es-date-or (es-date-or (es-date-or (es-date-parse-iso s) s es-date-parse-tostring) s es-date-parse-utc) s es-date-parse-loose)))

(define (es-date-utc-from-args args)
  (let ((argc (es-arg-len args)))
    (if (= argc 0) ES-NAN
        (let ((coerced (es-date-coerce-n args 0 (if (< argc 7) argc 7) (es-arr-new))) (p (es-date-parts 0)))
          (if (not (es-date-all-finite? coerced 0 (es-arr-len coerced))) ES-NAN
              (let ((y (es-trunc (es-arg coerced 0))) (n (es-arr-len coerced)))
                (es-date-apply-set p coerced 0 0 (if (< n 3) n 3))
                (if (> n 3) (es-date-apply-set p coerced 3 4 n))
                (es-arr-set p 0 (if (and (>= y 0) (<= y 99)) (+ 1900 y) y))
                (es-date-ms-from-arr p)))))))

(define (es-date-try-prim obj method)
  (let ((f (es-obj-get obj method))) (if (es-fn? f) (es-fn-call f obj (es-args-0)) ES-NO-PROP)))

(define (es-date-ordinary-to-prim obj hint)
  (let ((m1 (if (= hint "string") "toString" "valueOf")) (m2 (if (= hint "string") "valueOf" "toString")))
    (let ((r1 (es-date-try-prim obj m1)))
      (if (and (not (rawequal r1 ES-NO-PROP)) (es-prim? r1)) r1
          (let ((r2 (es-date-try-prim obj m2)))
            (if (and (not (rawequal r2 ES-NO-PROP)) (es-prim? r2)) r2
                (es-throw-type-error "Cannot convert object to primitive value")))))))

(define (es-date-set-desc obj key val writable enumerable configurable)
  (rawset (es-ensure-descs obj) key (record "value" val "writable" writable "enumerable" enumerable "configurable" configurable))
  (rawset obj key val) val)

(define (es-date-each xs f)
  (let loop ((i 1) (n (len xs))) (js-tick) (when (<= i n) (f (get xs i) (- i 1)) (loop (+ i 1) n))))

(define (es-date-reg-fmt proto name fmt-fn)
  (es-def-method-nc proto name (fn (this args) (let ((v (es-date-require this))) (if (not (es-date-finite? v)) "Invalid Date" (fmt-fn v)))) 0))

(define (es-install-date global obj-proto)
  (let ((date-proto (es-obj-new-proto obj-proto))
        (def-pair (fn (base arity f)
                    (es-def-method-nc date-proto (.. "set" base) f arity)
                    (es-def-method-nc date-proto (.. "setUTC" base) f arity))))
    (es-def-method-nc date-proto "getTime" (fn (this args) (es-date-require this)) 0)
    (es-def-method-nc date-proto "valueOf" (fn (this args) (es-date-require this)) 0)
    (es-def-method-nc date-proto "setTime" (fn (this args) (es-date-require this)
      (let ((nt (es-date-time-clip (es-to-num (es-arg args 0))))) (rawset this ES-PRIM-VAL nt) nt)) 1)
    (es-date-each (list "FullYear" "Month" "Date" "Day" "Hours" "Minutes" "Seconds" "Milliseconds")
      (fn (base idx)
        (es-def-method-nc date-proto (.. "get" base) (fn (this args) (es-date-get-part this idx)) 0)
        (es-def-method-nc date-proto (.. "getUTC" base) (fn (this args) (es-date-get-part this idx)) 0)))
    (es-def-method-nc date-proto "getTimezoneOffset" (fn (this args) (if (not (es-date-finite? (es-date-require this))) ES-NAN 0)) 0)
    (es-def-method-nc date-proto "getYear" (fn (this args) (let ((v (es-date-get-part this 0))) (if (es-nan? v) ES-NAN (- v 1900)))) 0)
    (es-def-method-nc date-proto "setYear"
      (fn (this args)
        (let ((v (es-date-require this)) (y (es-to-num (es-arg args 0))))
          (let ((p (es-date-parts (if (es-date-finite? v) v 0))))
            (if (es-nan? y) (do (rawset this ES-PRIM-VAL ES-NAN) ES-NAN)
                (let ((yi (es-to-int-or-inf y)))
                  (let ((full (if (and (es-date-finite? yi) (>= yi 0) (<= yi 99)) (+ 1900 yi) yi)))
                    (es-date-set-parts this full (es-arg p 1) (es-arg p 2) (es-arg p 4) (es-arg p 5) (es-arg p 6) (es-arg p 7)))))))) 1)
    (es-date-each
      (list (list "FullYear" 0 3 #t) (list "Month" 1 2 #f) (list "Date" 2 1 #f)
            (list "Hours" 4 4 #f) (list "Minutes" 5 3 #f) (list "Seconds" 6 2 #f) (list "Milliseconds" 7 1 #f))
      (fn (sp _) (let (((base sidx arity allow-inv) sp))
                   (def-pair base arity (fn (this args) (es-date-set-field this args sidx arity allow-inv))))))
    (es-def-method-nc date-proto "toISOString"
      (fn (this args) (let ((v (es-date-require this)))
                        (if (not (es-date-finite? v)) (es-throw-range-error "Invalid time value") (es-date-fmt-iso v)))) 0)
    (es-def-method-nc date-proto "toJSON"
      (fn (this args)
        (when (es-nullish? this) (es-throw-type-error "Cannot convert undefined or null to object"))
        (let ((tv (es-to-prim this "number")))
          (if (and (es-num? tv) (not (es-date-finite? tv))) ES-NULL
              (let ((to-iso (es-obj-get this "toISOString")))
                (unless (es-fn? to-iso) (es-throw-type-error "toISOString is not a function"))
                (es-fn-call to-iso this (es-args-0)))))) 1)
    (es-date-each
      (list (list "toString" es-date-fmt-str) (list "toDateString" es-date-fmt-date)
            (list "toTimeString" es-date-fmt-time))
      (fn (sp _) (let (((name fmt) sp)) (es-date-reg-fmt date-proto name fmt))))
    (es-date-each
      (list (list "toLocaleString" 0 es-date-fmt-str)
            (list "toLocaleDateString" 1 es-date-fmt-date)
            (list "toLocaleTimeString" 2 es-date-fmt-time))
      (fn (sp _)
        (let (((name kind fallback) sp))
          (es-def-method-nc date-proto name
            (fn (this args)
              (let ((v (es-date-require this)))
                (if (not (es-date-finite? v)) "Invalid Date"
                    (let ((intl (rawget global "Intl")))
                      (let ((dtf-ctor (if (es-object-or-fn? intl) (es-obj-get intl "DateTimeFormat") ES-UNDEF)))
                        (if (not (es-fn? dtf-ctor)) (fallback v)
                            (let ((loc (es-arg args 0)) (opts (es-arg args 1)))
                              (let ((eff (if (and (es-undef? opts) (not (= kind 0)))
                                             (if (= kind 1) (record "year" "numeric" "month" "numeric" "day" "numeric")
                                                 (record "hour" "numeric" "minute" "numeric" "second" "numeric"))
                                             opts)))
                                (let ((dtf (es-fn-call dtf-ctor ES-UNDEF (es-args-2 loc eff))))
                                  (let ((fmt (es-obj-get dtf "format")))
                                    (if (es-fn? fmt) (es-fn-call fmt dtf (es-args-1 this)) (fallback v)))))))))))) 0))))
    (es-date-set-desc date-proto "toGMTString" (es-date-reg-fmt date-proto "toUTCString" es-date-fmt-utc) #t #f #t)
    (let ((tp-fn (es-def-method-nc date-proto (es-well-known-sym "toPrimitive")
                   (fn (this args)
                     (unless (es-object-or-fn? this) (es-throw-type-error "Symbol.toPrimitive called on non-object"))
                     (match (es-arg args 0)
                       ("number" (es-date-ordinary-to-prim this "number"))
                       ("string" (es-date-ordinary-to-prim this "string"))
                       ("default" (es-date-ordinary-to-prim this "string"))
                       (_ (es-throw-type-error "Invalid hint")))) 1)))
      (es-date-set-desc tp-fn "name" "[Symbol.toPrimitive]" #f #f #t)
      (es-date-set-desc date-proto (es-well-known-sym "toPrimitive") tp-fn #f #f #t))
    (let ((DateCtor (es-def-ctor global "Date" date-proto
            (fn (this args)
              (if (not (and (es-obj? this) (not (rawequal this global))
                            (or (not (es-nil? (rawget this ES-NEW-TGT-KEY)))
                                (es-proto-has (rawget this ES-PROTO-KEY) date-proto))))
                  (es-date-fmt-str (js-date-now))
                  (let ((argc (es-arg-len args)))
                    (rawset this ES-DATE-BRAND #t)
                    (rawset this ES-PRIM-VAL
                      (cond ((= argc 0) (js-date-now))
                            ((= argc 1)
                             (let ((v (es-arg args 0)))
                               (if (and (es-object-or-fn? v) (not (es-nil? (rawget v ES-DATE-BRAND))))
                                   (es-date-time-clip (rawget v ES-PRIM-VAL))
                                   (let ((pv (es-to-prim v "default")))
                                     (if (es-str? pv) (es-date-parse pv) (es-date-time-clip (es-to-num pv)))))))
                            (else (es-date-utc-from-args args))))
                    this))) 7)))
      (rawset ES-R "Date.prototype" date-proto)
      (es-def-method-nc DateCtor "now" (fn (this args) (js-date-now)) 0)
      (es-def-method-nc DateCtor "parse" (fn (this args) (es-date-parse (es-arg args 0))) 1)
      (es-def-method-nc DateCtor "UTC" (fn (this args) (es-date-utc-from-args args)) 7)))
  global)

(rawset ES-R "install-date" es-install-date)
