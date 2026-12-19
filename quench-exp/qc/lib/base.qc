; base.qc: the base library (lbaselib.c) over the value and table primitives. pcall and xpcall are
; still Rust natives (lib/base.rs): they need a protected call.

(define BASE-MIN 2)
(define BASE-MAX 36)
(define CALLER 1)
(define PAIRS-RESULTS 3)

(defnative (type ...)
  (type-name (check-any (get-va 0) 0 "type" (nargs))))

(defnative (tostring ...)
  (to-string (check-any (get-va 0) 0 "tostring" (nargs))))

(defnative (tonumber ...)
  (let ((n (nargs)) (v (get-va 0)) (base (get-va 1)))
    (check-any v 0 "tonumber" n)
    (if (nil? base)
        (to-number v)
        (let ((b (check-int base 1 "tonumber" n)))
          (if (not (string? v)) (type-error 0 "tonumber" "string" v n))
          (if (or (< b BASE-MIN) (> b BASE-MAX)) (arg-error 1 "tonumber" "base out of range"))
          (parse-radix v b)))))

; Writes args[i..n] to the output, tab-separated (print's loop).
(define (print-from args n i)
  (if (< i n)
      (do (if (> i 0) (write "\t"))
          (write (to-string (get args (+ i 1))))
          (print-from args n (+ i 1)))
      nil))

(defnative (print ...)
  (print-from (list* (...)) (nargs) 0)
  (write "\n")
  (return))

(define PAIRS-EVENT "__pairs")
(define PROTECTED-EVENT "__metatable")

(defnative (%ipairs-step t i)
  (let ((j (+ (if (integer? i) i (check-int i 1 "ipairs" 2)) 1)))
    (let ((v (get t j)))
      (if (nil? v) nil (return j v)))))

(define ipairs-step (native-fn %ipairs-step))

(defnative (ipairs ...)
  (return ipairs-step (check-any (get-va 0) 0 "ipairs" (nargs)) 0))

(defnative (next ...)
  (let ((n (nargs)))
    (return* (next* (check-table (get-va 0) 0 "next" n) (get-va 1)))))

(define next-step (native-fn next))

(defnative (pairs ...)
  (let ((t (check-any (get-va 0) 0 "pairs" (nargs))))
    (let ((hook (metafield t PAIRS-EVENT)))
      (if (nil? hook)
          (return next-step t nil)
          (let-values ((a b c) (call* hook t))
            (return a b c))))))

(defnative (select ...)
  (let ((n (nargs)) (sel (get-va 0)))
    (if (and (string? sel) (str-prefix? sel "#"))
        (- n 1)
        (let ((i (check-int sel 0 "select" n)))
          (let ((from (cond ((< i 0) (+ n i)) ((< i n) i) (else n))))
            (if (< from 1) (arg-error 0 "select" "index out of range"))
            (return* (va-from from)))))))

(defnative (setmetatable ...)
  (let ((n (nargs)) (mt (get-va 1)))
    (let ((t (check-table (get-va 0) 0 "setmetatable" n)))
      (if (or (< n 2) (not (or (nil? mt) (table? mt))))
          (type-error 1 "setmetatable" "nil or table" mt n))
      (if (not (nil? (metafield t PROTECTED-EVENT)))
          (lib-error "cannot change a protected metatable"))
      (set-metatable t mt))))

(defnative (getmetatable ...)
  (let ((v (check-any (get-va 0) 0 "getmetatable" (nargs))))
    (let ((mt (get-metatable v)))
      (if (nil? mt)
          nil
          (let ((protected (metafield v PROTECTED-EVENT)))
            (if (nil? protected) mt protected))))))

(defnative (rawget ...)
  (let ((n (nargs)))
    (raw-get (check-table (get-va 0) 0 "rawget" n) (check-any (get-va 1) 1 "rawget" n))))

(defnative (rawset ...)
  (let ((n (nargs)))
    (raw-set (check-table (get-va 0) 0 "rawset" n) (check-any (get-va 1) 1 "rawset" n) (check-any (get-va 2) 2 "rawset" n))))

(defnative (rawequal ...)
  (let ((n (nargs)))
    (raw-equal (check-any (get-va 0) 0 "rawequal" n) (check-any (get-va 1) 1 "rawequal" n))))

(defnative (rawlen ...)
  (let ((v (get-va 0)))
    (let ((r (raw-len v)))
      (if r r (type-error 0 "rawlen" "table or string" v (nargs))))))

(defnative (assert ...)
  (let ((n (nargs)) (v (get-va 0)))
    (check-any v 0 "assert" n)
    (if v
        (return* (va-from 0))
        (fail (with-position (if (>= n 2) (get-va 1) "assertion failed!") CALLER)))))

(defnative (error ...)
  (let ((level (opt-int (get-va 1) 1 "error" CALLER (nargs))))
    (fail (with-position (get-va 0) (if (< level 0) 0 level)))))
