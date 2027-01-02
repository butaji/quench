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
;; THE TEXT OF A FUNCTION, in a program that says `toString`. R-SPOKEN has for each function how far in front of the text's end it begins, and its length. Under 0
;; stand the texts: the first function of each, and the text, or `@` and the file that is read again for it. A class or what the library made has none.
(def MOST-SPOKEN (<< 1 20))
(room SPOKEN 16)             ; where a body in brackets ended that was read last, and whether this text has such functions
(def (body-ends) (do (store8 SPOKEN 0 (+ (g START) 1)) 1))
(def (word-of-function? p n) (or (text-is? p n "function") (text-is? p n "async") (text-is? p n "get") (text-is? p n "set")))
(def (function-from p kind)
  (rec go (b (if (= kind ARROW) p (word-begins (behind-text p))))
    (let (e (behind-text b) e (if (= (letter-before e 1) '*') (behind-text (- e 1)) e) w (word-begins e))
      (if (and (!= w e) (word-of-function? w (- e w))) (go w) b))))
(def (function-spoken f p method)
  (if (and (not (load8 OWN-TEXT 0)) (not (& method (| MAKER 2))) (program-says? "toString"))
    (let (from (function-from p (& method ARROW)) n (- (if (load8 SPOKEN 0) (load8 SPOKEN 0) (behind-text (g START))) from) at (- (g END) from))
      (store8 SPOKEN 0 0) (store8 SPOKEN 8 1)
      (if (and (u< n MOST-SPOKEN) (u< at (<< 1 27))) (raw-set (loadv ROOTS R-SPOKEN) (int-word f) (int-word (+ (<< at 20) n)))))))
;; The text P..P+N is read; its functions are numbered from FIRST on.
(def (text-spoken first p n)
  (if (load8 SPOKEN 8)
    (let (all (loadv ROOTS R-SPOKEN) l (if (raw-get all (int-word 0)) (raw-get all (int-word 0)) (js-empty)) name (loadv ROOTS R-CHUNK))
      (store8 SPOKEN 8 0) (raw-set all (int-word 0) l) (js-push-any l (int-word first)) (js-push-any l (if (= (str-byte name 0) '@') name (str-of p n))))))
(def (file-part (name val) at n) val      ; AT bytes in front of its end
  (let (fd (sys OPEN-AS (+ (int (path-of (str-part name 1 (- (str-len name) 1)))) BYTES) 0 0))
    (if (< fd 0) (val 0)
      (let (size (sys 8 fd 0 2) s (str-room n) got (do (sys 8 fd (- size at) 0) (sys 0 fd (+ (int s) BYTES) n))) (do (sys 3 fd) (if (= got n) s (val 0)))))))
(def (spoken-in (l val) n) val (rec go (i (- (js-size l) 2)) (if (or (<= i 0) (<= (int-of (js-at l i)) n)) (js-at l (+ i 1)) (go (- i 2)))))
;; The functions from FIRST on were read in the body of function N.
(def (reads-more-of n first)
  (if (load8 SPOKEN 8)
    (let (l (raw-get (loadv ROOTS R-SPOKEN) (int-word 0)) t (if l (spoken-in l n) (val 0)))
      (store8 SPOKEN 8 0) (if l (do (js-push-any l (int-word first)) (js-push-any l t))))))
(closed (js-show-function (f val) (self val)) val
  (if (not (function-object? self)) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "Function.prototype.toString requires that 'this' be a Function")))
    (let (all (loadv ROOTS R-SPOKEN) n (number-of self) w (raw-get all (int-word n))
          s (if (= w 0) w
              (let (at (>> (int-of w) 20) size (& (int-of w) (- MOST-SPOKEN 1)) l (raw-get all (int-word 0))
                    t (spoken-in l n))
                (if (= (str-byte t 0) '@') (file-part t at size) (str-part t (- (str-len t) at) size)))))
      (if (= s 0) (str-join (str-join (str-text "function ") (js-text (lua-index self (name-of "name")) 0)) (str-text "() { [native code] }")) (utf8-part s 0 (str-len s))))))
