(define (left-out this n a b c) (-> ((seq Level) (or int (seq Value)) Value Value Value) never)
  (lua-raise "this built-in is not in the binary: the program reaches it only by a name made at run time"))
