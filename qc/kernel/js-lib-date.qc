; js-lib-date.qc: Date on js.qc's object model over the shared calendar (qc/kernel/lib/calendar.qc). A Date is class
; date whose word 3 is its time value: an int ms since the epoch, or NOTNUM. Local time is UTC (the kernel has no
; time zone source, so the offset is 0). Text (the formats and Date.parse) is in js-lib-date-text.qc.
;
; The fields of a time are a block indexed by DT-*: year, month (0-based), date, hours, minutes, seconds, ms.
; The spec's MakeDay/MakeTime/MakeDate/TimeClip are the date-* functions below: they use js.qc's number
; helpers in the spec's own order, so a huge or fractional argument rounds as the spec's doubles do.

(define DT-YEAR 0) (define DT-MONTH 1) (define DT-DAY 2)
(define DT-HOUR 3) (define DT-MINUTE 4) (define DT-SECOND 5) (define DT-MILLI 6) (define DT-FIELDS 7)
(define DT-UTC-ARGS 7)
(define DT-MAX-TIME 8640000000000000)
(define DT-CENTURY-BASE 1900)
(define DT-CENTURY-LAST 99)
(define DT-HOURS-IN-DAY 24)
(define DT-MINUTE-MAX 59)
(define DT-SECOND-MAX 59)
(define DT-MONTHS-PER-YEAR 12)

; the time value of a Date object, or a TypeError
(define (date-this v) (if (cls? v (quote date)) (%load v 3) (throw-type "this is not a Date object")))
(define (date-store o t) (begin (%store o 3 t) t))
(define (date-head args) (if (%null? args) (quote ()) (%car args)))

; the time value of a finite (int) time: the fields of its day and of its ms since midnight
(define (date-fields t)
  (let ((f (%alloc DT-FIELDS)) (day (cal-day-of-ms t)) (msd (cal-ms-in-day t)))
    (let ((ymd (cal-civil-from-days day)))
      (begin (%store f DT-YEAR (%car ymd))
             (%store f DT-MONTH (%sub (%car (%cdr ymd)) 1))
             (%store f DT-DAY (%car (%cdr (%cdr ymd))))
             (%store f DT-HOUR (cal-hour msd)) (%store f DT-MINUTE (cal-minute msd))
             (%store f DT-SECOND (cal-second msd)) (%store f DT-MILLI (cal-milli msd))
             f))))
(define (date-weekday t) (cal-weekday (cal-day-of-ms t)))

(define (date-finite? v)
  (if (int? v) #t (if (nan? v) #f (if (%feq v POSINF) #f (if (%feq v NINF) #f #t)))))
(define (date-all-finite? xs) (if (%null? xs) #t (if (date-finite? (%car xs)) (date-all-finite? (%cdr xs)) #f)))
(define (date-to-int t) (let ((n (to-integer t))) (if (neg-zero? n) 0 n)))
; TimeClip: NOTNUM when not finite or past 8.64e15 ms from the epoch, else the integer time
(define (date-time-clip t)
  (if (date-finite? t)
      (if (js-gt (if (js-lt t 0) (js-neg t) t) DT-MAX-TIME) NOTNUM (date-to-int t))
      NOTNUM))

; MakeDay(year, month, date) for ints year and month (0-based month) and an int or float date: a day number
(define (date-make-day y m dt)
  (let ((ym (%add y (cal-floor-div m DT-MONTHS-PER-YEAR))) (mn (cal-floor-mod m DT-MONTHS-PER-YEAR)))
    (js-add-num (cal-days-from-civil ym (%add mn 1) 1) (js-sub-num dt 1))))
; MakeTime(hour, min, sec, ms), summed in the spec's order
(define (date-make-time h mi s ms)
  (js-add-num (js-add-num (js-add-num (js-mul-num h CAL-MS-PER-HOUR) (js-mul-num mi CAL-MS-PER-MIN))
                          (js-mul-num s CAL-MS-PER-SEC))
              ms))
; the unclipped time of the fields block f (MakeDate); NOTNUM when the year or the month is not an int
(define (date-raw f)
  (let ((y (%load f DT-YEAR)) (m (%load f DT-MONTH)))
    (if (if (int? y) (int? m) #f)
        (js-add-num (js-mul-num (date-make-day y m (%load f DT-DAY)) CAL-MS-PER-DAY)
                    (date-make-time (%load f DT-HOUR) (%load f DT-MINUTE) (%load f DT-SECOND) (%load f DT-MILLI)))
        NOTNUM)))
(define (date-compose f) (date-time-clip (date-raw f)))
; the unclipped time of the given fields (month 0-based), for a caller that adds an offset first
(define (date-raw-of y mo d hh mi sec ms)
  (let ((f (%alloc DT-FIELDS)))
    (begin (%store f DT-YEAR y) (%store f DT-MONTH mo) (%store f DT-DAY d) (%store f DT-HOUR hh)
           (%store f DT-MINUTE mi) (%store f DT-SECOND sec) (%store f DT-MILLI ms)
           (date-raw f))))

; ToNumber of the first k arguments, or of undefined when there are none (at least one)
(define (date-coerce args k)
  (if (%null? args) (%cons NOTNUM (quote ())) (date-coerce-given args k)))
(define (date-coerce-given args k)
  (if (if (%null? args) #t (%eq? k 0)) (quote ())
      (%cons (to-number (%car args)) (date-coerce-given (%cdr args) (%sub k 1)))))
; the values of the list xs stored from field i on, each ToIntegerOrInfinity'd
(define (date-put-vals f i xs)
  (if (%null? xs) f
      (begin (%store f i (date-to-int (%car xs))) (date-put-vals f (%add i 1) (%cdr xs)))))
; the time value of the finite time t with fields first.. replaced by the finite numbers vals
(define (date-with t first vals)
  (if (date-all-finite? vals) (date-compose (date-put-vals (date-fields t) first vals)) NOTNUM))

; the generic setter: its arguments coerce first, then a NaN time stays NaN
(define (date-set this args first maxn)
  (let* ((t (date-this this)) (vals (date-coerce args maxn)))
    (if (nan? t) NOTNUM (date-store this (date-with t first vals)))))
; setFullYear: a NaN time counts as +0
(define (date-set-full this args)
  (let* ((t (date-this this)) (vals (date-coerce args 3)))
    (date-store this (date-with (if (nan? t) 0 t) DT-YEAR vals))))
; setYear (Annex B): years 0..99 mean 1900..1999
(define (date-set-year this args)
  (let* ((t (date-this this)) (y (to-number (date-head args))))
    (if (nan? y) (date-store this NOTNUM)
        (date-store this (date-with (if (nan? t) 0 t) DT-YEAR (%cons (date-century (date-to-int y)) (quote ())))))))
(define (date-century y)
  (if (if (js-le 0 y) (js-le y DT-CENTURY-LAST) #f) (%add DT-CENTURY-BASE y) y))

; Date.UTC: the first seven arguments; missing month and date are 0 and 1, missing time fields 0
(define (date-utc args)
  (let ((vals (date-coerce args DT-UTC-ARGS)))
    (if (date-all-finite? vals)
        (date-compose (date-put-vals (date-blank 0 (%alloc DT-FIELDS)) 0 (date-with-century vals)))
        NOTNUM)))
(define (date-with-century vals) (%cons (date-century (date-to-int (%car vals))) (%cdr vals)))
(define (date-blank i f)
  (if (%lt i DT-FIELDS) (begin (%store f i 0) (date-blank (%add i 1) f)) (begin (%store f DT-DAY 1) f)))

; the time value of new Date(...) with these arguments
(define (date-value-args args)
  (cond ((%null? args) (%sys-clock))
        ((%null? (%cdr args)) (date-from-one (%car args)))
        (else (date-utc args))))
(define (date-from-one v)
  (if (cls? v (quote date)) (%load v 3)
      (let ((p (to-primitive v (quote ()))))
        (if (str? p) (date-parse p) (date-time-clip (to-number p))))))

; Date.prototype[Symbol.toPrimitive]
(define (date-prim o hint)
  (cond ((if (%eq? hint (quote string)) #t (%eq? hint (quote default)))
         (ordinary-to-prim o (quote (toString valueOf))))
        ((%eq? hint (quote number)) (ordinary-to-prim o (quote (valueOf toString))))
        (else (throw-type "Invalid hint"))))

(define (date-field-of this k)
  (let ((t (date-this this))) (if (nan? t) NOTNUM (%load (date-fields t) k))))
(define (date-text-of this f)
  (let ((t (date-this this))) (if (nan? t) "Invalid Date" (f t))))
(define (date-iso-of this)
  (let ((t (date-this this))) (if (nan? t) (throw-range "Invalid time value") (date-iso t))))
(define (date-json this)
  (let* ((o (to-object this)) (tv (to-primitive o (quote number))))
    (if (if (num? tv) (not (date-finite? tv)) #f) NULL
        (js-call (js-get o (quote toISOString)) o (quote ())))))

(define (date-each xs f) (if (%null? xs) 0 (begin (f (%car xs)) (date-each (%cdr xs) f))))
(define (date-def-getter proto name k)
  (let ((run (fn (this args nt) (date-field-of this k))))
    (begin (defn proto (%symcat "get" name) 0 run) (defn proto (%symcat "getUTC" name) 0 run))))
(define (date-def-setter proto name first maxn)
  (let ((run (fn (this args nt) (date-set this args first maxn))))
    (begin (defn proto (%symcat "set" name) maxn run) (defn proto (%symcat "setUTC" name) maxn run))))
(define (date-def-text proto name f)
  (defn proto name 0 (fn (this args nt) (date-text-of this f))))

(define (date-install-getters proto)
  (begin
    (date-each (quote ((FullYear 0) (Month 1) (Date 2) (Hours 3) (Minutes 4) (Seconds 5) (Milliseconds 6)))
               (fn (e) (date-def-getter proto (%car e) (%car (%cdr e)))))
    (defn proto (quote getDay) 0 (fn (this args nt) (let ((t (date-this this))) (if (nan? t) NOTNUM (date-weekday t)))))
    (defn proto (quote getUTCDay) 0 (fn (this args nt) (let ((t (date-this this))) (if (nan? t) NOTNUM (date-weekday t)))))
    (defn proto (quote getTimezoneOffset) 0 (fn (this args nt) (if (nan? (date-this this)) NOTNUM 0)))
    (defn proto (quote getYear) 0 (fn (this args nt) (let ((y (date-field-of this DT-YEAR))) (if (nan? y) NOTNUM (%sub y DT-CENTURY-BASE)))))))

(define (date-install-setters proto)
  (begin
    (date-each (quote ((Month 1 2) (Date 2 1) (Hours 3 4) (Minutes 4 3) (Seconds 5 2) (Milliseconds 6 1)))
               (fn (e) (date-def-setter proto (%car e) (%car (%cdr e)) (%car (%cdr (%cdr e))))))
    (defn proto (quote setFullYear) 3 (fn (this args nt) (date-set-full this args)))
    (defn proto (quote setUTCFullYear) 3 (fn (this args nt) (date-set-full this args)))
    (defn proto (quote setYear) 1 (fn (this args nt) (date-set-year this args)))
    (defn proto (quote setTime) 1 (fn (this args nt) (begin (date-this this) (date-store this (date-time-clip (to-number (date-head args)))))))))

(define (date-install-text proto)
  (let ((utc (native (quote toUTCString) 0 (fn (this args nt) (date-text-of this date-fmt-utc)))))
    (begin
      (date-def-text proto (quote toString) date-fmt-str)
      (date-def-text proto (quote toDateString) date-fmt-date)
      (date-def-text proto (quote toTimeString) date-fmt-time)
      (date-def-text proto (quote toLocaleString) date-fmt-str)
      (date-def-text proto (quote toLocaleDateString) date-fmt-date)
      (date-def-text proto (quote toLocaleTimeString) date-fmt-time)
      (def-method proto (quote toUTCString) utc)
      (def-method proto (quote toGMTString) utc)
      (defn proto (quote toISOString) 0 (fn (this args nt) (date-iso-of this)))
      (defn proto (quote toJSON) 1 (fn (this args nt) (date-json this))))))

(define (install-date g)
  (let* ((proto (mkobj OBJP (quote object) (quote ())))
         (D (ctor g (quote Date) DT-UTC-ARGS proto
              (fn (this args nt)
                (if (%null? nt) (date-fmt-str (%sys-clock))
                    (mkobj (proto-from nt proto) (quote date) (date-value-args args)))))))
    (begin
      (defn D (quote now) 0 (fn (this args nt) (%sys-clock)))
      (defn D (quote parse) 1 (fn (this args nt) (date-parse (to-string (date-head args)))))
      (defn D (quote UTC) DT-UTC-ARGS (fn (this args nt) (date-utc args)))
      (defn proto (quote getTime) 0 (fn (this args nt) (date-this this)))
      (defn proto (quote valueOf) 0 (fn (this args nt) (date-this this)))
      (date-install-getters proto)
      (date-install-setters proto)
      (date-install-text proto)
      (def-data proto SYM-TOPRIM (native "[Symbol.toPrimitive]" 1 (fn (this args nt) (if (obj? this) (date-prim this (date-head args)) (throw-type "Symbol.toPrimitive called on non-object")))) 4)
      g)))
