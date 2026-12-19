; es-date.qc: 100% Pure QuenchCode Date & civil calendar (UTC).

(define ES-DATE-BRAND (table))
(define ES-DATE-DAY-MS 86400000)
(define ES-DATE-MAX-MS 8640000000000000)
(define ES-DATE-DAYS "SunMonTueWedThuFriSat")
(define ES-DATE-MONTHS "JanFebMarAprMayJunJulAugSepOctNovDec")

(define (es-date-finite? v)
  (and (es-num? v) (not (es-nan? v)) (not (= v ES-INF)) (not (= v ES-NEG-INF))))

(define (es-date-time-clip t)
  (if (not (es-date-finite? t)) ES-NAN
      (if (> (if (< t 0) (- 0 t) t) ES-DATE-MAX-MS) ES-NAN
          (let ((tr (es-trunc t))) (if (= tr 0) 0 tr)))))

(define (es-date-require this)
  (if (or (not (es-obj? this)) (es-nil? (rawget this ES-DATE-BRAND)))
      (es-throw-type-error "this is not a Date object")
      (rawget this ES-PRIM-VAL)))

(define (es-days-from-civil y m d)
  (let ((y1 (if (<= m 2) (- y 1) y)) (mp (+ m (if (> m 2) -3 9))))
    (let ((era (es-idiv y1 400)))
      (let ((yoe (- y1 (* era 400))))
        (let ((doy (+ (+ (es-idiv (+ (* 153 mp) 2) 5) d) -1))
              (doe-base (+ (+ (* yoe 365) (es-idiv yoe 4)) (- (es-idiv yoe 100)))))
          (+ (+ (* era 146097) (+ doe-base doy)) -719468))))))

(define (es-civil-from-days z)
  (let ((z1 (+ z 719468)))
    (let ((era (es-idiv z1 146097)))
      (let ((doe (- z1 (* era 146097))))
        (let ((yoe (es-idiv (+ (+ (+ doe (- (es-idiv doe 1460))) (es-idiv doe 36524)) (- (es-idiv doe 146096))) 365)))
          (let ((y (+ yoe (* era 400)))
                (doy (- doe (+ (+ (* 365 yoe) (es-idiv yoe 4)) (- (es-idiv yoe 100))))))
            (let ((mp (es-idiv (+ (* 5 doy) 2) 153)))
              (let ((d (+ (+ doy (- (es-idiv (+ (* 153 mp) 2) 5))) 1))
                    (m (+ mp (if (< mp 10) 3 -9))))
                (es-args-3 (if (<= m 2) (+ y 1) y) m d)))))))))

(define (es-date-parts ms)
  (let ((days (ES-MATH-FLOOR (/ ms ES-DATE-DAY-MS))))
    (let ((rem (- ms (* days ES-DATE-DAY-MS)))
          (ymd (es-civil-from-days days))
          (dow (let ((r (es-mod (+ days 4) 7))) (if (< r 0) (+ r 7) r)))
          (out (es-arr-new)))
      (es-arr-push out (es-arg ymd 0))
      (es-arr-push out (- (es-arg ymd 1) 1))
      (es-arr-push out (es-arg ymd 2))
      (es-arr-push out dow)
      (es-arr-push out (es-idiv rem 3600000))
      (es-arr-push out (es-mod (es-idiv rem 60000) 60))
      (es-arr-push out (es-mod (es-idiv rem 1000) 60))
      (es-arr-push out (es-mod rem 1000))
      out)))

(define (es-date-get-part d idx)
  (let ((v (es-date-require d)))
    (if (not (es-date-finite? v)) ES-NAN (es-arg (es-date-parts v) idx))))

(define (es-date-pad n w) (es-str-pad (es-num-to-str n) w "0" #t))
(define (es-date-pad4-iso n)
  (cond ((< n 0) (.. "-" (es-date-pad (- 0 n) 6)))
        ((> n 9999) (.. "+" (es-date-pad n 6)))
        (else (es-date-pad n 4))))
(define (es-date-pad4-str n)
  (if (< n 0) (.. "-" (es-date-pad (- 0 n) 4)) (es-date-pad n 4)))
(define (es-date-slice3 s idx) (js-str-slice s (* idx 3) (+ (* idx 3) 3)))
(define (es-date-hms p) (.. (es-date-pad (es-arg p 4) 2) ":" (es-date-pad (es-arg p 5) 2) ":" (es-date-pad (es-arg p 6) 2)))

(define (es-date-fmt-iso ms)
  (let ((p (es-date-parts ms)))
    (.. (es-date-pad4-iso (es-arg p 0)) "-" (es-date-pad (+ (es-arg p 1) 1) 2) "-" (es-date-pad (es-arg p 2) 2)
        "T" (es-date-hms p) "." (es-date-pad (es-arg p 7) 3) "Z")))

(define (es-date-fmt-utc ms)
  (let ((p (es-date-parts ms)))
    (.. (es-date-slice3 ES-DATE-DAYS (es-arg p 3)) ", " (es-date-pad (es-arg p 2) 2) " "
        (es-date-slice3 ES-DATE-MONTHS (es-arg p 1)) " " (es-date-pad4-str (es-arg p 0)) " " (es-date-hms p) " GMT")))

(define (es-date-fmt-date ms)
  (let ((p (es-date-parts ms)))
    (.. (es-date-slice3 ES-DATE-DAYS (es-arg p 3)) " " (es-date-slice3 ES-DATE-MONTHS (es-arg p 1)) " "
        (es-date-pad (es-arg p 2) 2) " " (es-date-pad4-str (es-arg p 0)))))

(define (es-date-fmt-time ms) (.. (es-date-hms (es-date-parts ms)) " GMT+0000 (Coordinated Universal Time)"))
(define (es-date-fmt-str ms) (.. (es-date-fmt-date ms) " " (es-date-fmt-time ms)))

(define (es-date-all-finite? a i n)
  (if (>= i n) #t (if (es-date-finite? (es-arg a i)) (es-date-all-finite? a (+ i 1) n) #f)))

(define (es-date-ms-from-arr p)
  (if (not (es-date-all-finite? p 0 8)) ES-NAN
      (let ((yi (es-trunc (es-arg p 0))) (mi0 (es-trunc (es-arg p 1))) (di (es-trunc (es-arg p 2)))
            (hi (es-trunc (es-arg p 4))) (mii (es-trunc (es-arg p 5)))
            (si (es-trunc (es-arg p 6))) (msi (es-trunc (es-arg p 7))))
        (let ((ym (+ yi (ES-MATH-FLOOR (/ mi0 12))))
              (mm (let ((r (es-mod mi0 12))) (if (< r 0) (+ r 12) r))))
          (let ((day (+ (es-days-from-civil ym (+ mm 1) 1) (- di 1)))
                (time (+ (+ (+ (* hi 3600000.0) (* mii 60000.0)) (* si 1000.0)) (+ msi 0.0))))
            (es-date-time-clip (+ (* day 86400000.0) time)))))))

(define (es-date-ms-from-parts y m0 d h mi s ms)
  (let ((p (es-arr-new)))
    (es-arr-push p y) (es-arr-push p m0) (es-arr-push p d) (es-arr-push p 0)
    (es-arr-push p h) (es-arr-push p mi) (es-arr-push p s) (es-arr-push p ms)
    (es-date-ms-from-arr p)))

(define (es-date-set-parts obj y m0 d h mi s ms)
  (let ((nt (es-date-ms-from-parts y m0 d h mi s ms)))
    (rawset obj ES-PRIM-VAL nt)
    nt))

; ---- unified parameterized set* engine ----

(define (es-date-coerce-n args i n out)
  (js-tick)
  (if (>= i n) out
      (do (es-arr-push out (es-to-num (es-arg args i)))
          (es-date-coerce-n args (+ i 1) n out))))

(define (es-date-set-field obj args start-idx max-args allow-invalid)
  (let ((v (es-date-require obj)) (argc (es-arg-len args)))
    (let ((n (if (< argc max-args) argc max-args)))
      (let ((coerced (es-date-coerce-n args 0 (if (= n 0) 1 n) (es-arr-new))))
        (if (and (not allow-invalid) (not (es-date-finite? v))) ES-NAN
            (if (not (es-date-all-finite? coerced 0 (es-arr-len coerced)))
                (do (rawset obj ES-PRIM-VAL ES-NAN) ES-NAN)
                (let ((p (if (es-date-finite? v) (es-date-parts v) (es-date-parts 0))))
                  (es-date-apply-set p coerced 0 start-idx (es-arr-len coerced))
                  (let ((nt (es-date-ms-from-arr p)))
                    (rawset obj ES-PRIM-VAL nt)
                    nt))))))))

(define (es-date-apply-set p vals i idx n)
  (if (< i n)
      (do (es-arr-set p idx (es-arg vals i))
          (es-date-apply-set p vals (+ i 1) (+ idx 1) n))))

; ---- ISO 8601 / toString / toUTCString Date.parse ----

(define (es-date-parse-digits s pos count acc)
  (js-tick)
  (cond ((= count 0) acc)
        ((>= pos (js-str-len s)) -1)
        (else (let ((cc (js-str-char-code-at s pos)))
                (if (or (< cc 48) (> cc 57)) -1
                    (es-date-parse-digits s (+ pos 1) (- count 1) (+ (* acc 10) (- cc 48))))))))

(define (es-date-scale-frac count acc)
  (cond ((= count 0) 0) ((= count 1) (* acc 100)) ((= count 2) (* acc 10)) (else acc)))

(define (es-date-parse-frac s pos len count acc)
  (js-tick)
  (if (>= pos len) (es-args-2 pos (es-date-scale-frac count acc))
      (let ((cc (js-str-char-code-at s pos)))
        (cond ((or (< cc 48) (> cc 57)) (es-args-2 pos (es-date-scale-frac count acc)))
              ((< count 3) (es-date-parse-frac s (+ pos 1) len (+ count 1) (+ (* acc 10) (- cc 48))))
              (else (es-date-parse-frac s (+ pos 1) len count acc))))))

(define (es-date-leap-year? y)
  (or (= (es-mod y 400) 0) (and (= (es-mod y 4) 0) (not (= (es-mod y 100) 0)))))

(define (es-date-days-in-month y m)
  (cond ((= m 2) (if (es-date-leap-year? y) 29 28))
        ((or (= m 4) (= m 6) (= m 9) (= m 11)) 30)
        (else 31)))

(define (es-date-parse-tz s pos len)
  (if (>= pos len) (es-args-2 #t 0)
      (let ((ch (js-str-char-at s pos)))
        (cond ((or (= ch "Z") (= ch "z")) (es-args-2 (= (+ pos 1) len) 0))
              ((or (= ch "+") (= ch "-"))
               (let ((sign (if (= ch "+") -1 1)) (hh (es-date-parse-digits s (+ pos 1) 2 0)) (p1 (+ pos 3)))
                 (cond ((or (< hh 0) (> hh 23)) (es-args-2 #f 0))
                       ((>= p1 len) (es-args-2 #t (* sign (* hh 3600000))))
                       (else (let ((p2 (if (= (js-str-char-at s p1) ":") (+ p1 1) p1)))
                               (let ((mm (es-date-parse-digits s p2 2 0)))
                                 (if (or (< mm 0) (> mm 59) (not (= (+ p2 2) len)))
                                     (es-args-2 #f 0)
                                     (es-args-2 #t (* sign (+ (* hh 3600000) (* mm 60000)))))))))))
              (else (es-args-2 #f 0))))))

(define (es-date-parse-time s pos len y m d)
  (let ((ch (js-str-char-at s pos)) (hh (es-date-parse-digits s (+ pos 1) 2 0)) (p1 (+ pos 3)))
    (if (or (not (or (= ch "T") (= ch "t") (= ch " "))) (< hh 0) (> hh 24)
            (>= p1 len) (not (= (js-str-char-at s p1) ":"))) ES-NAN
        (let ((mi (es-date-parse-digits s (+ p1 1) 2 0)) (p2 (+ p1 3)))
          (if (or (< mi 0) (> mi 59)) ES-NAN
              (let ((sp (if (and (< p2 len) (= (js-str-char-at s p2) ":"))
                            (let ((sv (es-date-parse-digits s (+ p2 1) 2 0)))
                              (if (or (< sv 0) (> sv 59)) (es-args-2 -1 p2) (es-args-2 sv (+ p2 3))))
                            (es-args-2 0 p2))))
                (let ((sec (es-arg sp 0)) (p3 (es-arg sp 1)))
                  (if (< sec 0) ES-NAN
                      (let ((mp (if (and (< p3 len) (= (js-str-char-at s p3) "."))
                                    (let ((fr (es-date-parse-frac s (+ p3 1) len 0 0)))
                                      (if (= (es-arg fr 0) (+ p3 1)) (es-args-2 -1 p3) (es-args-2 (es-arg fr 1) (es-arg fr 0))))
                                    (es-args-2 0 p3))))
                        (let ((ms (es-arg mp 0)) (p4 (es-arg mp 1)))
                          (if (or (< ms 0) (and (= hh 24) (or (> mi 0) (> sec 0) (> ms 0)))) ES-NAN
                              (let ((tz (es-date-parse-tz s p4 len)))
                                (if (not (es-arg tz 0)) ES-NAN
                                    (let ((base (es-date-ms-from-parts y (- m 1) d hh mi sec ms)))
                                      (if (not (es-date-finite? base)) ES-NAN (es-date-time-clip (+ base (es-arg tz 1))))))))))))))))))

(define (es-date-parse-iso s)
  (let ((len (js-str-len s)))
    (if (< len 4) ES-NAN
        (let ((c0 (js-str-char-at s 0)))
          (let ((yp (if (or (= c0 "+") (= c0 "-"))
                        (let ((ay (es-date-parse-digits s 1 6 0)))
                          (if (or (< ay 0) (and (= c0 "-") (= ay 0))) (es-args-3 #f 0 0)
                              (es-args-3 #t (if (= c0 "-") (- 0 ay) ay) 7)))
                        (let ((ay (es-date-parse-digits s 0 4 0)))
                          (if (< ay 0) (es-args-3 #f 0 0) (es-args-3 #t ay 4))))))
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
                                                    (else (es-date-parse-time s p3 len y m d))))))))))))))))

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
                  (let ((tz (es-date-parse-tz (js-str-slice s 28 33) 0 5)))
                    (if (not (es-arg tz 0)) base (es-date-time-clip (+ base (es-arg tz 1)))))
                  base))))))

(define (es-date-parse-utc s)
  (let ((len (js-str-len s)))
    (if (or (< len 29) (not (= (js-str-char-at s 3) ",")) (not (= (js-str-char-at s 4) " "))
            (not (= (js-str-char-at s 7) " ")) (not (= (js-str-char-at s 11) " "))
            (not (= (js-str-char-at s 16) " ")) (not (= (js-str-slice s 26 29) "GMT"))) ES-NAN
        (es-date-parse-hms-base s (es-date-parse-digits s 12 4 0)
          (es-date-parse-month-name (js-str-slice s 8 11)) (es-date-parse-digits s 5 2 0) 17 20 23))))

(define (es-date-parse v)
  (let ((s (js-str-trim (es-to-str v))))
    (let ((r (es-date-parse-iso s)))
      (if (not (es-nan? r)) r
          (let ((r2 (es-date-parse-tostring s)))
            (if (not (es-nan? r2)) r2 (es-date-parse-utc s)))))))

(define (es-date-utc-from-args args)
  (let ((argc (es-arg-len args)))
    (if (= argc 0) ES-NAN
        (let ((y (es-to-num (es-arg args 0)))
              (m0 (if (>= argc 2) (es-to-num (es-arg args 1)) 0))
              (d (if (>= argc 3) (es-to-num (es-arg args 2)) 1))
              (h (if (>= argc 4) (es-to-num (es-arg args 3)) 0))
              (mi (if (>= argc 5) (es-to-num (es-arg args 4)) 0))
              (s (if (>= argc 6) (es-to-num (es-arg args 5)) 0))
              (ms (if (>= argc 7) (es-to-num (es-arg args 6)) 0)))
          (let ((p (es-arr-new)))
            (es-arr-push p y) (es-arr-push p m0) (es-arr-push p d) (es-arr-push p 0)
            (es-arr-push p h) (es-arr-push p mi) (es-arr-push p s) (es-arr-push p ms)
            (if (not (es-date-all-finite? p 0 8)) ES-NAN
                (let ((yi (es-trunc y)))
                  (es-arr-set p 0 (if (and (>= yi 0) (<= yi 99)) (+ 1900 yi) yi))
                  (es-date-ms-from-arr p))))))))

(define (es-date-ordinary-to-prim obj hint)
  (let ((m1 (if (= hint "string") "toString" "valueOf"))
        (m2 (if (= hint "string") "valueOf" "toString")))
    (let ((f1 (es-obj-get obj m1)))
      (let ((r1 (if (es-fn? f1) (es-fn-call f1 obj (es-args-0)) ES-NO-PROP)))
        (if (and (not (rawequal r1 ES-NO-PROP)) (es-prim? r1)) r1
            (let ((f2 (es-obj-get obj m2)))
              (let ((r2 (if (es-fn? f2) (es-fn-call f2 obj (es-args-0)) ES-NO-PROP)))
                (if (and (not (rawequal r2 ES-NO-PROP)) (es-prim? r2)) r2
                    (es-throw-type-error "Cannot convert object to primitive value")))))))))

(define (es-date-def-method proto name fn-code length)
  (let ((f (es-def-method proto name fn-code length)))
    (rawset f ES-IS-CTOR #f)
    f))

(define (es-date-set-desc obj key val writable enumerable configurable)
  (let ((descs (es-ensure-descs obj)) (d (table)))
    (rawset d "value" val) (rawset d "writable" writable)
    (rawset d "enumerable" enumerable) (rawset d "configurable" configurable)
    (rawset descs key d) (rawset obj key val) val))

(define (es-date-reg-fmt proto name fmt-fn)
  (es-date-def-method proto name
    (fn (this args) (let ((v (es-date-require this))) (if (not (es-date-finite? v)) "Invalid Date" (fmt-fn v)))) 0))

(define (es-date-reg-pair-getter proto base idx)
  (es-date-def-method proto (.. "get" base) (fn (this args) (es-date-get-part this idx)) 0)
  (es-date-def-method proto (.. "getUTC" base) (fn (this args) (es-date-get-part this idx)) 0))

(define (es-date-reg-pair-setter proto base start-idx arity allow-invalid)
  (es-date-def-method proto (.. "set" base) (fn (this args) (es-date-set-field this args start-idx arity allow-invalid)) arity)
  (es-date-def-method proto (.. "setUTC" base) (fn (this args) (es-date-set-field this args start-idx arity allow-invalid)) arity))

(define (es-install-date global obj-proto)
  (let ((date-proto (es-obj-new-proto obj-proto)))
    (es-date-def-method date-proto "getTime" (fn (this args) (es-date-require this)) 0)
    (es-date-def-method date-proto "valueOf" (fn (this args) (es-date-require this)) 0)
    (es-date-def-method date-proto "setTime"
      (fn (this args)
        (es-date-require this)
        (let ((nt (es-date-time-clip (es-to-num (es-arg args 0)))))
          (rawset this ES-PRIM-VAL nt) nt)) 1)
    (es-date-reg-pair-getter date-proto "FullYear" 0)
    (es-date-reg-pair-getter date-proto "Month" 1)
    (es-date-reg-pair-getter date-proto "Date" 2)
    (es-date-reg-pair-getter date-proto "Day" 3)
    (es-date-reg-pair-getter date-proto "Hours" 4)
    (es-date-reg-pair-getter date-proto "Minutes" 5)
    (es-date-reg-pair-getter date-proto "Seconds" 6)
    (es-date-reg-pair-getter date-proto "Milliseconds" 7)
    (es-date-def-method date-proto "getTimezoneOffset"
      (fn (this args) (if (not (es-date-finite? (es-date-require this))) ES-NAN 0)) 0)
    (es-date-def-method date-proto "getYear"
      (fn (this args) (let ((v (es-date-get-part this 0))) (if (es-nan? v) ES-NAN (- v 1900)))) 0)
    (es-date-def-method date-proto "setYear"
      (fn (this args)
        (let ((v (es-date-require this)))
          (let ((p (if (es-date-finite? v) (es-date-parts v) (es-date-parts 0))) (y (es-to-num (es-arg args 0))))
            (if (es-nan? y) (do (rawset this ES-PRIM-VAL ES-NAN) ES-NAN)
                (let ((yi (es-to-int-or-inf y)))
                  (let ((full (if (and (es-date-finite? yi) (>= yi 0) (<= yi 99)) (+ 1900 yi) yi)))
                    (es-date-set-parts this full (es-arg p 1) (es-arg p 2) (es-arg p 4) (es-arg p 5) (es-arg p 6) (es-arg p 7)))))))) 1)
    (es-date-reg-pair-setter date-proto "FullYear" 0 3 #t)
    (es-date-reg-pair-setter date-proto "Month" 1 2 #f)
    (es-date-reg-pair-setter date-proto "Date" 2 1 #f)
    (es-date-reg-pair-setter date-proto "Hours" 4 4 #f)
    (es-date-reg-pair-setter date-proto "Minutes" 5 3 #f)
    (es-date-reg-pair-setter date-proto "Seconds" 6 2 #f)
    (es-date-reg-pair-setter date-proto "Milliseconds" 7 1 #f)
    (es-date-def-method date-proto "toISOString"
      (fn (this args)
        (let ((v (es-date-require this)))
          (if (not (es-date-finite? v)) (es-throw-range-error "Invalid time value") (es-date-fmt-iso v)))) 0)
    (es-date-def-method date-proto "toJSON"
      (fn (this args)
        (if (es-nullish? this) (es-throw-type-error "Cannot convert undefined or null to object")
            (let ((tv (es-to-prim this "number")))
              (if (and (es-num? tv) (not (es-date-finite? tv))) ES-NULL
                  (let ((to-iso (es-obj-get this "toISOString")))
                    (if (not (es-fn? to-iso)) (es-throw-type-error "toISOString is not a function")
                        (es-fn-call to-iso this (es-args-0)))))))) 1)
    (es-date-reg-fmt date-proto "toString" es-date-fmt-str)
    (es-date-reg-fmt date-proto "toUTCString" es-date-fmt-utc)
    (es-date-reg-fmt date-proto "toGMTString" es-date-fmt-utc)
    (es-date-reg-fmt date-proto "toDateString" es-date-fmt-date)
    (es-date-reg-fmt date-proto "toTimeString" es-date-fmt-time)
    (es-date-reg-fmt date-proto "toLocaleString" es-date-fmt-str)
    (es-date-reg-fmt date-proto "toLocaleDateString" es-date-fmt-date)
    (es-date-reg-fmt date-proto "toLocaleTimeString" es-date-fmt-time)
    (let ((tp-fn (es-date-def-method date-proto (es-well-known-sym "toPrimitive")
                   (fn (this args)
                     (if (not (es-object-or-fn? this))
                         (es-throw-type-error "Symbol.toPrimitive called on non-object")
                         (let ((hint (es-arg args 0)))
                           (cond ((and (es-str? hint) (= hint "number")) (es-date-ordinary-to-prim this "number"))
                                 ((and (es-str? hint) (or (= hint "string") (= hint "default"))) (es-date-ordinary-to-prim this "string"))
                                 (else (es-throw-type-error "Invalid hint")))))) 1)))
      (es-date-set-desc tp-fn "name" "[Symbol.toPrimitive]" #f #f #t)
      (es-date-set-desc date-proto (es-well-known-sym "toPrimitive") tp-fn #f #f #t))
    (let ((DateCtor (es-def-ctor global "Date" date-proto
            (fn (this args)
              (if (not (and (es-obj? this) (not (rawequal this global))
                            (es-proto-has (rawget this ES-PROTO-KEY) date-proto)))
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
      (es-date-set-desc global "Date" DateCtor #t #f #t)
      (es-date-set-desc DateCtor "prototype" date-proto #f #f #f)
      (es-date-set-desc date-proto "constructor" DateCtor #t #f #t)
      (es-date-def-method DateCtor "now" (fn (this args) (js-date-now)) 0)
      (es-date-def-method DateCtor "parse" (fn (this args) (es-date-parse (es-arg args 0))) 1)
      (es-date-def-method DateCtor "UTC" (fn (this args) (es-date-utc-from-args args)) 7)))
  global)

(rawset ES-R "install-date" es-install-date)
