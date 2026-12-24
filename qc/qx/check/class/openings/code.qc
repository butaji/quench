(data (Code bare)
  (IsCode (any (or int sym
    (code (pair (lits quote) (pair data nil)))
    (code (pair (lits if) (pair Code (pair Code (pair Code nil)))))
    (code (pair (lits let) (pair (seq (pair sym (pair Code nil))) (pair Code nil))))
    (code (pair (lits fn) (pair (seq sym) (pair Code nil))))
    (code (pair (lits %cons %add) (pair Code (pair Code nil))))
    (code (pair (lits %car %alloc) (pair Code nil)))
    (code (pair (but quote if let fn %cons %add %car %alloc) (seq Code)))))))
