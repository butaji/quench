;; A FUNCTION AS LETTERS. What `string.dump` gives is the text it comes from and which of the functions in it it is: a program has no second form. In front stands what
;; Lua's own begin with, so that what isn't one, or is of another kind of lua, is known at once.
;;   the head, 2*(the number of the function - 1) + (is nothing told of it?) behind two bytes of 0, which Lua's own never has there (chunk.qc), the length of the name, the name, the length of the text, the text
(def HEAD-SIZE 31)
;; "\27Lua", 5.4, 0, "\x19\x93\r\n\x1a\n", the sizes of a step, an integer and a float; then the integer 0x5678 and the float 370.5. That integer is made from two
;; halves: as one it could be the number of a function (need-constants), and then one that isn't in the file.
(def (head-byte i)
  (if (= i 15) 0x78 (= i 16) 0x56 (< i 15) (& (>> (if (< i 8) 0x9319005461754c1b 0x0808040a1a0a0d) (* 8 (& i 7))) 255) (< i 23) 0 (& (>> (int 370.5) (* 8 (- i 23))) 255)))
(def (head-fault i)
  (if (< i 4) "not a binary chunk" (< i 5) "version mismatch" (< i 6) "format mismatch" (< i 12) "corrupted chunk" (< i 13) "instruction size mismatch" (< i 14) "lua_Integer size mismatch"
    (< i 15) "lua_Number size mismatch" (< i 23) "integer format mismatch" "float format mismatch"))
(room ASKED-FN 8)        ; which function of the text that is read is asked for, as its number - 1
(rare (told-dump (f val) (g val) (strip val)) val
  (let (d (about-of (need-function 1 "dump" g)))
    (if (= d 0) (fails "unable to dump given function")
      (let (bare (if (lua-truth strip) 1 (= (about-at d D-LINES 1) (int-word -1))) name (if bare (str-text "") (loadv d D-SOURCE))
            body (loadv d D-FROM) order (if body 1 (int-of (loadv d D-ORDER))) text (loadv d D-TEXT)
            out (rec go (i 0 out (text-buffer)) (if (< i HEAD-SIZE) (go (+ i 1) (append-byte out (head-byte i))) out)))
        (text-done (with-length (with-length (add-number out (<< (+ (* 2 order) bare) 16) 8 1 0) name)
                     (if body (dump-body d text) text)))))))
;; The sole child of a new chunk, at the same line and with the original source name.
(rare (dump-body (d val) (text val)) val
  (let (at (int-of (loadv d D-FROM)) end (int-of (loadv d D-TO))
        out (rec go (n (int-of (loadv d D-FIRST)) out (text-buffer))
              (if (> n 1) (go (- n 1) (append-byte out 10)) out)))
    (text-done (append-text (append-all out (str-text "return function")) text at (- end at)))))
(def (with-length (out val) (s val)) val (append-all (add-number out (str-len s) 8 1 0) s))
;; Such letters are read as the text in them.
(rare (not-binary why) (int (thrown (str-join (named-binary) (str-join (str-text ": bad binary format (") (str-join (str-text why) (str-text ")")))))))
(def (named-binary) val
  (let (s (loadv ROOTS R-CHUNK)) (case (byte-or-0 s 0) ('@' '=') (str-part s 1 (- (str-len s) 1)) 27 (str-text "binary string") s)))
(closed (parse-dumped p n)
  (let (i (rec go (i 0) (if (and (< i (min n HEAD-SIZE)) (= (load1 (+ p i) 0) (head-byte i))) (go (+ i 1)) i)))
    (if (and (< i n) (< i HEAD-SIZE)) (not-binary (head-fault i))
      (and (> n (+ HEAD-SIZE 1)) (load1 (+ p HEAD-SIZE) 1)) (parse p n)
      (not (block-on B-TOLD)) (not-binary "truncated chunk")
      (let (at (+ p HEAD-SIZE) left (- n HEAD-SIZE 24) name (if (< left 0) HIGHEST (load8 at 8)) whole (and (>= left 0) (<= (u< left name) 0)) text (if whole (load8 (+ at name) 16) 0))
        (if (or (not whole) (u< (- left name) text)) (not-binary "truncated chunk")
          (do (store8 ASKED-FN 0 (>> (load8 at 0) 17)) (store8 STRIPS 0 (& (>> (load8 at 0) 16) 1))
              (store8 REMARKS 0 (| (load8 REMARKS 0) TELLS))
              (store8 ROOTS R-CHUNK (if (load8 STRIPS 0) (str-text "=?") (str-of (+ at 16) name)))
              (let (main (parse (+ at 24 name) text))
                (if (u< (load8 ASKED-FN 0) (load8 TOLD-COUNT 0)) main (not-binary "corrupted chunk")))))))))
;; The function of the last text that is asked for.
(rare (told-closure) val
  (let (d (told-of-text (+ (load8 ASKED-FN 0) 1)) n (rec go (n 0) (if (= (about-at d D-UPS (+ n 1)) 0) n (go (+ n 1)))))
    (do (if (load8 ASKED-FN 0) (store8 ANY-GLOBALS 0 1)) (catching-closure (int-of (loadv d D-FN)) n d))))
;; All the N that it holds is new; the first of it are the globals. Behind them stands what is told of it, if there is something.
(rare (catching-closure f n (d val)) val
  (let (c (lua-closure f (+ n (!= d 0))))
    (do
      (rec go (k 0) (if (<= k n) (do (if (or (< k n) (!= d 0)) (store8 c (up-word k) (if (< k n) (val 0) d))) (go (+ k 1)))))
      (rec go (k 0) (if (< k n) (do (if (and (or (load8 ASKED-FN 0) (load8 MAIN-CATCHES 0)) (!= (up-word k) (if (load8 ENV-LOCAL 0) (up-word 0) (user-globals (fn f))))) (store8 c (up-word k) (lua-cell (val 0)))) (go (+ k 1)))))
      (if n (hold! c (up-word 0) (loadv ROOTS R-GLOBALS)))
      c)))
