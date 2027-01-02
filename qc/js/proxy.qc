;; PROXIES. A proxy has no fields. Its metatable is a function, so who looks for a field there, or in what comes from it, calls that: it gives a block
;; (js/accessors.qc), and what reads or writes the field asks the block. Who says Proxy lets any name have one.
;; All else that can be done with a proxy its `asks` does, a function of js/library.qc: of what is asked, and for which key.
(def (js-proxy? (o val)) (let (m (meta-of o)) (and (!= m 0) (not (table? m)))))
(def (js-asks-key) val (name-of "\s#asks"))
(rare (proxy-asked (o val) name (k val)) val (lua-first (lua-call-4 (raw-get o (js-asks-key)) o (name-of name) k (val 0))))
(rare (proxy-asked-with (o val) name (k val) (d val)) val (lua-first (lua-call-4 (raw-get o (js-asks-key)) o (name-of name) k d)))
(closed (js-proxy-block (f val) (self val) (k val)) val (do (store8 ROOTS R-PROXY-KEY k) (loadv f 24)))
(closed (js-proxy-made (f val) (self val) (gives val) (takes val) (asks val) (as val)) val
  (let (given (do (only-at-run) (fn-holding js-proxy-block (stay-4 gives takes (int-word LETS-ALL) (val 0)))) t (new-table))
    (raw-set t (js-asks-key) asks) (kept-from t) (store8 t 24 given) (store1 t 1 0) (proto-index-used)   ; what is no table can't be set as others are
    (if (function-object? as) (do (store8 as 16 t) as) t)))
(def (proxy-asked-for (f val) (self val)) val (js-key-text f (loadv ROOTS R-PROXY-KEY)))
;; Reflect.get and Reflect.set for somebody else than the object that has the field.
(closed (js-read-for (f val) (self val) (o val) (k val) (who val)) val (js-told who (lua-index o k)))
(closed (js-written-for (f val) (self val) (o val) (k val) (v val) (who val)) val
  (let (x (lua-index o k) r (js-own-holder who))
    (if (js-block? x) (let (g (stay-at x A-TAKES)) (if g (do (lua-call-2 g who v) (val TRUE)) (val FALSE)))
      (= r 0) (val FALSE)
      (js-proxy? r) (proxy-asked-with r "value" k v)
      (do (lua-set-index who k v) (val TRUE)))))
;; What a function of ours does with an array behind a proxy it does with a plain copy. What is different then is written through the proxy.
(def (js-proxied? (x val)) (and (table? x) (js-proxy? x)))
(rare (proxy-calls (f val) (l val)) val (proxy-asked-with (lua-first l) "call" f (js-array-of f (lua-rest l 1))))
(rare (proxy-plain (x val)) val (proxy-asked x "call" (val 0)))
