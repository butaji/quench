; table.qc: the table library (ltablib.c). Element access goes through metamethods, as lua_geti
; and lua_seti do: the guest heap's writes are heap-set (prims.qc), and a fresh table is built by
; value, (assoc t k v). Loops are self tail calls with their state as arguments. sort is in sort.qc.

(define UNPACK-LIMIT 1000000)

; t[i] = t[i-1] for i from top down to pos + 1 (table.insert's shift).
(define (table-shift t pos i)
  (if (> i pos)
      (do (heap-set t i (get t (- i 1))) (table-shift t pos (- i 1)))
      nil))

; t[pos] = t[pos+1], ... up to size; returns the index left to clear (table.remove's shift).
(define (table-close t pos size)
  (if (< pos size)
      (do (heap-set t pos (get t (+ pos 1))) (table-close t (+ pos 1) size))
      pos))

(defnative (table.insert ...)
  (let ((n (nargs)) (t (check-table (get-va 0) 0 "table.insert" (nargs))))
    (let ((end (+ (lib-len t) 1)))
      (cond ((= n 2) (heap-set t end (get-va 1)))
            ((= n 3)
             (let ((pos (check-int (get-va 1) 1 "table.insert" n)))
               (if (or (< pos 1) (> pos end)) (arg-error 1 "table.insert" "position out of bounds"))
               (table-shift t pos end)
               (heap-set t pos (get-va 2))))
            (else (lib-error "wrong number of arguments to 'insert'")))
      (return))))

(defnative (table.remove ...)
  (let ((n (nargs)) (t (check-table (get-va 0) 0 "table.remove" (nargs))))
    (let ((size (lib-len t)))
      (let ((pos (opt-int (get-va 1) 1 "table.remove" size n)))
        (if (and (not (= pos size)) (or (< pos 1) (> pos (+ size 1))))
            (arg-error 1 "table.remove" "position out of bounds"))
        (let ((removed (get t pos)))
          (heap-set t (table-close t pos size) nil)
          removed)))))

; The string or number `v` at index `i` of a concat.
(define (concat-element v i)
  (cond ((string? v) v)
        ((number? v) (to-str v))
        (else (lib-error (.. "invalid value (" (type-name v) ") at index " i " in table for 'concat'")))))

; out with t[i..last] (through __index) assoc'd at keys 1.. by value.
(define (items-from t first i last out)
  (if (<= i last)
      (items-from t first (+ i 1) last (assoc out (+ (- i first) 1) (get t i)))
      out))

; The items t[first..last] (through __index) as a fresh list.
(define (items t first last) (items-from t first first last (table)))

; out with the concat elements of t[i..last] assoc'd at keys 1.. by value.
(define (concat-parts t first i last out)
  (if (<= i last)
      (concat-parts t first (+ i 1) last (assoc out (+ (- i first) 1) (concat-element (get t i) i)))
      out))

(defnative (table.concat ...)
  (let ((n (nargs)) (t (check-table (get-va 0) 0 "table.concat" (nargs))))
    (let ((sep (opt-str (get-va 1) 1 "table.concat" "" n))
          (first (opt-int (get-va 2) 2 "table.concat" 1 n)))
      (let ((last (if (nil? (get-va 3)) (lib-len t) (check-int (get-va 3) 3 "table.concat" n))))
        (let ((parts (concat-parts t first first last (table))))
          (str-join parts sep (if (< last first) 0 (+ (- last first) 1))))))))

(defnative (table.unpack ...)
  (let ((n (nargs)) (t (get-va 0)))
    (let ((first (opt-int (get-va 1) 1 "table.unpack" 1 n)))
      (let ((last (if (nil? (get-va 2)) (lib-len t) (check-int (get-va 2) 2 "table.unpack" n))))
        (cond ((> first last) (return))
              ((>= (- last first) UNPACK-LIMIT) (lib-error "too many results to unpack"))
              (else (return* (spread* (items t first last) (+ (- last first) 1)))))))))

(defnative (table.pack ...)
  (assoc (list* (...)) "n" (nargs)))
