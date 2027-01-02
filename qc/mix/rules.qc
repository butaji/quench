;; RULES: equal ways to write a value, the cheaper one behind =>. The first that fits is taken. QX reads the text once, as it reads a program.
;; x y z are values, c d e constants, p a power of two and n its exponent. Behind : stands what has to be sure, ! that no sum, product or shift
;; of the rule wraps, x that it isn't 0, @ that the program had it before what it stands for. A rule for x+y holds for y+x too. Each rule is checked
;; with numbers (tests/check-proofs.qc).
(def IDENTITIES "
((((x&c)*d)+e)^y)&c => (((x*d)+e)^y)&c : (c&(c+1))==0
((((x&c)*d)^e)^y)&c => (((x*d)^e)^y)&c : (c&(c+1))==0
((x&c)+y)&c => (x+y)&c : (c&(c+1))==0
(x+(y+c))&d => (x+y)&d : (d&(d+1))==0, (c&d)==0
((x+(y+c))+z)&d => ((x+y)+z)&d : (d&(d+1))==0, (c&d)==0
((x*c)-y)*d => (x*(c*d))-(y*d)
((x*c)-y)<<d => (x*(c<<d))-(y<<d)
x+0 => x                          (x+c)+d => x+(c+d)                (x+c)+(y+d) => (x+y)+(c+d)
x+(y-x) => y                      x+(0-y) => x-y                    (x^-1)+1 => 0-x
((x+c)+y)+d => x+y : (c+d)==0     ((x+c)-y)+d => x-y : (c+d)==0     (x-(y+c))+c => x-y
x-x => 0                          x-c => x+(0-c)                    (x+c)-(y+d) => (x-y)+(c-d)
(x+y)-(x+z) => y-z                (x+y)-x => y                      x-(x+y) => 0-y
x-(x-y) => y                      x-(0-y) => x+y                    0-(x^-1) => x+1
x-(x&c) => x&(c^-1)
x*1 => x                          x*0 => 0                          x*-1 => 0-x
(x*c)*d => x*(c*d)                x*p => x<<n                       x/1 => x
(x*c)/d => x*(c/d) : !, (c%d)==0  x/p => x>>n : -1<x                x%p => x&(p-1) : -1<x
x/c => 0-(x/(0-c)) : c<-1, 0<(0-c)                               x%c => x%(0-c) : c<-1, 0<(0-c)
x%y => x : 0<y, x<y, (0-y)<x      x&x => x                          (x&c)&d => x&(c&d)
(x&c)&(y&c) => (x&y)&c            (x&c)&(x&d) => x&(c&d)            (x&y)&x => x&y                    (x|y)&x => x
(x|c)&d => x&d : (c&d)==0         (x^c)&d => x&d : (c&d)==0         (x+c)&d => x&d : (d&(c|(0-c)))==0
x|x => x                          (x|c)|d => x|(c|d)                (x&c)|(x&d) => x&(c|d)
(x|y)|x => x|y                    (x&y)|x => x                      x^0 => x
x^x => 0                          (x^c)^d => x^(c^d)                (x^y)^x => y
(x^y)^(x^z) => y^z                (x+c)^d => x^(c^d) : (x&c)==0     x<<0 => x
(x<<c)<<d => x<<(c+d) : (c+d)<64  (x<<c)<<d => 0 : 63<(c+d)         (x>>c)<<c => x&(-1<<c)
((x<<c)>>>c)&d => x&d : (d&(-1>>c))==d
((x<<c)>>>c)<<c => x<<c           (x>>>c)<<c => x&(-1<<c)           (x&c)<<d => x<<d : (c<<d)==(-1<<d)
(x+c)<<d => x<<d : (c<<d)==0      (x|c)<<d => x<<d : (c<<d)==0      (x^c)<<d => x<<d : (c<<d)==0
(x+(y+c))<<d => (x+y)<<d : (c<<d)==0
((x+(y+c))+z)<<d => ((x+y)+z)<<d : (c<<d)==0
x>>0 => x                         (x>>c)>>d => x>>(c+d) : (c+d)<64  (x>>c)>>d => 0 : 63<(c+d)
(x<<c)>>c => x&(-1>>c)            (x<<c)>>d => x<<(c-d) : !, -1<x, d<c
(x&c)>>d => 0 : (c>>d)==0         (x<<c)>>d => x>>(d-c) : !, -1<x, c<d
(x|c)>>d => x>>d : (c>>d)==0      (x&c)>>d => x>>d : (c>>d)==(-1>>d)
(x^c)>>d => x>>d : (c>>d)==0      (x+c)>>d => x>>d : (c>>d)==0, (x&c)==0
x<<(y&c) => x<<y : (c&63)==63     x>>(y&c) => x>>y : (c&63)==63     x>>>(y&c) => x>>>y : (c&63)==63
x>>>0 => x                        x>>>c => x>>c : -1<x              (x>>>c)>>>d => x>>>(c+d) : (c+d)<64
(x<<c)>>>c => x : !               (x|c)>>>d => x>>>d : (c>>d)==0    (x^c)>>>d => x>>>d : (c>>d)==0
(x<<c)>>>d => x>>(d-c) : !, -1<x, c<d
x==1 => x : -1<x, x<2             (x+y)==x => y==0                  (x+c)==d => x==(d-c)
(x==0)==0 => x : -1<x, x<2        (x^y)==x => y==0                  (x&c)==x => (x&(c^-1))==0
(x+y)==(x+z) => y==z              (x^y)==(x^z) => y==z              (x*c)==(y*c) => x==y : (c&1)==1
(x-y)==0 => x==y                  (x^y)==0 => x==y                  (c-x)==d => x==(c-d)
(x>>c)==d => 0 : (x>>c)<d         (x>>c)==d => 0 : d<(x>>c)         (x<<c)==d => x==(d>>>c) : !, ((d>>>c)<<c)==d
(x*c)==0 => x==0 : (c&1)==1       (x*c)==d => x==(d/c) : !, (d%c)==0
c<(x+d) => (c-d)<x : !            (x+c)<d => x<(d-c) : !            (c-x)<d => (c-d)<x : !
0<(x-y) => y<x : !                (x-y)<0 => x<y : !                (x+y)<(x+z) => y<z : !
x<(x+y) => 0<y : !                (x+y)<x => y<0 : !                (x+c)<y => 1 : !, c<0, (y<x)==0
x<(y+1) => (y<x)==0 : !           (x+-1)<y => (y<x)==0 : !          (x>>c)<d => x<u(d<<c) : 0<c, 0<d, ((d<<c)>>c)==d
(x|c)<0 => x<0 : -1<c             (x^c)<0 => x<0 : -1<c             (x&c)<0 => x<0 : c<0
(x>>>c)<0 => x<0                  (x<<c)<0 => x<0 : !               (x*c)<0 => x<0 : !, 0<c
c<(x>>>d) => ((c<<d)|((1<<d)-1))<x : ((c<<d)>>>d)==c
c<(x>>d) => ((c<<d)|((1<<d)-1))<ux : -1<c, 0<d, ((c<<d)>>d)==c
0<ux => (x==0)==0                 x<u1 => x==0                      x<uc => (x==-1)==0 : -2<x, x<c
(x-y)+(y-z) => x-z                (x-z)-(y-z) => x-y                (x-y)-(x-z) => z-y
(x*c)+x => x*(c+1)                x*x => x : -1<x, x<2              (x|c)^c => x&(c^-1)
x/x => 1 : x                      0/x => 0 : x                      x%x => 0 : x
(x^c)<u(y^c) => x<y : c, (c<<1)==0  x<(y+c) => (x+(0-c))<y : !, @(x+(0-c))
(x+c)<y => x<(y+(0-c)) : !, @(y+(0-c))
((x+c)*d)+e => (d*x)+(e-d) : (c*d)==(0-d)
(x+(y+c))+d => (y+x)+(c+d)
(x&c)|d => ((c-d)&x)+d : (c&d)==d
((x+c)|d)+e => x|d : (c+e)==0, -1<d, d<(c&(0-c))
((x+c)&d)+e => x&d : (c+e)==0, d<0, (d^-1)<(c&(0-c))
")
;; The text in front of `=>`, each way round, then what stands after-term it and what has to be sure, in bytes: an operation in front of its two sides, or a name, or
;; a number. In front of that its length and how its right side must be made. LISTS: for each operation and each one that its left side was made by, the rules that may fit.
(def NAME-X 64) (def NAME-N 67) (def NAME-C 68) (def NAME-P 70) (def NAME-E 71) (def EXISTS 126) (def EXACT 127) (def NAUGHT 130)
(def LISTS 512)
;; The masks on multiply-add and multiply-xor chains take the rule text
;; and its index beyond 4608 bytes. check-index checks every entry against the room.
(room WAYS-AS 4864 rules-read)
(room RULE-TEXT 8)
(room TURNS 16)
(def (coming) (let (p (load8 RULE-TEXT 0) c (load1 p 0)) (if (and c (<= c 32)) (do (store8 RULE-TEXT 0 (+ p 1)) (coming)) c)))
(def (text-on n) (let (p (load8 RULE-TEXT 0)) (store8 RULE-TEXT 0 (+ p n)) (load1 p 0)))
(def (takes c) (if (= (coming) c) (text-on 1) 0))
(def (operation-in)
  (let (c (coming) d (load1 (load8 RULE-TEXT 0) 1) three (= (load1 (load8 RULE-TEXT 0) 2) c))
    (case c '<' (if (= d '<') (do (text-on 2) 33) (= d 'u') (do (text-on 2) 38) (do (text-on 1) 37)) '>' (do (text-on (+ 2 three)) (+ 34 three))
      '=' (if (= d '=') (do (text-on 2) 36) 0)
      (let (op (case c '+' 24 '-' 25 '*' 26 '/' 27 '%' 28 '&' 30 '|' 31 '^' 32 0)) (do (if op (text-on 1)) op)))))
(def (term-in out)
  (if (takes '(') (let (e (sum-in out)) (do (text-on 1) e))
    (let (minus (takes '-') c (coming))
      (store1 out 0 (if (< c 'a') (let (n (rec go (n 0) (if (u< (- (load1 (load8 RULE-TEXT 0) 0) '0') 10) (go (+ (* 10 n) (- (text-on 1) '0'))) n))) (+ NAUGHT (if minus (- 0 n) n)))
                      (do (text-on 1) (case c 'c' NAME-C 'd' (+ NAME-C 1) 'e' NAME-E 'p' NAME-P 'n' NAME-N (+ NAME-X (- c 'x'))))))
      (+ out 1))))
(def (sum-in out)
  (let (e (term-in out) op (operation-in))
    (if (not op) e
      (do (rec go (p e) (if (> p out) (do (store1 p 0 (load1 p -1)) (go (- p 1))))) (store1 out 0 op) (term-in (+ e 1))))))
(def (after-term p) (if (< (load1 p 0) NAME-X) (after-term (after-term (+ p 1))) (+ p 1)))
;; The term at p with the sides of its k-th sum way-round if bit k of the first word of TURNS is set; the second one counts them.
(def (way-round p out)
  (let (op (load1 p 0) l (+ p 1) r (if (< op NAME-X) (after-term l) 0))
    (store1 out 0 op)
    (if (not r) (+ out 1)
      (let (turns (and (case op (24 26 30 31 32 36) 1 0) (!= (load1 l 0) (load1 r 0)) (< (load1 r 0) NAME-N)) turn (and turns (& (>> (load8 TURNS 0) (load8 TURNS 8)) 1)))
        (store8 TURNS 8 (+ (load8 TURNS 8) turns))
        (way-round (if turn l r) (way-round (if turn r l) (+ out 1)))))))
(closed (rules-read to)
  (store8 RULE-TEXT 0 (+ IDENTITIES 8))
  ;; Read one identity into the unused index before filling it.
  (let (line to
        end (rec next (out (+ to LISTS))
          (if (not (coming)) out
            (let (rhs (sum-in line) conds (do (coming) (text-on 2) (sum-in rhs))
                  e (if (takes ':') (rec go (e conds) (let (e (if (takes '!') (do (store1 e 0 EXACT) (+ e 1)) (takes '@') (do (store1 e 0 EXISTS) (sum-in (+ e 1))) (sum-in e))) (if (takes ',') (go e) e))) conds))
              (store1 e 0 0)
              (rec go (k 0 out out)
                (let (from (do (store8 TURNS 0 k) (store8 TURNS 8 0) (way-round line (+ out 2))) n (- (+ e 1) rhs) all (<< 1 (load8 TURNS 8)))
                  (store1 out 0 (+ (- from out) n))
                  (let (right (load1 (after-term (+ out 3)) 0)) (store1 out 1 (if (< right NAME-X) right (< right NAME-C) NAME-X 0)))
                  (copy from rhs n)
                  (if (< (+ k 1) all) (go (+ k 1) (+ from n)) (next (+ from n)))))))))
    ;; For each operation, index zero holds the rules for any left operand.
    ;; Build a separate list only for left operations named by some rule.
    (rec go (i 0 at (& (+ end 1) -2) mask 0)
      (if (< i 240)
        (let (slot (+ to (* 2 i)) k (& i 15))
          (if (and k (not (& mask (<< 1 k))))
            (do (store2 slot 0 (load2 (- slot (* 2 k)) 0)) (go (+ i 1) at mask))
            (do (store2 slot 0 (- at to))
                (rec each (p (+ to LISTS) at at mask (if k mask 0))
                  (if (< p end)
                    (let (left (load1 p 3) op (= (- (load1 p 2) 24) (>> i 4)) fits (and op (or (>= left NAME-X) (= (- left 23) k))))
                      (if fits (store2 at 0 (- p to)))
                      (each (+ p (load1 p 0)) (+ at (* 2 fits)) (if (and op (< left NAME-X)) (| mask (<< 1 (- left 23))) mask)))
                    (do (store2 at 0 0) (go (+ i 1) (+ at 2) mask)))))))))))

;; FITS: the term at p is how r was made. Gives where the text goes on, or 0. W holds the value of each name.
(def (slot-of w t) (+ w (* 8 (- t NAME-X))))
(def (alike r s) (or (= (holder r) (holder s)) (and (known r) (known s) (= (lo r) (lo s)))))
(closed (fits-to w p r)
  (let (t (load1 p 0))
    (if (< t NAME-X) (and (= (made-op r) t) (or (< t 33) (> t 35) (and (known (made-b r)) (u< (lo (made-b r)) 64))) (let (q (fits-to w (+ p 1) (made-a r))) (and q (fits-to w q (made-b r)))))
      (< t EXACT) (let (s (load8 (slot-of w t) 0))
        (and (if (>= s 0) (alike r s) (and (or (< t NAME-C) (known r)) (or (!= t NAME-P) (power (lo r))) (do (store8 (slot-of w t) 0 r) 1))) (+ p 1)))
      (and (is r (- t NAUGHT)) (+ p 1)))))
(room READ-ON 8)
(def (bound-as w t) (if (= t NAME-N) (int-const (top-bit (lo (load8 (slot-of w NAME-P) 0)))) (>= t EXACT) (int-const (- t NAUGHT)) (load8 (slot-of w t) 0)))
;; What is made on the way may follow rules of its own.
(closed (built w p)
  (let (t (load1 p 0))
    (if (>= t NAME-X) (do (store8 READ-ON 0 (+ p 1)) (bound-as w t))
      (let (a (built w (+ p 1)) b (built w (load8 READ-ON 0)) on (load8 READ-ON 0) r (make t a b)) (do (store8 READ-ON 0 on) r)))))
;; Can no whole number come out too long?
(closed (exact? op al ah bl bh)
  (case op 24 (sum-range-fits al ah bl bh) 25 (and (!= bl LOWEST) (sum-fits al (- 0 bh)) (sum-fits ah (- 0 bl))) 26 (muls-fit al ah bl bh)
    33 (and (= (>>> (<< al bl) bl) al) (= (>>> (<< ah bl) bl) ah)) 1))
;; LIES-IN: what the term at p lies in, into LOW and HIGH, without making it. Gives 1 if nothing in it can wrap.
(closed (lies-in w p)
  (let (t (load1 p 0))
    (if (>= t NAME-X) (let (r (if (>= t EXACT) 0 (bound-as w t))) (do (store8 READ-ON 0 (+ p 1)) (if (>= t EXACT) (both (- t NAUGHT) (- t NAUGHT)) (both (lo r) (hi r))) 1))
      (let (ok (lies-in w (+ p 1)) al (load8 LOW 0) ah (load8 HIGH 0) q (load8 READ-ON 0) ok2 (lies-in w q) bl (load8 LOW 0) bh (load8 HIGH 0)
            u (load1 p 1) v (load1 q 0) names (and (u< (- u NAME-X) 6) (u< (- v NAME-X) 6)) s (if (and names (u< (- t 36) 3)) (compared t (bound-as w u) (bound-as w v)) 0))
        (do (if s (both (lo (- s 1)) (lo (- s 1)))
              (and (= al ah) (= bl bh) (gives? t al bl)) (both (calc t al bl) (calc t al bl))
              (and names (= t 30) (= bl bh) (= (& (^ (known-zeros (bound-as w u)) -1) bl) 0)) (both 0 0)
              (bounds t al ah bl bh))
            (and ok ok2 (exact? t al ah bl bh)))))))
;; @ must use the same simplifications as emission, including constant folding.
(def (all-sure w p left right newest)
  (rec go (p p)
    (case (load1 p 0) 0 1 EXACT (and (lies-in w left) (lies-in w right) (go (+ p 1)))
      EXISTS (and (< (built w (+ p 1)) newest) (go (load8 READ-ON 0)))
      (do (lies-in w p) (and (or (> (load8 LOW 0) 0) (< (load8 HIGH 0) 0) (and (= (load1 p 0) NAME-X) (known-ones (bound-as w NAME-X)))) (go (load8 READ-ON 0)))))))
(closed (ruled op a b)
  (let (w (fresh 64) left (- (made-op a) 23) right (made-op b) list (+ WAYS-AS (load2 (+ WAYS-AS (<< (+ (<< (- op 24) 4) (if (u< left 16) left 0)) 1)) 0)))
    (rec go (l list)
      (let (r (+ WAYS-AS (load2 l 0)))
        (if (or (= r WAYS-AS) (and (u< (- op 33) 3) (known b) (not (u< (lo b) 64)))) 0
          (not (or (= (load1 r 1) NAME-X) (= (load1 r 1) right))) (go (+ l 2))
          (let (p (do (rec none (i 0) (if (< i 8) (do (store8 (+ w (* 8 i)) 0 -1) (none (+ i 1))))) (fits-to w (+ r 3) a)) q (if p (fits-to w p b) 0))
            (if (and q (all-sure w (after-term q) (+ r 2) q (max a b))) (+ (built w q) 1) (go (+ l 2)))))))))
