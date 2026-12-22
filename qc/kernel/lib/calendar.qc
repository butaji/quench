; calendar.qc: the proleptic Gregorian calendar and the day clock, shared by Date, Temporal and Intl. Every
; function takes ints and returns ints (no floats: a caller with a Number that may be huge or fractional
; rounds it first). Time is ms since 1970-01-01T00:00Z; a day number counts days from that epoch.
;   (cal-floor-div a b) (cal-floor-mod a b)  floor division and its remainder, b > 0
;   (cal-leap? y) (cal-days-in-year y) (cal-days-in-month y m)   m is 1..12
;   (cal-valid-date? y m d)       y-m-d names a day (m 1..12, 1 <= d <= the month length)
;   (cal-days-from-civil y m d)   day number of y-m-d (m 1..12, d any int, out-of-month days roll over)
;   (cal-civil-from-days z)       the list (y m d) of day number z, m 1..12
;   (cal-weekday z)               0 for Sunday .. 6 for Saturday
;   (cal-day-of-ms t) (cal-ms-in-day t)     the day number of time t and ms since its midnight
;   (cal-hour m) (cal-minute m) (cal-second m) (cal-milli m)  the clock fields of ms since midnight m

(define CAL-ERA-YEARS 400)
(define CAL-DAYS-PER-ERA 146097)
(define CAL-EPOCH-SHIFT 719468)              ; days from 0000-03-01 to 1970-01-01
(define CAL-WEEKDAY-OF-EPOCH 4)              ; 1970-01-01 was a Thursday
(define CAL-WEEK-DAYS 7)
(define CAL-YEAR-DAYS 365)
(define CAL-LEAP-YEAR-DAYS 366)
(define CAL-FEBRUARY 2)
(define CAL-SHORTEST-MONTH 28)
(define CAL-MONTH-BITS 2)                    ; a month's length minus CAL-SHORTEST-MONTH, in two bits
(define CAL-MONTH-MASK 3)
(define CAL-MONTH-TABLE 15662003)            ; Jan lowest: 31 28 31 30 31 30 31 31 30 31 30 31
(define CAL-MS-PER-DAY 86400000)
(define CAL-MS-PER-HOUR 3600000)
(define CAL-MS-PER-MIN 60000)
(define CAL-MS-PER-SEC 1000)
(define CAL-SEC-PER-MIN 60)
(define CAL-MIN-PER-HOUR 60)

(define (cal-floor-div a b) (if (%lt a 0) (%div (%sub a (%sub b 1)) b) (%div a b)))
(define (cal-floor-mod a b) (%sub a (%mul (cal-floor-div a b) b)))
(define (cal-leap? y)
  (if (%eq? (%rem y CAL-ERA-YEARS) 0) #t
      (if (%eq? (%rem y 100) 0) #f (%eq? (%rem y 4) 0))))
(define (cal-days-in-year y) (if (cal-leap? y) CAL-LEAP-YEAR-DAYS CAL-YEAR-DAYS))
(define (cal-days-in-month y m)
  (%add CAL-SHORTEST-MONTH
        (%add (%and (%shr CAL-MONTH-TABLE (%mul CAL-MONTH-BITS (%sub m 1))) CAL-MONTH-MASK)
              (if (%eq? m CAL-FEBRUARY) (if (cal-leap? y) 1 0) 0))))

(define (cal-valid-date? y m d)              ; the day exists in the proleptic calendar (any year)
  (if (if (%le 1 m) (%le m 12) #f) (if (%le 1 d) (%le d (cal-days-in-month y m)) #f) #f))

; Howard Hinnant's days-from-civil: the year starts in March, so the month offset is (153 mp + 2) / 5
(define (cal-days-from-civil y m d)
  (let* ((y1 (if (%le m 2) (%sub y 1) y))
         (era (cal-floor-div y1 CAL-ERA-YEARS))
         (yoe (%sub y1 (%mul era CAL-ERA-YEARS)))
         (mp (if (%le m 2) (%add m 9) (%sub m 3)))
         (doy (%add (%div (%add (%mul 153 mp) 2) 5) (%sub d 1)))
         (doe (%add (%add (%mul yoe CAL-YEAR-DAYS) (%div yoe 4)) (%sub doy (%div yoe 100)))))
    (%sub (%add (%mul era CAL-DAYS-PER-ERA) doe) CAL-EPOCH-SHIFT)))

; the inverse of cal-days-from-civil (Hinnant's civil-from-days)
(define (cal-civil-from-days z)
  (let* ((z1 (%add z CAL-EPOCH-SHIFT))
         (era (cal-floor-div z1 CAL-DAYS-PER-ERA))
         (doe (%sub z1 (%mul era CAL-DAYS-PER-ERA)))
         (yoe (%div (%sub (%add (%sub doe (%div doe 1460)) (%div doe 36524)) (%div doe 146096)) CAL-YEAR-DAYS))
         (doy (%sub doe (%sub (%add (%mul CAL-YEAR-DAYS yoe) (%div yoe 4)) (%div yoe 100))))
         (mp (%div (%add (%mul 5 doy) 2) 153))
         (d (%add (%sub doy (%div (%add (%mul 153 mp) 2) 5)) 1))
         (m (if (%lt mp 10) (%add mp 3) (%sub mp 9)))
         (y (%add yoe (%mul era CAL-ERA-YEARS))))
    (%cons (if (%le m CAL-FEBRUARY) (%add y 1) y) (%cons m (%cons d (quote ()))))))

(define (cal-weekday z) (cal-floor-mod (%add z CAL-WEEKDAY-OF-EPOCH) CAL-WEEK-DAYS))
(define (cal-day-of-ms t) (cal-floor-div t CAL-MS-PER-DAY))
(define (cal-ms-in-day t) (cal-floor-mod t CAL-MS-PER-DAY))
(define (cal-hour m) (%div m CAL-MS-PER-HOUR))
(define (cal-minute m) (%rem (%div m CAL-MS-PER-MIN) CAL-MIN-PER-HOUR))
(define (cal-second m) (%rem (%div m CAL-MS-PER-SEC) CAL-SEC-PER-MIN))
(define (cal-milli m) (%rem m CAL-MS-PER-SEC))
