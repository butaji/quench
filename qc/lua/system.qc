;; THE LIBRARY'S WAY OUT: os, io, and what else isn't a computation. Time is UTC.
(use "lua/text.qc")
(use "lua/threads.qc")
(use "lua/debug.qc")
(use "lua/dump.qc")
(rare (set-named (t val) name (v val)) (do (raw-set t (named (str-text name)) v) 0))
(rare (path-of (s val)) val (if (& (str-len s) 7) s (str-join s (letter 0))))
(def (error-text n) val
  (str-text (case n 1 "Operation not permitted" 2 "No such file or directory" 9 "Bad file descriptor" 13 "Permission denied" 17 "File exists" 20 "Not a directory" 21 "Is a directory" 39 "Directory not empty"
    "Input/output error")))
(def (went-wrong n (name val)) val (list-3 (val 0) (let (t (error-text (- 0 n))) (if (= name 0) t (str-join name (str-join (str-text ": ") t)))) (int-word (- 0 n))))
(def (as-done n (name val)) val (if (< (int n) 0) (went-wrong n name) TRUE))
(apart (lib-os-remove (f val) (a val)) val (let (s (need-text 1 "remove" a) p (path-of s)) (do (only-at-run) (as-done (sys 87 (+ (int p) BYTES)) s))))
(apart (lib-os-rename (f val) (a val) (b val)) val
  (let (s (need-text 1 "rename" a) p (path-of s) q (path-of (need-text 2 "rename" b))) (do (only-at-run) (as-done (sys 82 (+ (int p) BYTES) (+ (int q) BYTES)) s))))
(apart (lib-getenv (f val) (a val)) val
  (let (s (need-text 1 "getenv" a) n (str-len s) sp (do (only-at-run) (load8 STACK-TOP 0)))
    (rec go (p (+ sp 16 (* 8 (load8 sp 0))))
      (let (e (load8 p 0))
        (if (= e 0) (val 0)
          (rec same (i 0) (if (= i n) (= (load1 (+ e i) 0) '=') (and (= (load1 (+ e i) 0) (str-byte s i)) (same (+ i 1))))) (c-text (+ e n 1))
          (go (+ p 8)))))))
(apart (lib-difftime (f val) (a val) (b val)) val (num-val (f- (need-number 1 "difftime" a) (if (= b 0) 0.0 (need-number 2 "difftime" b)))))
(apart (lib-setlocale (f val) (a val)) val (if (or (= a 0) (and (str? a) (or (says? a "") (says? a "C") (says? a "POSIX")))) (str-text "C") (val 0)))
;; What the system runs: the shell, with a line to read. Of two ends of a pipe it gets ITS as its number TO, if that isn't below 0.
(closed (shell-begun (line val) its to)
  (let (p (path-of line) args (fresh 32) sp (do (only-at-run) (load8 STACK-TOP 0)) pid (sys 57))
    (if (!= pid 0) pid
      (do (if (>= to 0) (sys 33 its to 0))
          (store8 args 0 (+ "sh" 8)) (store8 args 8 (+ "-c" 8)) (store8 args 16 (+ (int p) BYTES)) (store8 args 24 0)
          (sys 59 (+ "/bin/sh" 8) args (+ sp 16 (* 8 (load8 sp 0)))) (sys 231 127)))))
;; Waits until it is over, and says how that was.
(closed (shell-over pid) val
  (if (< pid 0) (went-wrong pid (val 0))
    (let (at (fresh 8) n (rec go () (let (n (sys 61 pid at 0 0)) (if (= n -4) (go) n))) how (load4 at 0) by (& how 127))
      (if (< n 0) (went-wrong n (val 0))
        (list-3 (if (= (& how 0xffff) 0) TRUE (val 0)) (str-text (if by "signal" "exit")) (int-word (if by by (& (>> how 8) 255))))))))
(apart (lib-execute (f val) (a val)) val (if (= a 0) TRUE (shell-over (shell-begun (need-text 1 "execute" a) 0 -1))))
(def (seconds-now) (let (t (fresh 16)) (do (only-at-run) (sys 96 t 0 0) (load8 t 0))))

;; DAYS. A year begins in March here, so that the odd day is its last one.
(def (floor-over a b) (/ (if (< a 0) (- a (- b 1)) a) b))
(def (days-until y m d)     ; days from 1970-01-01 to that date; m: 0 for January, and any other number
  (let (y (+ y (floor-over m 12)) m (- m (* 12 (floor-over m 12))) y (- y (< m 2)) mp (if (< m 2) (+ m 10) (- m 2)) era (floor-over y 400) yoe (- y (* 400 era)))
    (+ (* era 146097) (* yoe 365) (/ yoe 4) (- 0 (/ yoe 100)) (/ (+ (* 153 mp) 2) 5) (- d 1) -719468)))
;; a date: year, month from 0, day, hour, minute, second, day of the week from Sunday 0, day of the year from 0
(def (date-at d i) (load8 (+ d (<< i 3)) 0))
(def (date-of at t)
  (let (days (floor-over t 86400) s (- t (* 86400 days)) z (+ days 719468) era (floor-over z 146097) doe (- z (* era 146097))
        yoe (/ (- (+ (- doe (/ doe 1460)) (/ doe 36524)) (/ doe 146096)) 365) doy (- doe (- (+ (* 365 yoe) (/ yoe 4)) (/ yoe 100)))
        mp (/ (+ (* 5 doy) 2) 153) m (if (< mp 10) (+ mp 2) (- mp 10)) y (+ yoe (* era 400) (< m 2)) w (+ days 4))
    (do (store8 at 0 y) (store8 at 8 m) (store8 at 16 (+ (- doy (/ (+ (* 153 mp) 2) 5)) 1)) (store8 at 24 (/ s 3600)) (store8 at 32 (% (/ s 60) 60)) (store8 at 40 (% s 60))
        (store8 at 48 (- w (* 7 (floor-over w 7)))) (store8 at 56 (- days (days-until y 0 1))) at)))
(def (date-in (t val) d)
  (do (set-named t "year" (int-val (date-at d 0))) (set-named t "month" (int-word (+ (date-at d 1) 1))) (set-named t "day" (int-word (date-at d 2))) (set-named t "hour" (int-word (date-at d 3)))
      (set-named t "min" (int-word (date-at d 4))) (set-named t "sec" (int-word (date-at d 5))) (set-named t "wday" (int-word (+ (date-at d 6) 1))) (set-named t "yday" (int-word (+ (date-at d 7) 1))) (set-named t "isdst" FALSE)))
(def (date-field (t val) name other from)
  (let (v (lua-index t (str-text name)) w (whole-of (as-number v)))
    (if (and (!= w 0) (u< (+ (- (int-of w) from) 0x80000000) 0x100000000)) (int-of w)
      (!= w 0) (int (complain (str-join (str-text "field '") (str-join (str-text name) (str-text "' is out-of-bound")))))
      (!= v 0) (int (complain (str-join (str-text "field '") (str-join (str-text name) (str-text "' is not an integer")))))
      (= other LOWEST) (int (complain (str-join (str-text "field '") (str-join (str-text name) (str-text "' missing in date table")))))
      other)))
;; The same, but the year must be one that C can hold.
(def (date-held at t what)
  (let (d (date-of at t))
    (do (if (not (u< (+ (- (date-at d 0) 1900) 0x80000000) 0x100000000)) (int (complain (str-join (str-text what) (str-text " result cannot be represented in this installation")))) 0) d)))
(apart (lib-time (f val) (a val)) val
  (if (= a 0) (int-val (seconds-now))
    (let (t (need-table 1 "time" a) y (date-field t "year" LOWEST 1900) m (date-field t "month" LOWEST 1) d (date-field t "day" LOWEST 0)
          s (+ (* 86400 (days-until y (- m 1) d)) (* 3600 (date-field t "hour" 12 0)) (* 60 (date-field t "min" 0 0)) (date-field t "sec" 0 0)))
      (do (date-in t (date-held (fresh 64) s "time")) (int-val s)))))
(rare (two-digits (out val) n) val (append-all out (padded (int-text n) 2 0 1)))
(def (day-name d) (case (date-at d 6) 0 "Sunday" 1 "Monday" 2 "Tuesday" 3 "Wednesday" 4 "Thursday" 5 "Friday" "Saturday"))
(def (month-name d) (case (date-at d 1) 0 "January" 1 "February" 2 "March" 3 "April" 4 "May" 5 "June" 6 "July" 7 "August" 8 "September" 9 "October" 10 "November" "December"))
(def (short-name (out val) name) val (append-text out (str-text name) 0 3))
;; the week of the year that the date is in: of the year that its Thursday lies in
(rare (thursday at d) (date-of at (* 86400 (+ (days-until (date-at d 0) (date-at d 1) (date-at d 2)) (- 3 (% (+ (date-at d 6) 6) 7))))))
(closed (dated (out val) d t c) val
  (case c
    'Y' (append-all out (int-text (date-at d 0))) 'y' (two-digits out (% (date-at d 0) 100)) 'C' (two-digits out (/ (date-at d 0) 100))
    'm' (two-digits out (+ (date-at d 1) 1)) 'd' (two-digits out (date-at d 2)) 'H' (two-digits out (date-at d 3)) 'M' (two-digits out (date-at d 4)) 'S' (two-digits out (date-at d 5))
    'I' (two-digits out (+ (% (+ (date-at d 3) 11) 12) 1)) 'p' (append-all out (str-text (if (< (date-at d 3) 12) "AM" "PM")))
    'j' (append-all out (padded (int-text (+ (date-at d 7) 1)) 3 0 1)) 'e' (append-all out (padded (int-text (date-at d 2)) 2 0 0))
    'w' (append-all out (int-text (date-at d 6))) 'u' (append-all out (int-text (+ (% (+ (date-at d 6) 6) 7) 1)))
    'A' (append-all out (str-text (day-name d))) 'a' (short-name out (day-name d)) 'B' (append-all out (str-text (month-name d))) ('b' 'h') (short-name out (month-name d))
    'n' (append-byte out 10) 't' (append-byte out 9) '%' (append-byte out '%') 's' (append-all out (int-text t))
    'Z' (append-all out (str-text "GMT")) 'z' (append-all out (str-text "+0000"))
    'U' (two-digits out (/ (- (+ (date-at d 7) 7) (date-at d 6)) 7)) 'W' (two-digits out (/ (- (+ (date-at d 7) 7) (% (+ (date-at d 6) 6) 7)) 7))
    'V' (two-digits out (+ (/ (date-at (thursday (fresh 64) d) 7) 7) 1)) 'G' (append-all out (int-text (date-at (thursday (fresh 64) d) 0))) 'g' (two-digits out (% (date-at (thursday (fresh 64) d) 0) 100))
    ('c') (dated-all out d t (str-text "%a %b %e %H:%M:%S %Y")) ('x' 'D') (dated-all out d t (str-text "%m/%d/%y")) ('X' 'T') (dated-all out d t (str-text "%H:%M:%S"))
    'F' (dated-all out d t (str-text "%Y-%m-%d")) 'R' (dated-all out d t (str-text "%H:%M")) 'r' (dated-all out d t (str-text "%I:%M:%S %p"))
    (wrong-argument 1 "date" (str-join (str-text "invalid conversion specifier '%") (str-join (if c (letter c) (str-text "")) (str-text "'"))))))
(closed (dated-all (out val) d t (s val)) val
  (rec go (i 0 out out)
    (if (>= i (str-len s)) out
      (!= (str-byte s i) '%') (go (+ i 1) (append-text out s i 1))
;; E and O before one of these say how it is written in some places; here they change nothing
      (let (c (byte-or-0 s (+ i 1)) then (byte-or-0 s (+ i 2)) more (case c 'E' (case then ('c' 'C' 'x' 'X' 'y' 'Y') 1 0) 'O' (case then ('d' 'e' 'H' 'I' 'm' 'M' 'S' 'u' 'U' 'V' 'w' 'W' 'y') 1 0) 0))
        (go (+ i 2 more) (dated out d t (if more then c)))))))
(apart (lib-date (f val) (a val) (b val)) val
  (let (s (if (= a 0) (str-text "%c") (need-text 1 "date" a)) t (if (= b 0) (seconds-now) (need-int 2 "date" b)) d (date-held (fresh 64) t "date") at (= (byte-or-0 s 0) '!') s (str-part s at (- (str-len s) at)))
    (if (and (= (byte-or-0 s 0) '*') (= (byte-or-0 s 1) 't')) (let (t (new-table)) (do (date-in t d) t))
      (text-done (dated-all (text-buffer) d t s)))))

;; FILES. A file is a table with a metatable of its own, by which `type` calls it userdata: 1 its number, -1 when it is closed, 2 what was read ahead, 3 how much of that is used,
;; 4 why reading went wrong, 5 how `setvbuf` wants what is written to wait, 6 what waits, 7 the process at the other end. Only who asks for it has anything waiting; those files stand under R-WAITING, and when the
;; program ends it is written too.
(def R-WAITING (+ R-METHODS 24))
(def READ-AHEAD (<< 1 16))
(def (file? (v val)) (and (table? v) (= (meta-of v) (loadv ROOTS R-FILES))))
(def (file-of n) val (let (t (new-table)) (do (raw-set t (int-word 1) (int-word n)) (raw-set t (int-word 2) (str-text "")) (raw-set t (int-word 3) (int-word 0)) (meta-set t (loadv ROOTS R-FILES)) t)))
(def (file-word (t val) i) val (integer-get t (int-word i)))
(def (file-set (t val) i (v val)) (do (raw-set t (int-word i) v) 0))
(def (need-file name (v val)) val (if (not (file? v)) (bad-argument 1 name v "FILE*") (= (file-word v 1) (int-word -1)) (fails "attempt to use a closed file") v))
(def (number-in-file (t val)) (int-of (file-word t 1)))
(def (chars-left (t val)) (- (str-len (file-word t 2)) (int-of (file-word t 3))))
;; Reads more behind what is left. Gives 1 if there was any.
(closed (read-on (t val))
  (let (gone (file-written t) room (map-room READ-AHEAD) n (do (only-at-run) (sys 0 (number-in-file t) room READ-AHEAD)) more (if (> n 0) (str-of room n) (val 0)) s (file-word t 2) at (int-of (file-word t 3)))
    (do (sys 11 room READ-AHEAD) (if (< n 0) (file-set t 4 (int-word n)))
        (if (= more 0) 0 (do (file-set t 2 (str-join (if (= at (str-len s)) (str-text "") (str-part s at (- (str-len s) at))) more)) (file-set t 3 (int-word 0)) 1)))))
(def (taken (t val) n skip) val (let (at (int-of (file-word t 3)) s (str-part (file-word t 2) at n)) (do (file-set t 3 (int-word (+ at n skip))) s)))
(closed (read-line (t val) keep) val
  (rec go (i 0)
    (let (s (file-word t 2) at (int-of (file-word t 3)) end (- (str-len s) at) i (rec far (i i) (if (and (< i end) (!= (str-byte s (+ at i)) 10)) (far (+ i 1)) i)))
      (if (< i end) (taken t (+ i keep) (- 1 keep))
        (read-on t) (go i)
        (= end 0) (val 0)
        (taken t end 0)))))
(closed (read-all (t val)) val (if (read-on t) (read-all t) (taken t (chars-left t) 0)))
(closed (read-many (t val) n) val
  (if (>= (chars-left t) n) (if (or (> n 0) (chars-left t) (read-on t)) (taken t n 0) (val 0))
    (read-on t) (read-many t n)
    (chars-left t) (taken t (chars-left t) 0)
    (val 0)))
(closed (char-ahead (t val) i) (if (< i (chars-left t)) (str-byte (file-word t 2) (+ (int-of (file-word t 3)) i)) (read-on t) (char-ahead t i) -1))
;; The longest text that may begin a number is taken, even if it turns out to be none; of one that is too long as much as may be.
(def LONGEST-NUMBER 200)
(closed (digits-ahead (t val) i hex) (let (c (char-ahead t i)) (if (and (<= i LONGEST-NUMBER) (if hex (and (!= c -1) (>= (hex-digit c) 0)) (digit? c))) (digits-ahead t (+ i 1) hex) i)))
(def (sign-ahead (t val) i) (case (char-ahead t i) ('+' '-') 1 0))
(closed (number-read (t val)) val
  (do
    (rec go () (if (white (char-ahead t 0)) (do (taken t 1 0) (go))))
    (let (i (sign-ahead t 0) hex (and (= (char-ahead t i) '0') (= (| (char-ahead t (+ i 1)) 32) 'x')) from (+ i (<< hex 1))
          point (digits-ahead t from hex) dot (= (char-ahead t point) '.') end (if dot (digits-ahead t (+ point 1) hex) point)
          end (if (and (> (- end from dot) 0) (= (| (char-ahead t end) 32) (if hex 'p' 'e'))) (digits-ahead t (+ end 1 (sign-ahead t (+ end 1))) 0) end)
          s (taken t (min end LONGEST-NUMBER) 0))
      (if (> end LONGEST-NUMBER) (val 0) (as-number s)))))
(closed (read-one (t val) (how val) i) val
  (if (number? how) (read-many t (as-int how UNNAMED))
    (let (s (need-text i "read" how) c (byte-or-0 s (= (byte-or-0 s 0) '*')))
      (case c 'l' (read-line t 0) 'L' (read-line t 1) 'a' (read-all t) 'n' (number-read t) (wrong-argument i "read" (str-text "invalid format"))))))
;; what the formats behind the first SKIP values of l ask for, up to the first that finds nothing
(def (read-as (t val) (l val) skip) val
  (let (r (read-each t l skip) why (file-word t 4)) (if (= why 0) r (do (file-set t 4 (val 0)) (went-wrong (int-of why) (val 0))))))
(closed (read-each (t val) (l val) skip) val
  (let (n (- (list-count l) skip))
    (if (<= n 0) (read-line t 0)
      (let (out (list-room n)) (rec go (i 0) (if (= i n) out (let (v (read-one t (list-at l (+ i skip)) (+ i skip 1))) (do (list-add out v) (if (= v 0) out (go (+ i 1)))))))))))
(closed (write-all fd (s val))
  (rec go (at 0) (if (< at (str-len s)) (let (n (sys 1 fd (+ (int s) BYTES at) (- (str-len s) at))) (if (< n 0) n (go (+ at n)))) 0)))
;; One more text waits in T, until there is a page of it, or a whole line if lines are what it waits for.
(closed (wait-in (t val) (s val))
  (let (all (if (= (file-word t 6) 0) s (str-join (file-word t 6) s)))
    (do (if (= (loadv ROOTS R-WAITING) 0) (do (store8 ROOTS R-WAITING (new-table)) (store8 WRITES-LAST 0 all-written))) (raw-set (loadv ROOTS R-WAITING) t (val TRUE)) (file-set t 6 all)
        (if (or (>= (str-len all) PAGE) (and (= (file-word t 5) (int-word 1)) (< (byte-at-or-end (+ (int s) BYTES) 0 (str-len s) 10) (str-len s)))) (file-written t) 0))))
(closed (file-written (t val))
  (let (s (file-word t 6)) (if (= s 0) 0 (do (file-set t 6 (val 0)) (raw-set (loadv ROOTS R-WAITING) t (val 0)) (write-all (number-in-file t) s)))))
(closed (all-written) (rec go () (let (t (lua-first (lua-next (loadv ROOTS R-WAITING) (val 0)))) (if (!= t 0) (do (file-written t) (go)) 0))))
(room WRITES-LAST 8)           ; the number of `all-written` once something waits
(def (waiting-written) (let (w (load8 WRITES-LAST 0)) (if w (call w) 0)))
(closed (write-as (t val) (l val) from) val
  (let (fd (do (only-at-run) (number-in-file t)))
    (rec go (i from) (if (< i (list-count l)) (let (s (need-text (+ i 1) "write" (list-at l i)) r (if (= (file-word t 5) 0) (write-all fd s) (wait-in t s))) (if (< r 0) (went-wrong r (val 0)) (go (+ i 1)))) t))))
(def (standard n) val (loadv ROOTS (+ R-FILES 8 (<< n 3))))      ; 0: what io.read reads, 1: what io.write writes
(def (standard-open n) val (let (t (standard n)) (if (= (file-word t 1) (int-word -1)) (fails (if n "default output file is closed" "default input file is closed")) t)))
(def (standard-set n (t val)) (do (store8 ROOTS (+ R-FILES 8 (<< n 3)) t) 0))
(apart (lib-file-read (f val) (l val)) val (read-as (need-file "read" (lua-pick l 0)) l 1))
(apart (lib-io-read (f val) (l val)) val (read-as (standard-open 0) l 0))
(apart (lib-file-write (f val) (l val)) val (write-as (need-file "write" (lua-pick l 0)) l 1))
(apart (lib-io-write (f val) (l val)) val (write-as (standard-open 1) l 0))
(closed (file-closed (t val)) val
  (let (n (number-in-file t))
    (if (u< n 3) (list-2 (val 0) (str-text "cannot close standard file"))
      (do (only-at-run) (file-written t) (file-set t 1 (int-word -1)) (let (r (sys 3 n) pid (file-word t 7)) (if (= pid 0) (as-done r (val 0)) (shell-over (int-of pid))))))))
(apart (lib-file-close (f val) (a val)) val (file-closed (need-file "close" a)))
(apart (lib-io-close (f val) (a val)) val (file-closed (need-file "close" (if (= a 0) (standard 1) a))))
(apart (lib-file-shut (f val) (t val)) val (if (not (file? t)) (bad-argument 1 "__gc" t "FILE*") (= (file-word t 1) (int-word -1)) (val 0) (file-closed t)))
(apart (lib-file-flush (f val) (a val)) val (let (t (if (= a 0) (standard 1) (need-file "flush" a))) (do (file-written t) t)))
(apart (lib-setvbuf (f val) (a val) (b val)) val
  (let (t (need-file "setvbuf" a) how (need-text 2 "setvbuf" b) n (if (says? how "no") 0 (says? how "line") 1 (says? how "full") 2 (int (wrong-argument 2 "setvbuf" (str-text "invalid option")))))
    (do (file-written t) (file-set t 5 (if (and n (>= (number-in-file t) 3)) (int-word n) (val 0))) (val TRUE))))      ; what all see at once may be written at once
(apart (lib-file-seek (f val) (a val) (b val) (c val)) val
  (let (t (need-file "seek" a) from (if (= b 0) (str-text "cur") (need-text 2 "seek" b)) by (int-or 3 "seek" c 0)
        n (if (says? from "set") 0 (says? from "cur") 1 (says? from "end") 2 (int (wrong-argument 1 "seek" (str-text "invalid option"))))
        r (do (only-at-run) (file-written t) (sys 8 (number-in-file t) (if (= n 1) (- by (chars-left t)) by) n)))
    (if (< r 0) (went-wrong r (val 0)) (do (file-set t 2 (str-text "")) (file-set t 3 (int-word 0)) (int-val r)))))
(closed (file-opened (s val) (mode val)) val
  (let (plus (= (byte-or-0 mode 1) '+') how (byte-or-0 mode 0) end (+ 1 plus))
    (if (or (not (case how ('r' 'w' 'a') 1 0)) (!= (str-len mode) (+ end (= (byte-or-0 mode end) 'b')))) (wrong-argument 2 "open" (str-text "invalid mode"))
      (let (p (path-of s) n (do (only-at-run) (sys OPEN-AS (+ (int p) BYTES) (+ (if plus 2 (!= how 'r')) (case how 'r' 0 'w' OPEN-NEW OPEN-MORE)) 0x1b6)))
        (if (< n 0) (went-wrong n s) (file-of n))))))
(apart (lib-open (f val) (a val) (b val)) val (file-opened (need-text 1 "open" a) (if (= b 0) (str-text "r") (need-text 2 "open" b))))
(def (open-or-fail (s val) mode) val (let (r (file-opened s (str-text mode))) (if (file? r) r (complain (str-join (str-text "cannot open file '") (str-join s (str-join (str-text "' (") (str-join (error-text (int-of (lua-pick r 2))) (str-text ")")))))))))
(def (standard-file n (a val) mode) val (if (= a 0) (standard n) (let (t (if (file? a) a (or (str? a) (number? a)) (open-or-fail (text-of a) mode) (bad-argument 1 (if n "output" "input") a "FILE*"))) (do (standard-set n t) t))))
(apart (lib-io-input (f val) (a val)) val (standard-file 0 a "r"))
(apart (lib-io-output (f val) (a val)) val (standard-file 1 a "w"))
(apart (lib-io-type (f val) (a val)) val (if (not (file? a)) (val 0) (= (file-word a 1) (int-word -1)) (str-text "closed file") (str-text "file")))
(apart (lib-popen (f val) (a val) (b val)) val
  (let (line (need-text 1 "popen" a) mode (if (= b 0) (str-text "r") (need-text 2 "popen" b)) writes (says? mode "w"))
    (if (not (or writes (says? mode "r"))) (wrong-argument 2 "popen" (str-text "invalid mode"))
      (let (at (fresh 8) r (pipe-made at) mine (load4 at (* 4 writes)) its (load4 at (- 4 (* 4 writes))) pid (if (< r 0) r (shell-begun line its (- 1 writes))))
        (if (< r 0) (went-wrong r line)
          (do (sys 3 its) (if (< pid 0) (do (sys 3 mine) (went-wrong pid line)) (let (t (file-of mine)) (do (file-set t 7 (int-word pid)) t)))))))))
(apart (lib-tmpname (f val)) val
  (let (s (str-join (str-text "/tmp/lua_") (hex-text (& (do (only-at-run) (if (= (load8 CHANCE 8) 0) (seeded-now)) (chance)) 0xffffffff) 0 8)) p (path-of s)) (do (sys 3 (sys OPEN-AS (+ (int p) BYTES) (+ 1 OPEN-NEW) 0x180)) s)))
(apart (lib-tmpfile (f val)) val (let (s (lib-tmpname (val 0)) t (open-or-fail s "w+")) (do (lib-os-remove (val 0) s) t)))
;; The function that `lines` gives has behind its number: the file, the formats and whether it closes the file at the end.
(def (lines-of (f val) (t val) (l val) shuts) val (if (> (count-in l) MOST-FORMATS) (wrong-argument (+ MOST-FORMATS 2) "lines" (str-text "too many arguments")) (let (g (make-closure (number-of (loadv f 16)) 0 3)) (do (store8 g 16 t) (store8 g 24 (val (address l))) (store8 g 32 (int-word shuts)) g))))
(apart (lib-next-line (f val)) val
  (let (t (loadv f 16) t (if (= (file-word t 1) (int-word -1)) (fails "file is already closed") t) r (read-as t (val (| (int (loadv f 24)) (<< T-MANY TAG))) 0))
    (if (= (lua-first r) 0) (do (if (> (count-in r) 1) (fail (lua-pick r 1))) (if (= (loadv f 32) (int-word 1)) (file-closed t)) r) r)))
(def MOST-FORMATS 250)
(apart (lib-file-lines (f val) (l val)) val (lines-of f (need-file "lines" (lua-pick l 0)) (lua-rest l 1) 0))
(apart (lib-io-lines (f val) (l val)) val
  (let (a (lua-pick l 0) rest (lua-rest l 1)) (if (= a 0) (lines-of f (need-file "lines" (standard 0)) rest 0) (let (t (open-or-fail (need-text 1 "lines" a) "r")) (list-with (list-3 (lines-of f t rest 1) (val 0) (val 0)) t)))))
(apart (lib-file-text (f val) (t val)) val (if (= (file-word t 1) (int-word -1)) (str-text "file (closed)") (str-join (str-text "file (") (str-join (place-text t) (str-text ")")))))

;; UTF-8
(def (utf8-size c) (if (< c 128) 1 (< c 0x800) 2 (< c 0x10000) 3 (< c 0x200000) 4 (< c 0x4000000) 5 6))
(def (goes-on? c) (= (& c 0xc0) 0x80))
(closed (append-utf8 (out val) c) val
  (let (n (utf8-size c) b (fresh 8))
    (do (if (= n 1) (store1 b 0 c) (rec go (i (- n 1) c c) (if (= i 0) (store1 b 0 (| (& (<< 0xff (- 8 n)) 255) c)) (do (store1 (+ b i) 0 (| 0x80 (& c 63))) (go (- i 1) (>> c 6))))))
        (append-all out (str-of b n)))))
;; the code at place i of s and how long it is, as code * 8 + length; -1 if none is written there rightly
(closed (utf8-at (s val) i lax)
  (let (c (byte-or-0 s i) n (if (< c 128) 1 (< c 0xc0) 0 (< c 0xe0) 2 (< c 0xf0) 3 (< c 0xf8) 4 (< c 0xfc) 5 (< c 0xfe) 6 0))
    (if (= n 1) (+ (* c 8) 1) (or (= n 0) (> (+ i n) (str-len s))) -1
      (rec go (k 1 x (& c (>> 0x7f n)))
        (if (= k n) (if (or (!= (utf8-size x) n) (and (not lax) (or (> x 0x10ffff) (u< (- x 0xd800) 0x800)))) -1 (+ (* x 8) n))
          (goes-on? (str-byte s (+ i k))) (go (+ k 1) (| (<< x 6) (& (str-byte s (+ i k)) 63)))
          -1)))))
(apart (lib-utf8-char (f val) (l val)) val
  (rec go (i 0 out (text-buffer)) (if (= i (list-count l)) (text-done out) (let (c (need-int (+ i 1) "char" (list-at l i))) (if (u< c 0x80000000) (go (+ i 1) (append-utf8 out c)) (wrong-argument (+ i 1) "char" (str-text "value out of range")))))))
(def (place-from i n) (if (>= i 0) i (> (- 0 i) n) 0 (+ n i 1)))
(apart (lib-utf8-len (f val) (a val) (b val) (c val) (d val)) val
  (let (s (need-text 1 "len" a) n (str-len s) i (- (place-from (int-or 2 "len" b 1) n) 1) j (- (place-from (int-or 3 "len" c -1) n) 1))
    (if (not (and (>= i 0) (<= i n))) (wrong-argument 2 "len" (str-text "initial position out of bounds")) (>= j n) (wrong-argument 3 "len" (str-text "final position out of bounds"))
      (rec go (i i many 0)
        (if (> i j) (int-word many)
          (let (x (utf8-at s i (lua-truth d))) (if (< x 0) (list-2 (val 0) (int-word (+ i 1))) (go (+ i (& x 7)) (+ many 1)))))))))
(apart (lib-codepoint (f val) (a val) (b val) (c val) (d val)) val
  (let (s (need-text 1 "codepoint" a) n (str-len s) i (place-from (int-or 2 "codepoint" b 1) n) j (place-from (int-or 3 "codepoint" c i) n))
    (if (< i 1) (wrong-argument 2 "codepoint" (str-text "out of bounds")) (> j n) (wrong-argument 3 "codepoint" (str-text "out of bounds")) (> i j) (lua-nothing)
      (let (l (list-room (- (+ j 1) i)))
        (rec go (i (- i 1)) (if (>= i j) l (let (x (utf8-at s i (lua-truth d))) (if (< x 0) (fails "invalid UTF-8 code") (do (list-add l (int-word (>> x 3))) (go (+ i (& x 7))))))))))))
(apart (lib-utf8-offset (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "offset" a) len (str-len s) n (need-int 2 "offset" b) i (- (place-from (int-or 3 "offset" c (if (>= n 0) 1 (+ len 1))) len) 1))
    (if (not (u< i (+ len 1))) (wrong-argument 3 "offset" (str-text "position out of bounds"))
      (= n 0) (int-word (+ (code-start s i) 1))
      (inside-code? s i) (fails "initial position is a continuation byte")
      (< n 0) (rec go (i i n n) (if (= n 0) (int-word (+ i 1)) (= i 0) (val 0) (go (code-start s (- i 1)) (+ n 1))))
      (rec go (i i n (- n 1)) (if (= n 0) (int-word (+ i 1)) (>= i len) (val 0) (go (rec far (i (+ i 1)) (if (inside-code? s i) (far (+ i 1)) i)) (- n 1)))))))
(def (code-start (s val) i) (if (and (> i 0) (inside-code? s i)) (code-start s (- i 1)) i))
(def (inside-code? (s val) i) (goes-on? (byte-or-0 s i)))
(apart (lib-codes (f val) (a val) (b val)) val (let (s (need-text 1 "codes" a)) (if (inside-code? s 0) (wrong-argument 1 "codes" (str-text "invalid UTF-8 code")) (list-3 (if (lua-truth b) (loadv f 24) (loadv f 16)) s (int-word 0)))))
(closed (next-code (s val) (i val) lax) val
  (let (n (str-len s) i (rec go (i (if (whole? i) (int-of i) 0)) (if (and (u< i n) (goes-on? (str-byte s i))) (go (+ i 1)) i)))
    (if (not (u< i n)) (val 0)
      (let (x (utf8-at s i lax)) (if (or (< x 0) (inside-code? s (+ i (& x 7)))) (fails "invalid UTF-8 code") (list-2 (int-word (+ i 1)) (int-word (>> x 3))))))))
(apart (lib-next-code (f val) (s val) (i val)) val (next-code s i 0))
(apart (lib-next-code-lax (f val) (s val) (i val)) val (next-code s i 1))
