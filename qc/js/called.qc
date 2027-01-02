;; WHAT A FUNCTION IS CALLED: `name` is read off the text in front of it, and only in a program that says `name`. A function carries the number of its name
;; above its length; the names are the keys of a table (R-CALLED).
(def JS-NAMES 42)
;; The Nth letter in front of P; 0 before the text begins.
(def (letter-before p n) (if (< (- p n) (load8 SOURCE-AT 0)) 0 (load1 (- p n) 0)))
(def (behind-text p) (if (case (letter-before p 1) (' ' 10 13 9) 1 0) (behind-text (- p 1)) p))
(def (word-begins p) (let (c (letter-before p 1)) (if (or (starts c (| NAME NUMBER)) (= c '#') (>= c 128)) (word-begins (- p 1)) p)))
(def (text-begins-at p) (let (from (load8 SOURCE-AT 0) q (letter-before p 1)) (rec go (p (- p 1)) (if (and (> p from) (!= (letter-before p 1) q)) (go (- p 1)) p))))
(def (text-is? p n t) (and (= n (load8 t 0)) (bytes-alike? p (+ t 8) n)))
;; The word or the text that ends at P, if what stands in front of it allows it.
(def (name-ends-at p field) val
  (let (p (behind-text p) quoted (and field (case (letter-before p 1) ('"' 39) 1 0)) b (if quoted (text-begins-at p) (word-begins p)) e (- p quoted) before (letter-before (behind-text (- b quoted)) 1))
    (if (or (>= b e) (if (= field 1) (not (case before ('{' ',') 1 0)) (= before '.'))) (val 0) (identifier b (- e b) 1 e))))
;; By `=` in front of P, or by `:` in an object.
(def (called-by-sign p) val
  (let (p (behind-text p) c (letter-before p 1) d (letter-before p 2))
    (if (= c ':') (name-ends-at (- p 1) 1)
      (!= c '=') (val 0)
      (case d ('=' '!' '<' '>' '+' '-' '*' '/' '%' '^') 1 0) (val 0)
      (name-ends-at (- p (if (and (case d ('|' '&' '?') 1 0) (= (letter-before p 3) d)) 3 1)) 0))))
(def (name-before p kind) val
  (let (p (behind-text p) p (if (and (= (letter-before p 1) '*') (!= kind ARROW)) (behind-text (- p 1)) p) b (word-begins p) n (- p b))
    (if (or (text-is? b n "function") (text-is? b n "async"))
          (let (b (behind-text b) a (word-begins b)) (called-by-sign (if (text-is? a (- b a) "async") a b)))
        (= kind ARROW) (called-by-sign p)
        (name-ends-at p 2))))
(def (class-called p) val
  (if (or (not (starts (load1 p 0) NAME)) (text-is? p 7 "extends")) (called-by-sign (- (behind-text p) 5))
    (identifier p (- (rec go (e p) (let (c (load1 e 0)) (if (or (starts c (| NAME NUMBER)) (>= c 128)) (go (+ e 1)) e))) p) 1 (+ p 1))))
(rare (name-number p kind)
  (let (name (if (= kind MAKER) (class-called (load8 (class-now) C-AT)) (name-before p kind)) all (loadv ROOTS R-CALLED))
    (if (= name 0) 0 (let (n (do (if (not (raw-get all name)) (raw-set all name (val TRUE))) (+ (place-of (layout-of all) name) 1))) (if (< n (<< 1 21)) n 0)))))
(def (name-bits p method) (if (name-said-by? "name") (<< (name-number p (& method (| ARROW MAKER))) JS-NAMES) 0))
(def (js-called (f val)) val (let (n (>> (load8 f 8) JS-NAMES)) (if n (at (keys-of (layout-of (loadv ROOTS R-CALLED))) (- n 1)) (empty-str))))
