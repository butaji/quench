; js-lib-date-text.qc: the text of Dates. The formats (toISOString, toString and its parts, toUTCString) and Date.parse:
; the ISO form of the spec, then the toString and toUTCString forms, then the implementation-defined loose form.
; A parser reads fixed positions for its format: (date-digits s p k) is the value of exactly k digits at p, or -1
; when they are not all digits. A parser gives NOTNUM for a string it does not accept, so the four are tried in turn.
; Local time is UTC: an offset written in the text is applied to the UTC time of the fields.

(define DT-DAY-NAMES "SunMonTueWedThuFriSat")
(define DT-MONTH-NAMES "JanFebMarAprMayJunJulAugSepOctNovDec")
(define DT-NAME-WIDTH 3)
(define DT-ZONE-TEXT "GMT+0000 (Coordinated Universal Time)")
(define DT-CH-SPACE 32)
(define DT-CH-PLUS 43)
(define DT-CH-MINUS 45)
(define DT-CH-DOT 46)
(define DT-CH-COMMA 44)
(define DT-CH-COLON 58)
(define DT-CH-ZERO 48)
(define DT-CH-NINE 57)
(define DT-CH-UPPER-T 84)
(define DT-CH-LOWER-T 116)
(define DT-CH-UPPER-Z 90)
(define DT-CH-LOWER-Z 122)
(define DT-YEAR-DIGITS 4)
(define DT-EXT-YEAR-DIGITS 6)
(define DT-PAIR-DIGITS 2)
(define DT-MS-DIGITS 3)
(define DT-TZ-HOURS-MAX 23)
(define DT-ISO-YEAR-MAX 9999)

; ---- formats ----

(define (date-pad n w) (tpad-start (%symbytes (int-codes n)) w "0"))
(define (date-year-text y)
  (if (%lt y 0) (tcat "-" (date-pad (%sub 0 y) DT-YEAR-DIGITS)) (date-pad y DT-YEAR-DIGITS)))
(define (date-iso-year-text y)
  (cond ((if (%le 0 y) (%le y DT-ISO-YEAR-MAX) #f) (date-pad y DT-YEAR-DIGITS))
        ((%lt y 0) (tcat "-" (date-pad (%sub 0 y) DT-EXT-YEAR-DIGITS)))
        (else (tcat "+" (date-pad y DT-EXT-YEAR-DIGITS)))))
(define (date-day-name wd) (tsub DT-DAY-NAMES (%mul DT-NAME-WIDTH wd) (%mul DT-NAME-WIDTH (%add wd 1))))
(define (date-month-name m) (tsub DT-MONTH-NAMES (%mul DT-NAME-WIDTH m) (%mul DT-NAME-WIDTH (%add m 1))))
(define (date-clock f)
  (tjoin (list (date-pad (%load f DT-HOUR) DT-PAIR-DIGITS) (date-pad (%load f DT-MINUTE) DT-PAIR-DIGITS)
               (date-pad (%load f DT-SECOND) DT-PAIR-DIGITS))
         ":"))

; the ISO string of a finite time: YYYY-MM-DDTHH:mm:ss.sssZ
(define (date-iso t)
  (let ((f (date-fields t)))
    (tcat (tjoin (list (date-iso-year-text (%load f DT-YEAR))
                       (date-pad (%add (%load f DT-MONTH) 1) DT-PAIR-DIGITS)
                       (date-pad (%load f DT-DAY) DT-PAIR-DIGITS))
                 "-")
          (tcat "T" (tcat (date-clock f) (tcat "." (tcat (date-pad (%load f DT-MILLI) DT-MS-DIGITS) "Z")))))))
(define (date-fmt-date t)
  (let ((f (date-fields t)))
    (tjoin (list (date-day-name (date-weekday t)) (date-month-name (%load f DT-MONTH))
                 (date-pad (%load f DT-DAY) DT-PAIR-DIGITS) (date-year-text (%load f DT-YEAR)))
           " ")))
(define (date-fmt-time t) (tjoin (list (date-clock (date-fields t)) DT-ZONE-TEXT) " "))
(define (date-fmt-str t) (tjoin (list (date-fmt-date t) (date-fmt-time t)) " "))
(define (date-fmt-utc t)
  (let ((f (date-fields t)))
    (tjoin (list (tcat (date-day-name (date-weekday t)) ",") (date-pad (%load f DT-DAY) DT-PAIR-DIGITS)
                 (date-month-name (%load f DT-MONTH)) (date-year-text (%load f DT-YEAR)) (date-clock f) "GMT")
           " ")))

; ---- scanning: digits, the optional fields, and the time zone ----

(define (date-digit-val c) (if (%le DT-CH-ZERO c) (if (%le c DT-CH-NINE) (%sub c DT-CH-ZERO) -1) -1))
(define (date-digits-go s p k acc)
  (if (%eq? k 0) acc
      (let ((d (date-digit-val (tcode s p))))
        (if (%lt d 0) -1 (date-digits-go s (%add p 1) (%sub k 1) (%add (%mul acc 10) d))))))
(define (date-digits s p k) (date-digits-go s p k 0))
(define (date-at? s p len ch) (if (%le len p) #f (%eq? (tcode s p) ch)))
; up to mx digits from p, greedy: (end . value), the value -1 when there is no digit
(define (date-num-go s p mx n acc)
  (let ((d (date-digit-val (tcode s p))))
    (if (if (%lt d 0) #t (%eq? n mx)) (%cons p (if (%eq? n 0) -1 acc))
        (date-num-go s (%add p 1) mx (%add n 1) (%add (%mul acc 10) d)))))
(define (date-num s p mx) (date-num-go s p mx 0 0))
(define (date-pow10 n) (if (%eq? n 0) 1 (%mul 10 (date-pow10 (%sub n 1)))))
; all the digits from p: (end . ms), the first three digits scaled to milliseconds
(define (date-frac-go s p k acc)
  (let ((d (date-digit-val (tcode s p))))
    (if (%lt d 0)
        (%cons p (%mul acc (date-pow10 (%sub DT-MS-DIGITS (date-min k DT-MS-DIGITS)))))
        (date-frac-go s (%add p 1) (%add k 1) (if (%lt k DT-MS-DIGITS) (%add (%mul acc 10) d) acc)))))
(define (date-frac s p) (date-frac-go s p 0 0))
(define (date-min a b) (if (%lt a b) a b))

; the time zone at p: (ok . offset), the offset to add to the local time to get UTC. The end of the string, or a
; Z, is UTC. bare-ok says whether an hour alone is a zone.
(define (date-tz s p len bare-ok)
  (if (%le len p) (%cons #t 0)
      (let ((c (tcode s p)))
        (cond ((if (%eq? c DT-CH-UPPER-Z) #t (%eq? c DT-CH-LOWER-Z)) (%cons (%eq? (%add p 1) len) 0))
              ((if (%eq? c DT-CH-PLUS) #t (%eq? c DT-CH-MINUS))
               (date-tz-hours s p len bare-ok (if (%eq? c DT-CH-PLUS) -1 1)))
              (else (%cons #f 0))))))
(define (date-tz-hours s p len bare-ok sign)
  (let ((hh (date-digits s (%add p 1) DT-PAIR-DIGITS)) (p1 (%add p 3)))
    (cond ((if (%lt hh 0) #t (%lt DT-TZ-HOURS-MAX hh)) (%cons #f 0))
          ((%le len p1) (%cons bare-ok (%mul sign (%mul hh CAL-MS-PER-HOUR))))
          (else (date-tz-minutes s (if (date-at? s p1 len DT-CH-COLON) (%add p1 1) p1) len sign hh)))))
(define (date-tz-minutes s p len sign hh)
  (let ((mm (date-digits s p DT-PAIR-DIGITS)))
    (if (if (%lt mm 0) #t (if (%lt DT-MINUTE-MAX mm) #t (not (%eq? (%add p DT-PAIR-DIGITS) len))))
        (%cons #f 0)
        (%cons #t (%mul sign (%add (%mul hh CAL-MS-PER-HOUR) (%mul mm CAL-MS-PER-MIN)))))))

; ---- the finish: a field set with its zone, as a time value ----

; hh:mm:ss are in range, and 24 is only midnight at the end of a day
(define (date-clock-valid? hh mi sec ms)
  (if (if (%lt hh 0) #t (if (%lt DT-HOURS-IN-DAY hh) #t (if (%lt mi 0) #t (if (%lt DT-MINUTE-MAX mi) #t
          (if (%lt sec 0) #t (%lt DT-SECOND-MAX sec))))))
      #f
      (if (%eq? hh DT-HOURS-IN-DAY) (if (%eq? mi 0) (if (%eq? sec 0) (%eq? ms 0) #f) #f) #t)))
; the time value of the fields with the zone (ok . offset): NOTNUM when a field or the zone is not accepted
(define (date-finish y mo d hh mi sec ms zone)
  (if (if (%car zone) (date-clock-valid? hh mi sec ms) #f)
      (date-time-clip (js-add-num (date-raw-of y mo d hh mi sec ms) (%cdr zone)))
      NOTNUM))

; ---- the spec's ISO form: [+-]YYYYYY or YYYY, then -MM, -DD, Thh:mm, :ss, .sss and the zone ----

(define (date-parse-iso s len)
  (if (%lt len DT-YEAR-DIGITS) NOTNUM
      (let ((yp (date-iso-year s)))
        (if (%lt (%car yp) 0) NOTNUM
            (let ((y (%cdr yp)) (p (%car yp)))
              (cond ((%le len p) (date-time-clip (date-raw-of y 0 1 0 0 0 0)))
                    ((%eq? (tcode s p) DT-CH-MINUS) (date-iso-month s len y (%add p 1)))
                    (else (date-iso-time s p len y 1 1))))))))
; the year at the start of s: (end . year), end -1 when there is none
(define (date-iso-year s)
  (let ((c0 (tcode s 0)))
    (if (if (%eq? c0 DT-CH-PLUS) #t (%eq? c0 DT-CH-MINUS))
        (let ((ay (date-digits s 1 DT-EXT-YEAR-DIGITS)) (neg (%eq? c0 DT-CH-MINUS)))
          (if (if (%lt ay 0) #t (if neg (%eq? ay 0) #f)) (%cons -1 0)
              (%cons (%add 1 DT-EXT-YEAR-DIGITS) (if neg (%sub 0 ay) ay))))
        (let ((y (date-digits s 0 DT-YEAR-DIGITS)))
          (if (%lt y 0) (%cons -1 0) (%cons DT-YEAR-DIGITS y))))))
; p is just after the '-' before the month; m is 1..12 here
(define (date-iso-month s len y p)
  (let ((m (date-digits s p DT-PAIR-DIGITS)) (q (%add p DT-PAIR-DIGITS)))
    (cond ((if (%lt m 1) #t (%lt DT-MONTHS-PER-YEAR m)) NOTNUM)
          ((%le len q) (date-time-clip (date-raw-of y (%sub m 1) 1 0 0 0 0)))
          ((%eq? (tcode s q) DT-CH-MINUS) (date-iso-day s len y m (%add q 1)))
          (else (date-iso-time s q len y m 1)))))
(define (date-iso-day s len y m p)
  (let ((d (date-digits s p DT-PAIR-DIGITS)) (q (%add p DT-PAIR-DIGITS)))
    (cond ((if (%lt d 1) #t (%lt (cal-days-in-month y m) d)) NOTNUM)
          ((%le len q) (date-time-clip (date-raw-of y (%sub m 1) d 0 0 0 0)))
          (else (date-iso-time s q len y m d)))))
; a time starts with T (or t, or a space) and has its colon after hh; m and d are 1-based
(define (date-iso-time s p len y m d)
  (let ((c (tcode s p)))
    (if (if (if (%eq? c DT-CH-UPPER-T) #t (if (%eq? c DT-CH-LOWER-T) #t (%eq? c DT-CH-SPACE)))
            (date-at? s (%add p 3) len DT-CH-COLON) #f)
        (date-clock-rest s (%add p 6) len y m d (date-digits s (%add p 1) DT-PAIR-DIGITS)
                         (date-digits s (%add p 4) DT-PAIR-DIGITS))
        NOTNUM)))
; the seconds, the fraction and the zone after hh:mm; p is just after mm
(define (date-clock-rest s p len y m d hh mi)
  (let* ((colon (date-at? s p len DT-CH-COLON))
         (sec (if colon (date-digits s (%add p 1) DT-PAIR-DIGITS) 0))
         (q (if colon (%add p 3) p)))
    (if (date-at? s q len DT-CH-DOT)
        (let ((fr (date-frac s (%add q 1))))
          (if (%eq? (%car fr) (%add q 1)) NOTNUM
              (date-finish y (%sub m 1) d hh mi sec (%cdr fr) (date-tz s (%car fr) len #f))))
        (date-finish y (%sub m 1) d hh mi sec 0 (date-tz s q len #f)))))

; ---- toString: Www Mmm dd yyyy hh:mm:ss GMT+hhmm (the zone after GMT is optional) ----

(define (date-parse-tostring s len)
  (if (if (date-at? s 3 len DT-CH-SPACE) (if (date-at? s 7 len DT-CH-SPACE)
          (if (date-at? s 10 len DT-CH-SPACE) (date-at? s 15 len DT-CH-SPACE) #f) #f) #f)
      (date-tostring-fields s len (date-month-of (tsub s 4 7)))
      NOTNUM))
(define (date-tostring-fields s len mon)
  (let ((y (date-digits s 11 DT-YEAR-DIGITS)) (d (date-digits s 8 DT-PAIR-DIGITS))
        (hh (date-digits s 16 DT-PAIR-DIGITS)) (mi (date-digits s 19 DT-PAIR-DIGITS))
        (sec (date-digits s 22 DT-PAIR-DIGITS)))
    (if (date-fields-valid? y mon d hh mi sec)
        (let ((raw (date-raw-of y (%sub mon 1) d hh mi sec 0)))
          (if (if (%le 33 len) (%eq? (tsub s 25 28) "GMT") #f)
              (date-zone-shift raw (date-tz s 28 33 #t))
              (date-time-clip raw)))
        NOTNUM)))
(define (date-zone-shift raw zone)
  (if (%car zone) (date-time-clip (js-add-num raw (%cdr zone))) (date-time-clip raw)))

; ---- toUTCString: Www, dd Mmm yyyy hh:mm:ss GMT ----

(define (date-parse-utc s len)
  (if (if (date-at? s 3 len DT-CH-COMMA) (if (date-at? s 4 len DT-CH-SPACE) (if (date-at? s 7 len DT-CH-SPACE)
          (if (date-at? s 11 len DT-CH-SPACE) (if (date-at? s 16 len DT-CH-SPACE) (%eq? (tsub s 26 29) "GMT") #f) #f) #f) #f) #f)
      (let ((mon (date-month-of (tsub s 8 11))) (d (date-digits s 5 DT-PAIR-DIGITS))
            (y (date-digits s 12 DT-YEAR-DIGITS)) (hh (date-digits s 17 DT-PAIR-DIGITS))
            (mi (date-digits s 20 DT-PAIR-DIGITS)) (sec (date-digits s 23 DT-PAIR-DIGITS)))
        (if (date-fields-valid? y mon d hh mi sec) (date-time-clip (date-raw-of y (%sub mon 1) d hh mi sec 0)) NOTNUM))
      NOTNUM))
; the fields of toString and toUTCString (mon 1..12 or -1 for no month name): ranges as the spec's
(define (date-fields-valid? y mon d hh mi sec)
  (if (if (%lt mon 1) #t (%lt DT-MONTHS-PER-YEAR mon)) #f
      (if (if (%lt d 1) #t (%lt (cal-days-in-month y mon) d)) #f
          (if (%lt y 0) #f (date-clock-valid? hh mi sec 0)))))
(define (date-month-of name) (date-month-of-from name 0))
(define (date-month-of-from name i)
  (cond ((%eq? i DT-MONTHS-PER-YEAR) -1)
        ((%eq? (date-month-name i) name) (%add i 1))
        (else (date-month-of-from name (%add i 1)))))

; ---- the loose form: [+-]Y{1,6}-M{1,2}-D{1,2}[ H{1,2}:m{1,2}[:s{1,2}[.f]]][zone] ----

(define (date-parse-loose s len)
  (let* ((neg (date-at? s 0 len DT-CH-MINUS))
         (start (if (if neg #t (date-at? s 0 len DT-CH-PLUS)) 1 0))
         (yr (date-num s start DT-EXT-YEAR-DIGITS))
         (mo (date-num s (%add (%car yr) 1) DT-PAIR-DIGITS))
         (dy (date-num s (%add (%car mo) 1) DT-PAIR-DIGITS))
         (y (if neg (%sub 0 (%cdr yr)) (%cdr yr))) (m (%cdr mo)) (d (%cdr dy)) (p (%car dy)))
    (cond ((if (%lt (%cdr yr) 0) #t (if (date-at? s (%car yr) len DT-CH-MINUS) (if (date-at? s (%car mo) len DT-CH-MINUS) #f #t) #t)) NOTNUM)
          ((date-loose-date-bad? y m d) NOTNUM)
          ((%le len p) (date-time-clip (date-raw-of y (%sub m 1) d 0 0 0 0)))
          ((date-at? s p len DT-CH-SPACE) (date-loose-time s (%add p 1) len y m d))
          (else NOTNUM))))
(define (date-loose-date-bad? y m d)
  (if (if (%lt m 1) #t (%lt DT-MONTHS-PER-YEAR m)) #t (if (%lt d 1) #t (%lt (cal-days-in-month y m) d))))
(define (date-loose-time s p len y m d)
  (let* ((hr (date-num s p DT-PAIR-DIGITS))
         (mn (date-num s (%add (%car hr) 1) DT-PAIR-DIGITS))
         (has-m (date-at? s (%car hr) len DT-CH-COLON))
         (has-s (date-at? s (%car mn) len DT-CH-COLON))
         (sc (if has-s (date-num s (%add (%car mn) 1) DT-PAIR-DIGITS) (%cons (%car mn) 0)))
         (fr (if (if has-s (date-at? s (%car sc) len DT-CH-DOT) #f) (date-frac s (%add (%car sc) 1)) (%cons (%car sc) 0))))
    (if (if (not has-m) #t (if (%lt (%cdr hr) 0) #t (if (%lt (%cdr mn) 0) #t (%lt (%cdr sc) 0))))
        NOTNUM
        (date-finish y (%sub m 1) d (%cdr hr) (%cdr mn) (%cdr sc) (%cdr fr) (date-tz s (%car fr) len #t)))))

; ---- Date.parse ----

(define (date-parse s)
  (let* ((t (ttrim s ws?)) (n (tlen t)) (a (date-parse-iso t n)))
    (if (nan? a) (date-parse-rest t n) a)))
(define (date-parse-rest t n)
  (let ((b (date-parse-tostring t n)))
    (if (nan? b)
        (let ((c (date-parse-utc t n))) (if (nan? c) (date-parse-loose t n) c))
        b)))
