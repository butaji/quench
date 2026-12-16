; The prelude: the small vocabulary every other DSL module is written in.

; Macros are rules: each rewrites code before it runs.
(rule! '(rule and (and ?a ?b) (if ?a ?b false)))
(rule! '(rule or (or ?a ?b) (let ((or-value ?a)) (if or-value or-value ?b))))
(rule! '(rule when (when ?c ?body) (if ?c ?body ())))
(rule! '(rule unless (unless ?c ?body) (if ?c () ?body)))

(define not (fn (x) (if x false true)))
(define nil? (fn (x) (eq x ())))
(define first (fn (xs) (item xs 0)))
(define rest (fn (xs) (slice xs 1 (len xs))))
(define cons (fn (x xs) (concat (list x) xs)))
(define append1 (fn (xs x) (concat xs (list x))))

(define map (fn (f xs)
  (if (nil? xs) () (cons (f (first xs)) (map f (rest xs))))))
(define fold (fn (f acc xs)
  (if (nil? xs) acc (fold f (f acc (first xs)) (rest xs)))))
(define all? (fn (p xs) (fold (fn (ok x) (and ok (p x))) true xs)))
(define any? (fn (p xs) (fold (fn (ok x) (or ok (p x))) false xs)))

; Association lists: ((key value) ...), newest first.
(define assoc (fn (key alist)
  (if (nil? alist) ()
    (if (eq (first (first alist)) key) (first alist) (assoc key (rest alist))))))
(define lookup (fn (key alist default)
  (let ((pair (assoc key alist))) (if (nil? pair) default (item pair 1)))))

(define check (fn (label actual expected)
  (unless (eq actual expected)
    (fail! (list 'check-failed label 'got actual 'expected expected)))))
