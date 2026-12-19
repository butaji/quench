; args.qc: argument checks, as lauxlib's luaL_check*: each returns the checked value or raises the
; error Lua raises for it. I is the 0-based argument, F the function's qualified name, N the count
; of arguments passed (a missing argument reads "no value").

(define (type-name v)
  (cond ((string? v) "string")
        ((number? v) "number")
        ((table? v) "table")
        ((nil? v) "nil")
        ((function? v) "function")
        ((boolean? v) "boolean")
        (else "userdata")))

(define (type-error i f expected v n)
  (arg-error i f (.. expected " expected, got " (if (< i n) (type-name v) "no value"))))

(define (check-num v i f n)
  (if (number? v)
      v
      (let ((x (to-num v)))
        (if x x (type-error i f "number" v n)))))

(define (opt-num v i f default n)
  (if (nil? v) default (check-num v i f n)))

(define (check-int v i f n)
  (if (integer? v)
      v
      (let ((x (to-int v)))
        (cond (x x)
              ((to-num v) (arg-error i f "number has no integer representation"))
              (else (type-error i f "number" v n))))))

(define (opt-int v i f default n)
  (if (nil? v) default (check-int v i f n)))

(define (check-any v i f n)
  (if (< i n) v (arg-error i f "value expected")))

(define (check-table v i f n)
  (if (table? v) v (type-error i f "table" v n)))

(define (int-or-float x)
  (let ((i (float->int x)))
    (if i i x)))

(define (check-str v i f n)
  (if (string? v)
      v
      (let ((s (to-str v)))
        (if s s (type-error i f "string" v n)))))

(define (opt-str v i f default n)
  (if (nil? v) default (check-str v i f n)))

; The message with the position of the Lua function LEVEL levels up (luaL_where), when it is a
; string.
(define (with-position msg level)
  (if (and (> level 0) (string? msg)) (.. (where level) msg) msg))
