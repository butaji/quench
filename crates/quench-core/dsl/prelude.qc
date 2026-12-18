; The prelude: the small vocabulary every other DSL module is written in.

; Macros are rules: each rewrites code before it runs.
(rule! '(rule and (and ?a ?b) (if ?a ?b false)))
(rule! '(rule or (or ?a ?b) (let ((or-value ?a)) (if or-value or-value ?b))))
; Wider and/or nest into the two-argument rules.
(rule! '(rule and3 (and ?x0 ?x1 ?x2) (and ?x0 (and ?x1 ?x2))))
(rule! '(rule and4 (and ?x0 ?x1 ?x2 ?x3) (and ?x0 (and ?x1 ?x2 ?x3))))
(rule! '(rule and5 (and ?x0 ?x1 ?x2 ?x3 ?x4) (and ?x0 (and ?x1 ?x2 ?x3 ?x4))))
(rule! '(rule and6 (and ?x0 ?x1 ?x2 ?x3 ?x4 ?x5) (and ?x0 (and ?x1 ?x2 ?x3 ?x4 ?x5))))
(rule! '(rule and7 (and ?x0 ?x1 ?x2 ?x3 ?x4 ?x5 ?x6) (and ?x0 (and ?x1 ?x2 ?x3 ?x4 ?x5 ?x6))))
(rule! '(rule and8 (and ?x0 ?x1 ?x2 ?x3 ?x4 ?x5 ?x6 ?x7) (and ?x0 (and ?x1 ?x2 ?x3 ?x4 ?x5 ?x6 ?x7))))
(rule! '(rule or3 (or ?x0 ?x1 ?x2) (or ?x0 (or ?x1 ?x2))))
(rule! '(rule or4 (or ?x0 ?x1 ?x2 ?x3) (or ?x0 (or ?x1 ?x2 ?x3))))
(rule! '(rule or5 (or ?x0 ?x1 ?x2 ?x3 ?x4) (or ?x0 (or ?x1 ?x2 ?x3 ?x4))))
(rule! '(rule or6 (or ?x0 ?x1 ?x2 ?x3 ?x4 ?x5) (or ?x0 (or ?x1 ?x2 ?x3 ?x4 ?x5))))
(rule! '(rule or7 (or ?x0 ?x1 ?x2 ?x3 ?x4 ?x5 ?x6) (or ?x0 (or ?x1 ?x2 ?x3 ?x4 ?x5 ?x6))))
(rule! '(rule or8 (or ?x0 ?x1 ?x2 ?x3 ?x4 ?x5 ?x6 ?x7) (or ?x0 (or ?x1 ?x2 ?x3 ?x4 ?x5 ?x6 ?x7))))
; Tiny helpers are rules too: a call to one becomes its body inline, so no call frame is spent
; on a nil test or a tag test in the printed code.
(rule! '(rule nil-test (nil? ?x) (eq ?x ())))
(rule! '(rule not-test (not ?x) (if ?x false true)))
(rule! '(rule first-test (first ?xs) (item ?xs 0)))
(rule! '(rule cons-test (cons ?x ?xs) (concat (list ?x) ?xs)))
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
; By index: `rest` copies the list, so a walk by `rest` is quadratic in the garbage it makes.
(define fold (fn (f acc xs) (fold-at f acc xs 0 (len xs))))
(define fold-at (fn (f acc xs i n)
  (if (< i n) (fold-at f (f acc (item xs i)) xs (+ i 1) n) acc)))
(define all? (fn (p xs) (fold (fn (ok x) (and ok (p x))) true xs)))
(define any? (fn (p xs) (fold (fn (ok x) (or ok (p x))) false xs)))

; Association lists: ((key value) ...), newest first.
(define assoc (fn (key alist) (assoc-at key alist 0 (len alist))))
(define assoc-at (fn (key alist i n)
  (if (< i n)
    (let ((pair (item alist i))) (if (eq (first pair) key) pair (assoc-at key alist (+ i 1) n)))
    ())))
(define lookup (fn (key alist default)
  (let ((pair (assoc key alist))) (if (nil? pair) default (item pair 1)))))

;; The bindings of a host environment as ((name value) ...), newest first. A host environment is
;; nil or a frame (parent name value name value ...), the last binding of a frame innermost
;; (eval/env.rs).
(define env-pairs (fn (env)
  (if (nil? env) ()
    (concat (env-frame-pairs (rest env) ()) (env-pairs (first env))))))
(define env-frame-pairs (fn (binds acc)
  (if (nil? binds) acc
    (env-frame-pairs (rest (rest binds)) (cons (list (first binds) (item binds 1)) acc)))))

(define check (fn (label actual expected)
  (unless (eq actual expected)
    (fail! (list 'check-failed label 'got actual 'expected expected)))))
