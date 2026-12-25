import Std.Data.HashMap
import Std.Data.HashSet
/-!
Writes the certificate of one program: `lean --run proof/Cert.lean RESIDUAL TWIN [doubles]` reads what `mix` left of the
program and the typed program it was made from, finds the function that does the program's work, and prints a
Lean file that states and proves `Jones` about the two. Nothing here is trusted: a wrong guess is a proof
that Lean refuses. What is trusted is `term`, which reads QC into `E`, `doubles`, which reads the program over
JavaScript's numbers, and the semantics in `Jones.lean`. The trusted numeric readers include `countdown`,
`mixedCounter` and `Exact.integerTwin`. The output readers `foldedWord`, `printedArgument` and `tailOutput`
select only the arithmetic kernel ending at the value passed to the printer.
When no function of the residual is the program's, it says what stands in the way and exits with 2.
-/
inductive S | atom (s : String) | list (xs : List S) deriving Inhabited, BEq

partial def S.show : S → String
  | .atom s => s
  | .list xs => "(" ++ " ".intercalate (xs.map S.show) ++ ")"

/-- Require exactly one complete term. Texts keep their quotes. -/
def read (bytes : ByteArray) : Option S := Id.run do
  let mut open_ : Array (Array S) := #[#[]]
  let mut i := 0
  while i < bytes.size do
    let c := bytes[i]!
    if c == 40 then open_ := open_.push #[]; i := i + 1
    else if c == 41 then
      if open_.size ≤ 1 then return none
      let top := S.list open_.back!.toList
      open_ := open_.pop
      open_ := open_.modify (open_.size - 1) (·.push top)
      i := i + 1
    else if c ≤ 32 then i := i + 1
    else
      let start := i
      if c == 34 then
        i := i + 1
        while i < bytes.size && bytes[i]! != 34 do i := i + (if bytes[i]! == 92 then 2 else 1)
        if i ≥ bytes.size then return none
        i := i + 1
      else while i < bytes.size && bytes[i]! > 32 && bytes[i]! != 40 && bytes[i]! != 41 do i := i + 1
      let some text := String.fromUTF8? (bytes.extract start i) | return none
      let atom := S.atom text
      open_ := open_.modify (open_.size - 1) (·.push atom)
  let #[#[term]] := open_ | return none
  return some term

#guard read "(x) extra".toUTF8 == none
#guard read "(x))".toUTF8 == none
#guard read "((x)".toUTF8 == none
#guard read "\"x".toUTF8 == none
#guard read "(x)".toUTF8 == some (.list [.atom "x"])

structure Fn where
  params : List String
  body : S
  deriving Inhabited
abbrev Fns := Std.HashMap String Fn

/-- Every function a `let` binds, and every call with a name at its head. -/
partial def gather (t : S) (st : Fns × Array (String × List S)) : Fns × Array (String × List S) :=
  match t with
  | .atom _ | .list [] | .list (.atom "quote" :: _) => st
  | .list (.atom "let" :: .list bs :: rest) => rest.foldl (fun st x => gather x st) (bs.foldl (init := st) fun st b =>
      match b with
      | .list [.atom f, .list [.atom "fn", .list ps, body]] => gather body (st.1.insert f ⟨ps.map S.show, body⟩, st.2)
      | .list [_, v] => gather v st
      | _ => st)
  | .list (.atom h :: as) => as.foldl (fun st x => gather x st) (st.1, st.2.push (h, as))
  | .list xs => xs.foldl (fun st x => gather x st) st

/-- `E` of `Jones.lean`, with the names of functions still in it. -/
inductive T
  | var (i : Nat) | lit (v : String) | real (s : String) | op (o : String) (as : List T) | ite (c a b : T)
  | lete (v b : T) | call (f : String) (as : List T) | load (p : T) (i : Int) | store (p : T) (i : Int) (v : T) | poll
  deriving BEq, Inhabited

def ops : List (String × String) := [("%add", "add"), ("%sub", "sub"), ("%and", "and"), ("%eq", "eq"), ("%le", "le"), ("%lt", "lt"),
  ("%mul", "mul"), ("%div", "div"), ("%rem", "rem"), ("%or", "or"), ("%xor", "xor"), ("%shl", "shl"), ("%shr", "shr"), ("%fadd", "fadd"),
  ("%fsub", "fsub"), ("%fmul", "fmul"), ("%fdiv", "fdiv"), ("%frem", "frem"), ("%fpow", "fpow"), ("%fsqrt", "fsqrt"), ("%ffloor", "ffloor"),
  ("%flt", "flt"), ("%fle", "fle"), ("%feq", "feq"), ("%i2f", "i2f"), ("%f2i", "f2i")]
def int (n : Int) : T := .lit s!"(.int {if n < 0 then s!"({n})" else s!"{n}"})"
def number? (s : String) : Option T :=
  match s.toInt? with
  | some n => some (int n)
  | none => match s.toList with
    | c :: d :: _ => if c.isDigit || (c == '-' && d.isDigit) then some (.real s) else none
    | _ => none

/-- A QC term as an `E`, or the first thing in it that no `E` has. -/
partial def term (fns : Fns) (env : List String) : S → Except String T
  | .atom "#t" | .list [.atom "quote", .atom "#t"] => pure (.lit "(.bool true)")
  | .atom "#f" | .list [.atom "quote", .atom "#f"] => pure (.lit "(.bool false)")
  | .atom a => match env.idxOf? a, number? a with
    | some i, _ => pure (.var i)
    | _, some n => pure n
    | _, _ => throw s!"reads {a}"
  | .list [.atom "%pause"] => pure .poll
  | .list [.atom "if", c, a, b] => return .ite (← term fns env c) (← term fns env a) (← term fns env b)
  | .list [.atom "let", .list [], b] => term fns env b
  | .list [.atom "let", .list (.list [.atom x, v] :: bs), b] => match v with
    | .list (.atom "fn" :: _) => throw "makes a function"
    | _ => return .lete (← term fns env v) (← term fns (x :: env) (.list [.atom "let", .list bs, b]))
  | .list (.atom h :: as) => do
    if let some o := ops.lookup h then return .op o (← as.mapM (term fns env))
    match h, as with
    | "%load", [p, .atom i] | "%slot", [p, .atom i] => if let some i := i.toInt? then return .load (← term fns env p) i
    | "%store", [p, .atom i, v] | "%slot!", [p, .atom i, v] => if let some i := i.toInt? then return .store (← term fns env p) i (← term fns env v)
    | _, _ => pure ()
    if fns.contains h && !env.contains h then return .call h (← as.mapM (term fns env))
    throw (if h.startsWith "%" then s!"does {h}" else s!"calls {h}")
  | t => throw s!"has {t.show}"

/-- With its lets put in place, over what the parameters stand for; only for comparing. -/
partial def T.over (env : List T) : T → T
  | .op "sub" [v, k] => if k == int 1 then .op "add" [v.over env, int (-1)] else .op "sub" [v.over env, k.over env]
  | .var i => env[i]?.getD (.var (1000 + i))
  | .op o as => .op o (as.map (·.over env))
  | .ite c a b => .ite (c.over env) (a.over env) (b.over env)
  | .lete v b => match v with
    | .store .. | .poll => .lete (v.over env) (b.over (.poll :: env))
    | _ => b.over (v.over env :: env)
  | .call f as => .call f (as.map (·.over env))
  | .load p i => .load (p.over env) i
  | .store p i v => .store (p.over env) i (v.over env)
  | t => t
partial def T.calls : T → List (String × List T)
  | .op _ as => as.flatMap T.calls
  | .ite c a b => c.calls ++ a.calls ++ b.calls
  | .lete v b => v.calls ++ b.calls
  | .call f as => (f, as) :: as.flatMap T.calls
  | .load p _ => p.calls
  | .store p _ v => p.calls ++ v.calls
  | _ => []
partial def T.text (at_ : String → Nat) : T → String
  | .var i => s!".var {i}" | .lit v => s!".lit {v}" | .real s => s!".real \"{s}\"" | .poll => ".poll"
  | .op o as => s!".op .{o} [{", ".intercalate (as.map (·.text at_))}]"
  | .ite c a b => s!".ite ({c.text at_}) ({a.text at_}) ({b.text at_})"
  | .lete v b => s!".lete ({v.text at_}) ({b.text at_})"
  | .call f as => s!".call {at_ f} [{", ".intercalate (as.map (·.text at_))}]"
  | .load p i => s!".load ({p.text at_}) {i}"
  | .store p i v => s!".store ({p.text at_}) {i} ({v.text at_})"

/-- A function and all it calls, the function first; `none` when one of them is no `E`. -/
partial def closed (fns : Fns) (f : String) (seen : Array (String × T) := #[]) : Option (Array (String × T)) := do
  if seen.any (·.1 == f) then return seen
  let fn ← fns[f]?
  let t ← (term fns fn.params fn.body).toOption
  if t.calls.any fun c => (fns[c.1]?.map (·.params.length)) != some c.2.length then none
  t.calls.foldlM (fun seen c => closed fns c.1 seen) (seen.push (f, t))

/-- Is parameter `k` handed on as it came in by a function that calls only itself? -/
def kept (P : Array (String × T)) (k : Nat) : Bool :=
  P.size == 1 && (P[0]!.2.over ((List.range 9).map T.var)).calls.all fun c => c.2[k]? == some (.var k)

/-- What Rule 1 has found so far: for a function of the residual and one of the program, what each is called
    with, over shared variables. `slot` is where the residual leaves its answer, when it does. `met` is every
    call of a residual's function, `last` the variable a row counts with and its last value, and `opened` the
    program's functions the residual has put in place. -/
structure Steps where
  rows : Array ((String × String) × List T × List T) := #[]
  slot : Option (T × Int) := none
  met : Array ((String × String) × List T) := #[]
  last : Array ((String × String) × Nat × Int × Bool) := #[]
  opened : List String := []
  seen : Nat := 0

/-- What two calls have in common: a literal both hand over stays, anything else is a variable, and it is the
    same variable wherever the two calls agree in the same way. -/
def common (xs ys : List T) : List T :=
  let cols := xs.zip ys
  let free := (cols.filter fun (x, y) => !(x == y && (match x with | .lit _ | .real _ => true | _ => false))).eraseDups
  cols.map fun c => match free.idxOf? c with | some i => .var i | none => c.1

def int? : T → Option Int
  | .lit s => if s.startsWith "(.int " then (((s.drop 6).dropEnd 1).replace "(" "").replace ")" "" |>.toInt? else none
  | _ => none
/-- Does a function of the program come back to itself? -/
def recurs (P : Array (String × T)) (g : String) : Bool := Id.run do
  let calls (f : String) := ((P.toList.lookup f).map fun t => t.calls.map (·.1)).getD []
  let mut seen := calls g
  for _ in P do seen := (seen ++ seen.flatMap calls).eraseDups
  return seen.contains g

/-- Look for a call whose first iteration was specialized away. This
    guides row discovery only. The certificate uses the original terms. -/
private def peeledCall (body : T) (g : String) (args : List T) : Option (List T) := do
  let .ite (.op "le" [i, n]) (.call next xs) _ := body.over args | none
  guard (next == g && (← int? i) ≤ (← int? n))
  return xs.map fun
    | .op "add" [x, y] =>
      match int? x, int? y, y with
      | some a, some b, _ => int (a + b)
      | _, _, .op "mul" [v, k] => if k == int 1 then .op "add" [x, v] else .op "add" [x, y]
      | _, _, _ => .op "add" [x, y]
    | x => x

/-- Do the two bodies do the same? Each pair of calls met on the way widens the row of the two functions. -/
partial def same (P : Array (String × T)) (row : String × String) (r t : T) : StateT Steps Option Unit := do
  let same := same P row
  match r, t with
  | .ite (.op "eq" [i, n]) stop again, .ite (.op "le" [i', n']) (.call g next) _ => do
    -- a loop that tests after its last pass, where the program goes round once more to stop
    guard (i == i' && n == n')
    same again (.call g next)
    let .ite _ _ stop' := (← P.toList.lookup g).over next | failure
    same stop stop'
    if let (.var i, some n) := (i, int? n) then modify fun m => { m with last := m.last.push (row, i, n, false) }
  | .op o as, .op p bs => if o == p && as.length == bs.length then (as.zip bs).forM fun (a, b) => same a b else failure
  | .ite c a b, .ite c' a' b' => do
    -- A bottom-tested loop compares the incremented counter.
    if let (.op "le" [.op "add" [i, k], hi], .op "le" [j, bound], .call g next) := (c, c', a') then
      if i == j && k == int 1 && hi == bound && g == row.2 then
        same a a'
        let .ite _ _ stop := (← P.toList.lookup g).over next | failure
        same b stop
        if let (.var i, some n) := (i, int? hi) then modify fun m => { m with last := m.last.push (row, i, n, false) }
        return
    -- A rotated countdown compares the next counter instead of the current one.
    if let (.op "lt" [.op "add" [i, k], lo], .op "lt" [j, bound], .call g next) := (c, c', b') then
      if i == j && k == int (-1) && lo == bound && g == row.2 then
        same b b'
        let .ite _ stop _ := (← P.toList.lookup g).over next | failure
        same a stop
        if let (.var i, some n) := (i, int? lo) then modify fun m => { m with last := m.last.push (row, i, n, true) }
        return
    same c c'; same a a'; same b b'
  | .call f as, .ite c a b => do
    -- A shared call can take its selected argument from either branch.
    -- Split only the search for rows. Lean checks the original bodies.
    let some i := as.findIdx? (fun | .ite d _ _ => c == d | _ => false) | failure
    let .ite _ x y := as[i]! | failure
    same (.call f (as.set i x)) a
    same (.call f (as.set i y)) b
  | .call f as, .call g bs => do
    let mut bs := bs
    if g != row.2 && as != bs then
      if let some next := (P.toList.lookup g).bind (fun body => peeledCall body g bs) then
        if next.length == as.length && next.all as.contains then
          bs := next
    -- arguments that are calls themselves go in step too, and are one unknown value after that
    let calls (xs : List T) := (List.range xs.length).filter fun k => !(xs[k]!).calls.isEmpty
    let left := calls as
    let right := calls bs
    if left.length != right.length then failure
    -- The calling convention may permute the nested results too.
    -- Prefer a bijection already established by the enclosing row.
    let known := (← get).rows.find? (·.1 == (f, g))
    let perm : Option (List Nat) := do
      let (_, rs, ts) ← known
      let js ← left.mapM fun i => do
        let x ← rs[i]?
        ts.idxOf? x
      guard (js.eraseDups.length == right.length && js.all right.contains)
      return js
    let inner := left.zip (perm.getD right)
    let mut as := as
    for (i, j) in inner do
      same as[i]! bs[j]!
      let n := (← get).seen
      modify fun m => { m with seen := n + 1 }
      as := as.set i (.var (3000 + n)); bs := bs.set j (.var (3000 + n))
    let m ← modifyGet fun m => let m := { m with met := m.met.push ((f, g), as) }; (m, m)
    match m.rows.findIdx? (·.1 == (f, g)) with
    | none =>
      let all := common (as ++ bs) (as ++ bs)
      set { m with rows := m.rows.push ((f, g), all.take as.length, all.drop as.length) }
    | some k =>
      let (key, as', bs') := m.rows[k]!
      let all := common (as' ++ bs') (as ++ bs)
      set { m with rows := m.rows.set! k (key, all.take as.length, all.drop as.length) }
  | .lete (.store p i v) (.lit "(.int 0)"), t => do
    if ((← get).slot.getD (p, i)) != (p, i) then failure
    modify fun m => { m with slot := some (p, i) }
    same v t
  | r, .call g bs => do
    -- A residual can inline a whole mutual cycle up to its back edge.
    -- The current row proves that edge. Only open acyclic helpers before it.
    guard (g != row.2 && !recurs (P.filter (·.1 != row.2)) g)
    modify fun m => { m with opened := g :: m.opened }
    same r ((← P.toList.lookup g).over bs)
  | r, t => if r == t then pure () else failure

/-- Goes through the bodies of all rows until no call widens a row. -/
partial def settle (R P : Array (String × T)) (m : Steps) (rounds : Nat) : Option Steps := do
  guard (rounds > 0)
  let (_, next) ← ((do
    let mut k := 0
    while k < (← get).rows.size do
      let ((f, g), as, bs) := (← get).rows[k]!
      let some a := R.toList.lookup f | failure
      let some b := P.toList.lookup g | failure
      same P (f, g) (a.over as) (b.over bs)
      k := k + 1) : StateT Steps Option Unit).run { m with slot := none, seen := 0, met := m.met.take 1, last := #[], opened := [] }
  if next.rows.map (·.2) == m.rows.map (·.2) then some next else settle R P next (rounds - 1)

def preamble (name : String) : String :=
  s!"import Jones\nset_option linter.unusedVariables false\nopen Jones\n-- {name}\n"
def prog (name : String) (P : Array (String × T)) (body : T → String) : String :=
  s!"def {name} : Prog := [\n  " ++ ",\n  ".intercalate (P.toList.map fun (_, t) => body t) ++ "]\n" ++
  String.join (P.toList.zipIdx.map fun ((f, _), i) => s!"-- {i} is {f}\n")
def index (P : Array (String × T)) (f : String) : Nat := (P.findIdx? (·.1 == f)).getD 0
/-- An argument of the program's own call; a name is an input, any value. -/
def given : S → String
  | .atom a => match number? a with | some (.lit v) => v | some (.real s) => s!"(M.real \"{s}\")" | _ => "x"
  | _ => "x"

/-- All orders of a list. -/
def orders : List Nat → List (List Nat)
  | [] => [[]]
  | x :: xs => (orders xs).flatMap fun ys => (List.range (ys.length + 1)).map fun k => ys.take k ++ x :: ys.drop k

/-- Rule 2: is `f` a counted loop with a safepoint after each strip? -/
def counted (R P : Array (String × T)) (as bs : List S) : Option String := do
  let #[(_, body)] := R | none
  let #[(_, loop)] := P | none
  let vars := (List.range 9).map T.var
  -- With i ≤ e ≤ n, an equality test and a reversed strict branch
  -- give the same three cases. Keep the original tests in the proof.
  let (i, e, n, end_, again) ← match body.over vars with
    | .ite (.op "eq" [.var i, .var e]) (.ite (.op "eq" [.var j, .lit n]) end_ _) (.call _ again)
    | .ite (.op "lt" [.var i, .var e]) (.call _ again) (.ite (.op "lt" [.var j, .lit n]) _ end_) =>
      if j == e then some (i, e, n, end_, again) else none
    | _ => none
  guard (again[i]? == some (.op "add" [.var i, int 1]) && again[e]? == some (.var e))
  let steps (k : Nat) := (loop.over vars).calls.all fun c => c.2[k]? == some (.op "add" [.var k, int 1])
  -- the parameter that counts, and those the loop carries, on both sides
  let moving := (List.range bs.length).filter fun k => !kept P k
  let carried := (List.range as.length).filter fun k => k != i && k != e
  let fixed := (List.range bs.length).map fun k => match bs[k]? with | some (.atom a) => number? a | _ => none
  let tries := (moving.filter steps).flatMap fun count => (orders carried).map fun order => (count, (moving.filter (· != count)).zip order)
  -- pairs are (the program's parameter, the residual's)
  let start (xs : List S) (k : Nat) : Option Int := do match xs[k]? with | some (.atom a) => a.toInt? | _ => none
  let shift (count : Nat) : Int := ((start bs count).getD 0) - ((start as i).getD 0)
  let (count, pairs) ← tries.find? fun (count, pairs) =>
    let env := (List.range bs.length).map fun k => if k == count then T.var (if shift count == 0 then i else 1999) else match pairs.lookup k with
      | some r => .var r | none => (fixed[k]?.join).getD (.var (2000 + k))
    pairs.length == carried.length && moving.length == pairs.length + 1 && (start as i).isSome && (start bs count).isSome && match loop.over env with
    | .ite _ (.call _ next) (.var last) => pairs.all (fun (k, r) => next[k]? == again[r]?) &&
        pairs.any fun (_, r) => r == last && end_ == (again[r]?).getD .poll
    | _ => false
  let .ite _ _ (.var last) := loop.over vars | none
  let part (j : Nat) := if pairs.length == 1 then "s" else "s" ++ String.join (List.replicate j ".2") ++ (if j + 1 == pairs.length then "" else ".1")
  let place (k : Nat) (side : Nat × Nat → Nat) := (pairs.findIdx? (side · == k)).map part
  let counts := if shift count == 0 then ".int i" else s!".int (i + ({shift count}))"
  let atArgs := (List.range bs.length).map fun k => if k == count then counts else (place k (·.1)).getD (((bs[k]?).map given).getD "s")
  let args := (List.range as.length).map fun k => if k == i then ".int i" else if k == e then ".int e" else (place k (·.2)).getD "s"
  let tuple (xs : List String) := match xs with | [x] => x | xs => s!"({", ".intercalate xs})"
  let σ := " × ".intercalate (pairs.map fun _ => "Val")
  let n := (n.drop 6).dropEnd 1
  let first ← as[i]?.map S.show
  let strip ← as[e]?.map S.show
  some <| prog "R" R (·.text (index R)) ++ prog "T" P (·.text (index P)) ++
    s!"-- how the program's loop is called in pass i, how the residual's is, and what both answer\n" ++
    s!"def at_ (i : Int) (s : {σ}) : List Val := [{", ".intercalate atArgs}]\n" ++
    s!"def arg (i e : Int) (s : {σ}) : List Val := [{", ".intercalate args}]\n" ++
    s!"def ans (s : {σ}) : Val := {(place last (·.1)).getD "s"}\n" ++
    s!"def row : Row := \{ f := 0, g := 0, args := fun _ => loopArgs {first} {n} at_ arg }\n" ++
    s!"theorem optimal : Jones R T row \{ per := 4, every := 16384 } := by by_counting R T at_ arg ans {first} {tuple (pairs.map fun _ => "?_")}\n" ++
    s!"theorem starts (M : Model) (x : Val) : row.args M [{", ".intercalate (as.map given)}] [{", ".intercalate (bs.map given)}] :=\n" ++
    s!"  ⟨{first}, {strip}, {tuple (pairs.map fun (k, _) => ((bs[k]?).map given).getD "x")}, by decide, by decide, by decide, by decide, rfl, rfl⟩\n"

/-- Rule 1: do `f` and `g` go in step? -/
def inStep (R P : Array (String × T)) (f g : String) (as bs : List S) (theoremName := "optimal") : Option String := do
  let names := ((as ++ bs).filterMap fun | .atom a => if (number? a).isNone then some a else none | _ => none).eraseDups
  let arg : S → T
    | .atom a => (number? a).getD (.var (2000 + (names.idxOf? a).getD 0))
    | t => .lit t.show
  let all := common ((as ++ bs).map arg) ((as ++ bs).map arg)
  let m ← settle R P { rows := #[((f, g), all.take as.length, all.drop as.length)], met := #[((f, g), as.map arg)] } 20
  -- what a row counts with, and from where to where
  let counts (key : String × String) (as : List T) : Option (Nat × Int × Int × Bool) := do
    let (_, i, endAt, down) ← m.last.find? (·.1 == key)
    let k ← as.idxOf? (.var i)
    let first := (m.met.filter (·.1 == key)).filterMap fun c => c.2[k]? >>= int?
    let edge ← first.foldl (fun a n => some ((if down then max else min) (a.getD n) n)) none
    return if down then (i, endAt, edge, true) else (i, edge, endAt, false)
  guard (m.slot.isNone || m.rows.size == 1)
  let isSlot (x : T) := (m.slot.map (·.1)) == some x
  let row : (String × String) × List T × List T → String := fun (key@(f, g), as, bs) =>
    let count := counts key as
    let name (i : Nat) := if isSlot (.var i) then "l" else if (count.map (·.1)) == some i then "i" else s!"a{i}"
    let shown : T → String
      | .lit v => v
      | .real s => s!"M.real \"{s}\""
      | .var i => match name i with | "l" => ".ref l" | "i" => ".int i" | a => a
      | _ => "?"
    let free := (as ++ bs).filterMap (fun | .var i => some (name i) | _ => none) |>.eraseDups
    let ans := match m.slot with
      | some (p, i) => s!", ans := fun as v h _ h' => ∃ l, as[{(as.idxOf? p).getD 0}]? = some (.ref l) ∧ h' = h.put l {i} v, once := 1"
      | none => ""
    let (free, within) := match count with
      | some (_, lo, hi, down) =>
        let range := if down then s!"Down {lo} i {hi}" else s!"({lo} ≤ i ∧ i ≤ {hi})"
        ("i : Int" :: free.filter (· != "i"), range ++ " ∧ ")
      | none => (free, "")
    let ex := String.join (free.map fun x => s!"∃ {x}, ")
    s!"\{ f := {index R f}, g := {index P g}, args := fun M as bs => {ex}{within}as = [{", ".intercalate (as.map shown)}] ∧ bs = [{", ".intercalate (bs.map shown)}]{ans} }"
  let (_, as', _) ← m.rows[0]?
  let helpers := m.opened.eraseDups.filter fun g => m.rows.all (·.1.2 != g)
  let once := if m.slot.isSome then "{ once := 1 }" else "{}"
  some <| prog "R" R (·.text (index R)) ++ prog "T" P (·.text (index P)) ++
    s!"def rows : List Row := [\n  {",\n  ".intercalate (m.rows.toList.map row)}]\n" ++
    s!"theorem {theoremName} : Jones R T rows[0] {once} := by by_steps rows R T [{", ".intercalate (helpers.map fun g => toString (index P g))}]\n" ++
    s!"theorem starts (M : Model) (x : Val) (l : Nat) : rows[0].args M [{", ".intercalate ((as.zip as').map fun (a, p) => if isSlot p then "(.ref l)" else given a)}] [{", ".intercalate (bs.map given)}] := by row_args\n"

private def floatOp (h : String) : Option String :=
  [("%add", "%fadd"), ("%sub", "%fsub"), ("%mul", "%fmul"), ("%lt", "%flt"), ("%le", "%fle"), ("%eq", "%feq")].lookup h

/-- The typed program read over doubles, the only numbers JavaScript has: every number and every operation on
    numbers becomes the one on doubles. `none` when it uses what doubles do not have. -/
partial def doubles : S → Option S
  | .atom a => match a.toInt? with | some n => some (.atom s!"{n}.0") | none => some (.atom a)
  | t@(.list (.atom "quote" :: _)) => some t
  | .list [.atom "if", c, a, b] => do
    let c ← doubles c
    match c with
    | .list (.atom h :: _) => guard (["%flt", "%fle", "%feq"].contains h)
    | _ => failure
    return .list [.atom "if", c, ← doubles a, ← doubles b]
  | .list (.atom h :: as) => do
    let as' ← as.mapM doubles
    match floatOp h with
    | some h => return .list (.atom h :: as')
    | none => guard (!h.startsWith "%" || ["%fadd", "%fsub", "%fmul", "%fdiv", "%flt", "%fle", "%feq"].contains h || h == "%f2i"); return .list (.atom h :: as')
  | .list xs => return .list (← xs.mapM doubles)

/-- The function a call ends in when the one it names only hands its arguments on. -/
partial def through (fns : Fns) (f : String) (as : List S) : String × List S :=
  match fns[f]? with
  | some ⟨ps, .list (.atom g :: xs)⟩ =>
    if fns.contains g && g != f && ps.length == as.length && xs.all (fun | .atom x => ps.contains x | _ => false) then
      through fns g (xs.map fun x => ((ps.zip as).lookup x.show).getD x)
    else (f, as)
  | _ => (f, as)

partial def words : S → List String
  | .atom a => [a]
  | .list xs => xs.flatMap words
/-- What keeps a residual from being typed: of the functions made for the program (`v%` and `f_`), the one with
    the most of the program's operations and numbers, and then the least else. -/
def whyNot (fns : Fns) (twin : S) : String := Id.run do
  let want := (words twin).filter (fun w => (ops.lookup w).isSome || (number? w).isSome) |>.eraseDups
  let marks := [("%kind", "kind tests"), ("%alloc", "allocations"), ("%cons", "pairs made"), ("%car", "reads of a pair"), ("%f2i", "tries to make a float whole"),
    ("%slot", "reads of a mutable slot"), ("whole-out", "calls of whole-out"), ("js-math", "calls of js-math"), ("js-mul-num", "calls of js-mul-num"),
    ("js-less", "calls of js-less")]
  let mut best : Option (String × List String × Nat) := none
  for (f, fn) in fns do
    unless f.startsWith "v%" || f.startsWith "f_" do continue
    let ws := words fn.body
    -- a loop's own bound says most, then a test for a number
    let has := (want.map fun w => if !ws.contains w then 0 else if ["0", "1", "2"].contains w || (ops.lookup w).isSome then 1 else 10).sum
      + if ws.contains "%kind" && (ws.contains "int" || ws.contains "float") then 5 else 0
    if marks.any (ws.contains ·.1) && best.all fun b => b.2.2 < has || (b.2.2 == has && ws.length < b.2.1.length) then best := some (f, ws, has)
  let some (f, ws, _) := best | return "no function of the residual does the program's work alone"
  let n (w : String) := ws.count w
  return s!"{f} keeps " ++ ", ".intercalate (marks.filterMap fun (w, what) => if n w == 0 then none else some s!"{n w} {what}")

/-- Only follow the executed entry spine. In particular, a literal in a
    quotation, uncalled function or alternative is not a folded answer. -/
partial def entryBinds (s : S) : List (String × S × S) :=
  match s with
  | .list [.atom "let", .list bs, body] =>
    bs.flatMap (fun b => match b with
      | .list [.atom x, e] => (x, e, body) :: entryBinds e
      | _ => []) ++ entryBinds body
  | .list (.list [.atom "fn", _, body] :: _) => entryBinds body
  | .list [.list [.atom "let", .list [.list [.atom "argv", _]], body]]
  | .list [.list [.atom "let", .list [.list [.atom "argv%k72%", .list [.atom "quote", .list []]]], body]] => enter body
  | .list [.atom "%store", .atom _, .atom "0",
      mark@(.list [.atom "%seg-mark", .list [.atom "%seg-ask"], _])]
  | .list [.atom "%store", .atom _, .atom "0",
      .list [.atom "js-run-end", .atom _, mark@(.list [.atom "%seg-mark", .list [.atom "%seg-ask"], _])]] => entryBinds mark
  | .list [.atom "%seg-bind", _, .list [.atom "fn", _, body]]
  | .list [.atom "%seg-mark", _, .list [.atom "fn", _, body]] => entryBinds body
  | _ => []
where
  enter : S → List (String × S × S)
    | .list [.atom "let", .list bs, body] =>
      bs.filterMap (fun b => match b with
        | .list [.atom name, fn@(.list [.atom "fn", _, _])] => some (name, fn, body)
        | _ => none) ++ enter body
    | .list [.atom "fn", .list [], body] => entryBinds body
    | _ => []

private def entryProbe (name : String) (args : S) : S :=
  let body := S.list [.atom "let", .list [.list [.atom "x", .atom "1"]], .atom "x"]
  .list [.list [.atom "let", .list [.list [.atom name, args]], .list [.atom "fn", .list [], body]]]

#guard (entryBinds (entryProbe "argv%k72%" (.list [.atom "quote", .list []]))).length == 1
#guard (entryBinds (entryProbe "argv%k72%" (.atom "unknown"))).isEmpty
#guard (entryBinds (entryProbe "other%k72%" (.list [.atom "quote", .list []]))).isEmpty

/-- The arithmetic kernel ends at the argument passed to the dynamic call.
    Both call paths must consume the same read directly. The surrounding
    I/O and exception behavior are outside the arithmetic theorem. -/
def passedWord (arg : String) : S → Bool
  | .list [.atom "if", _, .list [.atom "if", _,
      .list (.list [.atom "%load", .atom f, .atom "3"] :: args),
      .list (.atom "call-other" :: .atom g :: rest)], .list [.atom "throw-type", _]] =>
    match args with
    | .atom _ :: .atom "1" :: .atom x :: pad =>
      f == g && args.dropLast == rest && x == arg && pad == List.replicate 3 (.list [.atom "quote", .list []])
    | _ => false
  | _ => false

private def probeCall (direct fallback : String) (padding : Nat := 2) : S :=
  let pad := List.replicate padding (S.list [.atom "quote", .list []])
  let args (x : String) := [S.atom "self", .atom "1", .atom x] ++ pad
  let fast := S.list (.list [.atom "%load", .atom "f", .atom "3"] :: args direct ++ pad.take 1)
  let slow := S.list (.atom "call-other" :: .atom "f" :: args fallback)
  .list [.atom "if", .atom "ptr", .list [.atom "if", .atom "fn?", fast, slow],
    .list [.atom "throw-type", .atom "error"]]

private def callProbe (direct fallback : String) : Bool :=
  passedWord "result" (probeCall direct fallback)

#guard callProbe "result" "result"
#guard !(passedWord "result" (probeCall "result" "result" 3))
#guard !(callProbe "result" "other")
#guard !(callProbe "other" "result")
#guard !(callProbe "other" "other")

/-- The ordinary string-key expansion of js-get. Match the complete
    conditional, including receiver, key and both exceptional branches. -/
private def propertyLookup (v key : S) : S :=
  let q (s : String) := S.list [.atom "quote", .atom s]
  let same (a b : S) := S.list [.atom "%eq?", a, b]
  let obj := S.list [.atom "if", same (.list [.atom "%kind", v]) (q "ptr"),
    same (.list [.atom "%len", v]) (.atom "O-WORDS"), q "#f"]
  let absent := S.list [.atom "if", .list [.atom "%null?", v], q "#t", same v (.atom "NULL")]
  let proto := S.list [.atom "proto-in", .list [.atom "%load", .list [.atom "seg-run-rec"], .atom "0"], v]
  let get (o : S) := S.list [.atom "obj-get", o, key, v]
  .list [.atom "if", obj, get v, .list [.atom "if", absent,
    .list [.atom "nullish-at", v, key, q "read", q "reading"], get proto]]

private def calleeLookup (e : S) : Bool :=
  match e with
  | .list [.atom "if", _, .list [.atom "obj-get", v@(.atom _), k@(.list [.atom "quote", .atom _]), _], _] =>
    e == propertyLookup v k
  | .list (.atom op :: _) => ["seg-run-rec", "global-met", "js-get"].contains op
  | _ => false

/-- Follow the lexical continuation of the store, allowing only the
    callee lookup between the initialization and its use. -/
partial def delivered (accept : String → S → Bool) (env index load : String) : S → Bool
  | .list [.atom "let", .list [.list [.atom x, e]], body] =>
    if x == env then false
    else if e == .list [.atom load, .atom env, .atom index] then
      accept x body
    else calleeLookup e && !(words e).contains env && delivered accept env index load body
  | _ => false

/-- A shared call has one argument and two empty padding slots. Only the
    argument expression belongs to the arithmetic proof. -/
private def sharedArg (e : S) : Option S := do
  let .list [.atom "call-shared", callee, .atom recv, .atom "1", arg,
      .list [.atom "quote", .list []], .list [.atom "quote", .list []],
      .list [.atom "quote", .list _]] := e | none
  match callee with
  | .list [.atom "js-get", .atom obj, .list [.atom "quote", .atom _]] => guard (obj == recv)
  | .atom _ => pure ()
  | _ => none
  return arg

/-- A read inlined at the call site must still come from the same slot.
    No other occurrence of the environment may intervene or follow. -/
private partial def inlineUse (accept : S → S → Bool) (env : String) (read : S) : S → Bool
  | .list [.atom "let", .list [.list [.atom x, e]], body] =>
    x != env && match sharedArg e with
    | some arg => accept read arg && (words e).count env == 1 && !(words body).contains env
    | none => calleeLookup e && !(words e).contains env && inlineUse accept env read body
  | _ => false

/-- The residual kernel is now a literal. Identify the single initialized
    lexical slot whose result is read, excluding setup stores and other data. -/
def foldedLiteral (accept : String → S → Bool) (binds : List (String × S × S)) (direct : S → S → Bool) : Option String := do
  let [answer] := binds.filterMap (fun (_, e, body) => do
    let .list [.atom store, .atom env, .atom index, .atom word] := e | none
    let load ← [("%slot!", "%slot"), ("%store", "%load")].lookup store
    let [(_, .list [.atom "%alloc", .atom size], _)] := binds.filter (·.1 == env) | none
    guard ((← index.toNat?) < (← size.toNat?))
    let access := binds.filterMap fun (_, t, _) => match t with
      | .list (.atom op :: .atom x :: .atom k :: rest) =>
        if x == env && k == index && ["%slot!", "%slot", "%store", "%load"].contains op
        then some (op, rest) else none
      | _ => none
    let writes := [(store, [S.atom "TDZ"]), (store, [.atom word])]
    guard ((access == writes ++ [(load, [])] && delivered accept env index load body) ||
      (access == writes && inlineUse direct env (.list [.atom load, .atom env, .atom index]) body))
    return word) | none
  return answer

private def directCall (x : String) (body : S) : Bool :=
  match body with
  | .list [.atom "let", .list [.list [_, call]], _] => passedWord x call
  | _ => false

/-- A folded number may be passed straight to the runtime's numeric
    printer. Only its argument belongs to the arithmetic certificate. -/
private def printedArgument (binds : List (String × S × S)) (integer : Bool) : Option S := do
  let printer := if integer then "int-tell" else "num-tell"
  let [(_, .list [.atom "fn", .list [.atom pre, .atom fmt, .atom post, .atom x],
      .list [.atom "let", .list [.list [_, .list [.atom "quote", .atom "apart"]]], body]], _)] :=
    binds.filter (·.1 == printer) | none
  guard (x.endsWith (if integer then "%int" else "%float") && [pre, fmt, post, x].eraseDups.length == 4)
  -- Require the argument in the conversion on the selected path.
  let consumed : Bool := match body with
    | .list [.atom "tell-value", .atom a, .atom b, .list [.atom "if",
        .list [.atom "%eq?", .atom f, .list [.atom "quote", .atom "%d"]],
        .list [.atom "tostr", .atom v], _]] => integer && a == pre && b == post && f == fmt && v == x
    | .list [.atom "tell-value", .atom a, .atom b, .list [.atom "formatted", .atom f, .atom v]] =>
      !integer && a == pre && b == post && f == fmt && v == x
    | .list [.atom "let", .list [.list [_, .list [.atom "%sys-out", .atom "1",
        .list [.atom "%symcat", .atom a, .list [.atom "%symcat",
          .list [.atom "tostr", .list [.atom "float-out", input]],
          .atom b]]]]], .atom "0"] =>
      a == pre && b == post && input == (if integer then .list [.atom "%i2f", .atom x] else .atom x)
    | _ => false
  guard consumed
  let [(_, call, _)] := binds.filter (fun (_, e, _) => match e with
    | .list (.atom name :: _) => name == printer
    | _ => false) | none
  let .list [_, .list [.atom "quote", .atom "\"\""], .list [.atom "quote", .atom how],
    .list [.atom "quote", .atom "\"\n\""], word] := call | none
  guard (if integer then how == "%d" else how == "%.14g" || how == "%.17g")
  return word

private def printedLiteral (binds : List (String × S × S)) (integer : Bool) : Option String := do
  let .atom word ← printedArgument binds integer | none
  return word

private def printedWord (binds : List (String × S × S)) : Option Nat := do
  let word ← printedLiteral binds true
  let value ← word.toNat?
  guard (toString value == word && value < 2^53)
  return value

def foldedWord (r : S) : Option Nat :=
  let binds := entryBinds r
  printedWord binds <|> (foldedLiteral directCall binds (· == ·) >>= String.toNat?)

private def printProbe (v : S) (repeatCall : Bool := false) (arg : String := "x%int") : Option Nat := do
  let src := "(fn (a f b x%int) (let ((_ (quote apart))) (tell-value a b (if (%eq? f (quote %d)) (tostr " ++ arg ++ ") 0))))"
  let printer ← read src.toUTF8
  let q (x : String) := S.list [.atom "quote", .atom x]
  let call := S.list [.atom "int-tell", q "\"\"", q "%d", q "\"\n\"", v]
  let bind (x : String) (e next : S) := S.list [.atom "let", .list [.list [.atom x, e]], next]
  foldedWord (bind "int-tell" printer (bind "answer" call (if repeatCall then bind "other" call (.atom "0") else .atom "0")))

#guard printProbe (.atom "42") == some 42
#guard (printProbe (.atom "42") true).isNone
#guard (printProbe (.atom "42") false "other").isNone
#guard (printProbe (.atom "9007199254740993")).isNone
#guard (printProbe (.list [.atom "quote", .atom "42"])).isNone

private def slotProbe (store load index : String) (overwrite : Bool := false) : Option Nat :=
  let bind (x : String) (e next : S) := S.list [.atom "let", .list [.list [.atom x, e]], next]
  let put (v : String) := S.list [.atom store, .atom "env", .atom "1", .atom v]
  let readBack := bind "result" (.list [.atom load, .atom "env", .atom index])
    (bind "out" (probeCall "result" "result") (.atom "out"))
  let use := if overwrite then bind "other" (put "7") readBack else readBack
  foldedWord <| bind "env" (.list [.atom "%alloc", .atom "2"])
    (bind "init" (put "TDZ") (bind "set" (put "42") use))

#guard slotProbe "%slot!" "%slot" "1" == some 42
#guard slotProbe "%store" "%load" "1" == some 42
#guard (slotProbe "%store" "%load" "0").isNone
#guard (slotProbe "%store" "%slot" "1").isNone
#guard (slotProbe "%store" "%load" "1" true).isNone

/-- For a closed exact-integer computation, compare to the original typed
    integer program. Lean checks its full body by definitional equality. -/
def progression (r t : S) : Option String := do
  let value ← foldedWord r
  let .list [.atom "let", .list [.list [.atom name, .list [.atom "fn", .list [_, _, _], _]]], .list [.atom g, .atom lo, .atom hi, .atom init]] := t | none
  guard (name == g)
  let a ← lo.toNat?
  let b ← hi.toNat?
  let s ← init.toNat?
  let P ← closed (gather t ({}, #[])).1 g
  let #[(_, .ite _ (.call _ [.op "add" [_, stride], _, _]) _)] := P | none
  let d ← int? stride
  guard (d > 0 && a < 2^47)
  return prog "T" P (fun e => e.text (index P)) ++
    s!"def R : Prog := [.lit (.int {value})]\n" ++
    s!"def entry := Progression.row {a} {b} {s}\n" ++
    "theorem optimal : Jones R T entry {} := by\n" ++
    s!"  exact Progression.folded {a} {b} {d} {s} {value} (by decide) (by decide) (by decide) (by decide) (by decide)\n" ++
    s!"theorem starts (M : Model) : entry.args M [] [.int {a}, .int {b}, .int {s}] := ⟨rfl, rfl⟩\n"

/-- Decimal input is converted as a rational inside Lean. -/
def decimal (s : String) : Option String := do
  let [a,b] := s.splitOn "." | none
  guard (s.length ≤ 40 && !a.isEmpty && !b.isEmpty)
  let n ← (a ++ b).toNat?
  guard (n > 0)
  return s!"(Normal.literal {n} {10^b.length})"

private def scaled (expected arg : String) (body : S) : Bool := Id.run do
  let .list [.atom "let", .list [.list [.atom product, e]],
      .list [.atom "let", .list [.list [.atom rounded, inner]],
      .list [.atom "let", .list [.list [_, outer]], _]]] := body | return false
  let kind (k : String) := S.list [.atom "%eq?", .list [.atom "%kind", .atom arg],
    .list [.atom "quote", .atom k]]
  let .list [.atom "if", ints, _, .list [.atom "if", floats,
      .list [.atom "%fmul", .atom scale, .atom input], _]] := e | return false
  return ints == kind "int" && floats == kind "float" && input == arg &&
    scale == expected && passedWord product inner && passedWord rounded outer

private def scaledProbe (input fallback : String) : S :=
  let kind (k : String) := S.list [.atom "%eq?", .list [.atom "%kind", .atom "x"],
    .list [.atom "quote", .atom k]]
  let e := S.list [.atom "if", kind "int", .atom "ints", .list [.atom "if", kind "float",
    .list [.atom "%fmul", .atom "2.0", .atom input], .atom "other"]]
  let bind (x : String) (e next : S) := S.list [.atom "let", .list [.list [.atom x, e]], next]
  bind "p" e (bind "r" (probeCall "p" fallback) (bind "out" (probeCall "r" "r") (.atom "out")))

#guard scaled "2.0" "x" (scaledProbe "x" "p")
#guard !(scaled "3.0" "x" (scaledProbe "x" "p"))
#guard !(scaled "2.0" "x" (scaledProbe "y" "p"))
#guard !(scaled "2.0" "x" (scaledProbe "x" "q"))
#guard (decimal "0.0").isNone
#guard (decimal "1.2.3").isNone

partial def fixedBody (slot : Nat) : T → Option String
  | .var i => if i == slot then some ".input" else none
  | .real s => do return s!".lit {← decimal s}"
  | .op op [a,b] => do
    let name ← [("fmul","mul"),("fadd","add"),("fdiv","div")].lookup op
    return s!".bin .{name} ({← fixedBody slot a}) ({← fixedBody slot b})"
  | _ => none

private def scaledInline (scale : String) (read arg : S) : Bool := Id.run do
  let .list (_ :: .list [.atom "js-get", _, .list [.atom "quote", .atom "floor"]] :: _) := arg | return false
  let some (.list [.atom "math-rare", .list [.atom "quote", .atom "mul"], .atom k, x]) :=
    sharedArg arg | return false
  return x == read && (k == scale || (k.toNat?.isSome && k ++ ".0" == scale))

private def inlineProbe (key : String) (receiver := "o") (arity := "1") : S :=
  let q := S.list [.atom "quote", .list []]
  .list [.atom "call-shared", .list [.atom "js-get", .atom "o", .list [.atom "quote", .atom "floor"]],
    .atom receiver, .atom arity, .list [.atom "math-rare", .list [.atom "quote", .atom "mul"],
      .atom "2", .list [.atom "%load", .atom "env", .atom key]], q, q, q]

private def checkInline (scale : String) (call : S) : Bool :=
  let load := S.list [.atom "%load", .atom "env", .atom "1"]
  scaledInline scale load call

#guard checkInline "2.0" (inlineProbe "1")
#guard !(checkInline "3.0" (inlineProbe "1"))
#guard !(checkInline "2.0" (inlineProbe "0"))
#guard !(checkInline "2.0" (inlineProbe "1" "other"))
#guard !(checkInline "2.0" (inlineProbe "1" "o" "2"))

/-- The arithmetic kernel ends at the argument to the dynamically resolved
    math.floor. Follow the entry call, both lookups and the printed result. -/
private def luaProduct (r : S) : Option String := do
  let binds := entryBinds r
  let [(callee, argv)] := binds.filterMap (fun (_, e, _) => match e with
    | .list [.atom "all-of", .list [.atom "call-desc", .atom f, .list [.atom "quote", .list []], .atom args, _]] => some (f, args)
    | _ => none) | none
  guard (argv == "argv" || argv == "argv%k72%")
  let [(_, .list [.atom "fn", .list [.atom env, a,b,c,d], body], _)] :=
    binds.filter (·.1 == callee) | none
  let .list [.atom "let", .list [.list [_, .list [.atom "extra-new", .atom "0",
      .list [.atom "args-list", a',b',c',d']]]], rest] := body | none
  guard ([a,b,c,d] == [a',b',c',d'])
  let .list [.atom "let", .list [.list [.atom printer, lookup]], rest] := rest | none
  let .list [.atom "let", .list [.list [.atom result, .list [.atom "all-of",
      .list [.atom "call-once", floor, frame, .list [.atom "%cons", .atom value, .list [.atom "quote", .list []]], site]]]], rest] := rest | none
  let .list [.atom "let", .list [.list [_, .list [.atom "call-once", .atom output, outer,
      .atom arg, pos]]], .list [.atom "quote", .list [.atom "results"]]] := rest | none
  let global := S.list [.atom "%load", .list [.atom "prog"], .atom "21"]
  let get := fun (base : S) (key : String) (atSite : S) =>
    S.list [.atom "index-loop", base, .list [.atom "quote", .atom key], atSite, .atom "0"]
  let .list [_,_,_,wherePrint,_] := lookup | none
  let .list [_, .list [_,_,_,whereMath,_], _, whereFloor, _] := floor | none
  guard (lookup == get global "print" wherePrint &&
    floor == get (get global "math" whereMath) "floor" whereFloor)
  guard (printer != result && printer == output && arg == result &&
    frame == .list [.atom "%cons", site, .atom env] && outer == .list [.atom "%cons", pos, .atom env])
  decimal value

def fixedPoint (r t : S) : Option String := do
  let .list [.atom "let", .list [.list [.atom g, .list [.atom "fn", .list [_, _], _]]], main] := t | none
  let .list [.atom "%f2i", .list [.atom "%fmul", .atom scale,
      .list [.atom called, .atom "0", .atom start]]] := main | none
  guard (g == called && (decimal scale).isSome)
  let factor ← decimal scale
  let x ← decimal start
  let P ← closed (gather t ({}, #[])).1 g
  let #[(_, .ite (.op "lt" [.var 0, bound]) (.call f [.op "add" [.var 0, inc], step]) (.var 1))] := P | none
  let n ← int? bound
  guard (f == g && inc == int 1 && n > 0 && n ≤ 2^53)
  let b ← fixedBody 1 step
  if let some arg := luaProduct r then
    let k := min 8 n
    return s!"def step : Fixed.Body := {b}\n" ++
      s!"def T := Fixed.loop step {n} (Fixed.productExit {factor})\ndef R : Prog := [.lit (.normal {arg})]\n" ++
      s!"def entry := Fixed.row {x}\n" ++
      "theorem optimal : Jones R T entry {} := by\n" ++
      s!"  exact Fixed.product step {n} {k} {x} (Fixed.iterateBody step {k} {x}) {factor} {arg} " ++
      "(by decide) (by decide) (by decide) (by decide +kernel) (by decide) (by decide +kernel) (by decide +kernel)\n" ++
      s!"theorem starts (M : Model) : entry.args M [] [.int 0, .normal {x}] := ⟨rfl, rfl⟩\n"
  if let some word := printedLiteral (entryBinds r) false then
    let [digits, "0"] := word.splitOn "." | none
    let z ← digits.toNat?
    guard (toString z == digits && z < 2^53)
    let printed ← decimal word
    let k := min 8 n
    return s!"def step : Fixed.Body := {b}\n" ++
      s!"def T := Fixed.loop step {n} (Fixed.scaledExit {factor})\ndef R : Prog := [.lit (.normal {printed})]\n" ++
      s!"def entry := Fixed.scaledRow {x}\n" ++
      "theorem optimal : Jones R T entry {} := by\n" ++
      s!"  exact Fixed.scaled step {n} {k} {x} (Fixed.iterateBody step {k} {x}) {factor} {printed} {z} " ++
      "(by decide) (by decide) (by decide) (by decide +kernel) (by decide) (by decide +kernel) (by decide +kernel) (by decide) (by decide)\n" ++
      s!"theorem starts (M : Model) : entry.args M [] [.int 0, .normal {x}] := ⟨rfl, rfl⟩\n"
  let y ← decimal (← foldedLiteral (scaled scale) (entryBinds r) (scaledInline scale))
  return s!"def step : Fixed.Body := {b}\n" ++
    s!"def T := Fixed.loop step {n}\ndef R : Prog := [.lit (.normal {y})]\n" ++
    s!"def entry := Fixed.row {x}\n" ++
    "theorem optimal : Jones R T entry {} := by\n" ++
    s!"  exact Fixed.folded step {n} {min 8 n} {x} {y} (by decide) (by decide) (by decide) (by decide) (by decide +kernel)\n" ++
    s!"theorem starts (M : Model) : entry.args M [] [.int 0, .normal {x}] := ⟨rfl, rfl⟩\n"

private def fixedDown (r t : S) : Option String := do
  let .list [.atom "let", .list [.list [.atom g, .list [.atom "fn", .list [_, _], _]]], main] := t | none
  let .list [.atom called, .atom start, .atom rounds] := main | none
  let n ← rounds.toNat?
  guard (g == called && toString n == rounds && n ≤ 2^53)
  let P ← closed (gather t ({}, #[])).1 g
  let #[(_, .ite (.op "lt" [.var 1, bound]) (.var 0) (.call f [step, .op "sub" [.var 1, dec]]))] := P | none
  guard (f == g && dec == int 1 && bound == int 1)
  let b ← fixedBody 0 step
  let x ← decimal start
  let y ← decimal (← printedLiteral (entryBinds r) false)
  return s!"def step : Fixed.Body := {b}\n" ++
    s!"def T := Fixed.countdown step\ndef R : Prog := [.lit (.normal {y})]\n" ++
    s!"def entry := Fixed.downRow {n} {x}\n" ++
    "theorem optimal : Jones R T entry {} := by\n" ++
    s!"  exact Fixed.foldedDown step {n} {min 8 n} {x} {y} (by decide) (by decide) (by decide) (by decide) (by decide +kernel)\n" ++
    s!"theorem starts (M : Model) : entry.args M [] [.normal {x}, .int {n}] := ⟨rfl, rfl⟩\n"

/-- Exact integer countdown with real-valued leaves. The counter starts
    at a small nonnegative integer, stops at zero, and can only decrease
    by one. Each value is exactly representable in either number format. -/
private def countdown (source : S) : Option S := do
  let .list [.atom "let", .list defs, entry@(.list [.atom first, .atom n])] := source | none
  guard ((← n.toNat?) < 2^47)
  let names ← defs.mapM fun d => do
    let .list [.atom f, _] := d | none
    guard ((number? f).isNone && !f.startsWith "%" && !["let", "fn", "if", "quote"].contains f)
    return f
  guard (names.contains first && names.eraseDups.length == names.length)
  let out ← defs.mapM fun d => do
    let .list [f, .list [.atom "fn", ps@(.list [.atom x]),
      .list [.atom "if", c@(.list [.atom "%eq", .atom y, .atom "0"]), leaf@(.atom a),
        step@(.list [.atom g, .list [.atom "%sub", .atom z, .atom "1"]])]]] := d | none
    guard ((number? x).isNone && x == y && x == z && names.contains g && !names.contains x)
    guard ((← a.toInt?).natAbs < 2^47 && a != "-0")
    return S.list [f, .list [.atom "fn", ps, .list [.atom "if", c, ← doubles leaf, step]]]
  return .list [.atom "let", .list out, entry]

/- A closed JS arithmetic twin can be read at the integer type only if
    *every* reached operand and result is an exact binary64 integer. No
    values from the residual participate in this decision. Bound analysis
    work and fall back to doubles on any unsupported operation. -/
namespace Exact
private def fits (x : Int) : Bool := x.natAbs < 2^53

private def numeral (a : String) : Option Int := do
  let x ← a.toInt?
  guard (toString x == a && fits x)
  return x

private def operation (op : String) (x y : Int) : Option Int := do
  let z ← match op with
    | "%add" => some (x + y)
    | "%sub" => some (x - y)
    | "%mul" => if (x == 0 && y < 0) || (y == 0 && x < 0) then none else some (x * y)
    | _ => none
  guard (fits z)
  return z

private abbrev Check := StateT Nat Option
private def tick : Check Unit := do
  let n ← get
  guard (n > 0)
  set (n-1)

private partial def eval (defs : Fns) (formals : List String)
    (depth : Nat) (args : List Int) (expr : S) : Check Int := do
  guard (depth < 96 && formals.length == args.length)
  let mut params := formals
  let mut values := args
  let mut current := expr
  repeat
    tick
    let value := eval defs params (depth+1) values
    match current with
    | .atom a =>
      if let some k := params.idxOf? a then
        let some n := values[k]? | failure
        return n
      let some n := numeral a | failure
      return n
    | .list [.atom "if", .list [.atom cmp, a, b], t, e] =>
      let x ← value a
      let y ← value b
      let test ← match cmp with
        | "%lt" => pure (decide (x < y))
        | "%le" => pure (decide (x ≤ y))
        | "%eq" => pure (x == y)
        | _ => failure
      current := if test then t else e
    | .list (.atom f :: xs) =>
      if let some fn := defs[f]? then
        guard (xs.length == fn.params.length)
        values ← xs.mapM value
        params := fn.params
        current := fn.body
      else
        let [a,b] := xs | failure
        let some z := operation f (← value a) (← value b) | failure
        return z
    | _ => failure
  failure

def integerTwin (source : S) : Option S := do
  let .list [.atom "let", .list bindings, .list (.atom g :: xs)] := source | none
  let valid (s : String) := !s.startsWith "%" && (number? s).isNone &&
    !["if","fn","let","quote","#t","#f"].contains s
  let mut defs : Fns := {}
  for d in bindings do
    let .list [.atom f, .list [.atom "fn", .list ps, body]] := d | none
    guard (valid f && !defs.contains f)
    let params ← ps.mapM fun | .atom x => some x | _ => none
    guard (params.eraseDups.length == params.length && params.all valid)
    defs := defs.insert f ⟨params, body⟩
  guard (defs.toList.all fun (_,fn) => !fn.params.any defs.contains)
  let main ← defs[g]?
  let args ← xs.mapM fun | .atom x => numeral x | _ => none
  let _ ← (eval defs main.params 0 args main.body).run 400000
  return source

#guard (operation "%mul" (-1) 0).isNone
#guard (operation "%add" (2^53 - 1) 1).isNone
#guard (numeral "-0").isNone
#guard (operation "%sub" 1 2) == some (-1)

private def accepts (text : String) : Bool :=
  (read text.toUTF8 >>= integerTwin).isSome

#guard accepts "(let ((f (fn (x) (%add x 1)))) (f 3))"
#guard !(accepts "(let ((f (fn (x) (%sub (%add x 1) 1)))) (f 9007199254740991))")
#guard !(accepts "(let ((f (fn (x) (%mul x 0)))) (f -1))")
#guard !(accepts "(let ((f (fn (x) (g x))) (g (fn (y) (%add y 1)))) (f 9007199254740991))")
#guard !(accepts "(let ((f (fn (x) (g x))) (g (fn (f) f))) (f 1))")
#guard !(accepts "(let ((f (fn (x) (%fadd x 1.0)))) (f 3))")
end Exact

/-- A bounded counter can control recursion at integer type even if the
    other arguments are doubles. It must never escape into the data. -/
private partial def downBody (f i : String) (arity : Nat) : S → Option S
  | .atom a => do
    guard (a != i && a != f)
    doubles (.atom a)
  | .list (.atom h :: xs) => do
    if h == f then
      let counter :: rest := xs | none
      guard (rest.length == arity && (counter == .atom i ||
        counter == .list [.atom "%sub", .atom i, .atom "1"]))
      return .list (.atom f :: counter :: (← rest.mapM (downBody f i arity)))
    let op ← if h == "if" then some h else floatOp h
    return .list (.atom op :: (← xs.mapM (downBody f i arity)))
  | _ => none

private def mixedCounter (source : S) : Option S := do
  let .list [.atom "let", .list [.list [.atom f, .list [.atom "fn", ps@(.list (.atom i :: params)),
      .list [.atom "if", test@(.list [.atom cmp, .atom x, .atom bound]), yes, no]]]],
      .list (.atom g :: start@(.atom n) :: args)] := source | none
  let first ← n.toNat?
  let valid (a : String) := (number? a).isNone && !a.startsWith "%" &&
    !["if","let","fn","quote","#t","#f"].contains a
  let names ← params.mapM fun | .atom a => some a | _ => none
  guard (f == g && i == x && first < 2^47 && toString first == n &&
    (f :: i :: names).eraseDups.length == names.length+2 && (f :: i :: names).all valid &&
    args.length == names.length && !names.isEmpty)
  guard (args.all fun | .atom a => a.toInt?.isSome && a != "-0" | _ => false)
  let independent (e : S) := !(words e).contains i && !(words e).contains f
  let (a,b) ← match cmp with
    | "%eq" => do
      guard (bound == "0" && independent yes)
      pure (← doubles yes, ← downBody f i names.length no)
    | "%le" => do
      let .list (.atom again :: step@(.list [.atom "%add", .atom inc, .atom "1"]) :: next) := yes | none
      let last ← bound.toNat?
      guard (last + 1 < 2^47 && toString last == bound && f == again && inc == i &&
        next.length == names.length && (no :: next).all independent)
      pure (S.list (.atom f :: step :: (← next.mapM doubles)), ← doubles no)
    | _ => none
  let fn := S.list [.atom "fn", ps, .list [.atom "if", test, a, b]]
  return .list [.atom "let", .list [.list [.atom f, fn]], .list (.atom f :: start :: (← args.mapM doubles))]

private def counterOK (text : String) : Bool :=
  (read text.toUTF8 >>= mixedCounter).isSome

#guard counterOK "(let ((f (fn (n x) (if (%eq n 0) x (f (%sub n 1) x))))) (f 4 0))"
#guard !(counterOK "(let ((f (fn (n x) (if (%eq n 0) x (f (%sub n 2) x))))) (f 4 0))")
#guard !(counterOK "(let ((f (fn (n x) (if (%eq n 0) n (f (%sub n 1) x))))) (f 4 0))")
#guard !(counterOK "(let ((f (fn (n x) (if (%le n 8) (f (%add n 1) n) x)))) (f 4 0))")

private def countdownProbe (n next step leaf : String) : Bool :=
  let src := s!"(let ((f (fn (x) (if (%eq x 0) {leaf} ({next} (%sub x {step})))))) (f {n}))"
  (read src.toUTF8 >>= countdown).isSome

#guard countdownProbe "42" "f" "1" "0"
#guard !(countdownProbe "-1" "f" "1" "0")
#guard !(countdownProbe "140737488355328" "f" "1" "0")
#guard !(countdownProbe "42" "other" "1" "0")
#guard !(countdownProbe "42" "f" "2" "0")
#guard !(countdownProbe "42" "f" "1" "x")

/-- A bounded decrement and its integer leaves are exact in binary64.
    Retain the integer twin only when the printed kernel implements the
    whole rotation. Lean checks every edge, base case and cost. -/
private def rotated (r source : S) (rf : Fns) : Option String := do
  guard (countdown source).isSome
  let .list [_, _, .list [.atom g, .atom input]] := source | none
  let n ← input.toNat?
  guard (n > 0 && input == toString n)
  let .list [.atom f, .atom arg] ← printedArgument (entryBinds r) true | none
  guard (arg == input && rf[f]?.map (·.params.length) == some 1)
  let P ← closed (gather source ({}, #[])).1 g
  let R ← closed rf f
  let #[(_,root)] := R | none
  let mut body := root
  let mut rows := #[]
  let mut steps := #[]
  for i in [:P.size] do
    let j := (i + 1) % P.size
    let k := (j + 1) % P.size
    let .ite _ a (.call next _) := P[i]!.2 | none
    let .ite _ b _ := P[j]!.2 | none
    guard (next == P[j]!.1)
    let .lete d (.ite test value tail) := body | none
    guard (d == .op "sub" [.var 0, int 1] && test == .op "eq" [.var 0, int 0] && value == b)
    rows := rows.push s!"({i}, {body.text (index R)})"
    let edge := if j == 0 then "Or.inr ⟨rfl,rfl⟩" else "Or.inl rfl"
    steps := steps.push (s!"  · exact ⟨{j}, ({← int? a}), ({← int? b}), {k}, phases[{j}].2, " ++
      s!"rfl, rfl, by simp [phases], {edge}⟩\n")
    body := tail
  guard (body == .call f [.var 0])
  let cases := " | ".intercalate (List.replicate P.size "⟨rfl, rfl⟩")
  return prog "T" P (·.text (index P)) ++ prog "R" R (·.text (index R)) ++
    s!"def phases : List (Nat × E) := [{",\n  ".intercalate rows.toList}]\n" ++
    "theorem valid : Cycle.Valid T R[0] phases := by\n  intro i e h\n" ++
    "  simp only [phases, List.mem_cons, List.not_mem_nil, or_false, Prod.mk.injEq] at h\n" ++
    s!"  rcases h with {cases}\n" ++ String.join steps.toList ++
    s!"def entry := Cycle.entry {n}\n" ++
    "theorem optimal : Jones R T entry {} := by\n" ++
    s!"  exact Cycle.rotated valid (by simp [phases, R]) {n} (by decide) (by decide)\n" ++
    s!"theorem starts (M : Model) : entry.args M [.int {n}] [.int {n}] := ⟨rfl, rfl⟩\n"

/-- Keep conversions and floating operations in the term. Only the literal
    representation changes, and only for exact nonnegative binary64 integers. -/
private def wholeLiteral (s : String) : Option String := do
  let [digits,"0"] := s.splitOn "." | none
  let n ← digits.toNat?
  guard (digits == toString n && n < 2^53)
  return s!"(.whole {n})"

#guard (wholeLiteral "0.0").isSome
#guard (wholeLiteral "-0.0").isNone
#guard (wholeLiteral "1.5").isNone
#guard (wholeLiteral "9007199254740993.0").isNone

private partial def exactTerm : T → Option T
  | .real s => return .lit (← wholeLiteral s)
  | .var i => some (.var i)
  | .lit v => some (.lit v)
  | .op o xs => return .op o (← xs.mapM exactTerm)
  | .ite c a b => return .ite (← exactTerm c) (← exactTerm a) (← exactTerm b)
  | .lete a b => return .lete (← exactTerm a) (← exactTerm b)
  | .call f xs => return .call f (← xs.mapM exactTerm)
  | _ => none

/-- For small closed integer calls, ask the kernel to reduce both actual
    programs. Bound proof search to linear recursion with acyclic helpers.
    The structural heuristics grant no equality or cost assumptions. -/
private def closedCall (r source : S) (rf : Fns) (P : Array (String × T)) (js : Bool) : Option String := do
  let .list [.atom "let", _, .list [.atom g, .atom input]] := source | none
  let n ← input.toNat?
  guard (n ≤ 64 && input == toString n && P.size ≤ 4 && P[0]?.map (·.1) == some g)
  let .list [.atom f, .atom arg] ← printedArgument (entryBinds r) (!js) | none
  let t := if js then s!"(.whole {n})" else s!"(.int {n})"
  let x ← if arg == input then some s!"(.int {n})"
    else if js && arg == input ++ ".0" then wholeLiteral arg else none
  guard (rf[f]?.map (·.params.length) == some 1)
  guard (((gather source ({}, #[])).1[g]?.map (·.params.length)) == some 1)
  let R ← closed rf f
  guard (R.size == 1)
  for code in [P,R] do
    let (root, body) ← code[0]?
    guard ((body.calls.filter (·.1 == root)).length == 1)
    for (name, t) in code do
      guard (t.calls.length ≤ 4 && (name == root || !recurs code name))
  let convert := fun (code : Array (String × T)) =>
    code.mapM fun (name,body) => do return (name, ← exactTerm body)
  let R ← convert R
  let P ← convert P
  let fuel := n + P.size + R.size + 1
  return prog "T" P (·.text (index P)) ++ prog "R" R (·.text (index R)) ++
    "set_option maxRecDepth 8192\nset_option maxHeartbeats 1000000\n" ++
    s!"def entry := Closed.entry {x} {t}\n" ++
    "theorem optimal : Jones R T entry {} := by\n" ++
    s!"  exact Closed.checked R T {x} {t} {fuel} (by intros; rfl) (by intros; rfl) (by decide +kernel) (by decide +kernel)\n" ++
    s!"theorem starts (M : Model) : entry.args M [{x}] [{t}] := ⟨rfl, rfl⟩\n"

/-- Reconstruct a direct fold only as an intermediate witness. The
    theorem concludes on the actual two tail-recursive bodies. -/
private def joinedFold (R P : Array (String × T)) (f g : String) (args bs : List S) : Option String := do
  let #[(outer, .ite test start@(.call inner [first, .var 0, seed]) (.var 1)),
        (row, .ite cond step@(.lete update (.call loop [inc, .var 2, .var 0]))
          (.call ret [bump, .var 2]))] := R | none
  let .lit init := first | none
  guard (outer == f && ret == outer && inner == row && loop == row &&
    inc == .op "add" [.var 1, int 1] && bump == inc && args.length == 2)
  let D := #[(outer, T.ite test (.call outer [.op "add" [.var 0, int 1], start]) (.var 1)),
             (row, .ite cond step (.var 2))]
  let base ← inStep D P f g args bs "directOptimal"
  let showTerm := fun (t : T) => t.text (index R)
  return base ++ prog "actual" R showTerm ++
    s!"def fold : Join.Fold := ⟨{showTerm test}, {showTerm cond}, {init}, {showTerm seed}, {showTerm update}⟩\n" ++
    "theorem optimal : Jones actual T rows[0] {} := by\n" ++
    "  have localSteps : Join.LocalSteps fold := by\n" ++
    "    constructor <;> intro M C D env h <;> simp [fold, ev, evs]\n" ++
    "  exact Join.transfer localSteps directOptimal rfl (by simp [rows]; grind)\n"

/-- When the terminal arm prints the answer, its arithmetic kernel ends
    at the printer argument. Keep the test and the entire recursive arm.
    Require an executed entry call and the same printer as direct output. -/
private def tailOutput (r : S) (rf : Fns) (P : Array (String × T))
    (g : String) (bs : List S) : Option String := do
  let binds := entryBinds r
  for (_,call,_) in binds do
    let .list (.atom f :: args) := call | continue
    let some fn := rf[f]? | continue
    let [(_, .list [.atom "fn", .list ps, body], _)] := binds.filter (·.1 == f) | continue
    if body != fn.body || ps != fn.params.map S.atom then continue
    if args.isEmpty || args.length != fn.params.length || !(args.all fun
      | .atom a => (number? a).isSome | _ => false) then continue
    let .list [.atom "if", c, step, .list [.atom "let", .list [.list [_, out]], .atom "0"]] := fn.body | continue
    let .list (.atom printer :: _) := out | continue
    if !["int-tell", "num-tell"].contains printer || fn.params.contains printer then continue
    let some value := printedArgument (("", out, .atom "0") :: binds) (printer == "int-tell") | continue
    let .atom name := value | continue
    if !fn.params.contains name || fn.params.eraseDups.length != fn.params.length then continue
    let kernel := {fn with body := .list [.atom "if", c, step, value]}
    let some R := closed (rf.insert f kernel) f | continue
    if let some cert := joinedFold R P f g args bs then return cert
    if R.size != 1 || R[0]!.2.calls.length != 1 then continue
    if let some cert := inStep R P f g args bs then return cert
  none

-- Prefer the ordinary double reader for numeric output. An integer
-- representation must be justified independently from the source.
private def jsTwin (r source : S) : Option S := do
  if let some t := countdown source then return t
  if let some t := mixedCounter source then return t
  let binds := entryBinds r
  if (printedArgument binds false).isNone && (printedLiteral binds true).isNone then
    if let some t := Exact.integerTwin source then return t
  doubles source

def main (args : List String) : IO UInt32 := do
  let (residual :: twin :: over) := args | IO.eprintln "usage: Cert RESIDUAL TWIN [doubles]"; return 1
  let some r := read (← IO.FS.readBinFile residual) | IO.eprintln "invalid residual"; return 2
  let some source := read (← IO.FS.readBinFile twin) | IO.eprintln "invalid twin"; return 2
  let some t := (if over == ["doubles"] then jsTwin r else some) source
    | IO.println "the program does with its numbers what doubles do not have"; return 2
  let tf := (gather t ({}, #[])).1
  let .list [_, defs, tmain] := t | IO.eprintln "the program is no let"; return 1
  let some (g, bs) := (gather tmain ({}, #[])).2.find? (fun c => tf.contains c.1) | IO.eprintln "the program calls nothing of its own"; return 1
  let some P := closed tf g | IO.eprintln "the program is not typed: it uses what no E has"; return 1
  let (rf, rcalls) := gather r ({}, #[])
  let mut tried : Std.HashSet String := {}
  for (f, as) in rcalls do
    let (f, as) := through rf f as
    -- the program's call hands over numbers and inputs, not what a function computes for itself
    if !rf.contains f || tried.contains f then continue
    if as.all (fun | .atom a => (number? a).isNone && a != "x" | _ => true) then continue
    let some R := closed rf f | tried := tried.insert f; continue
    -- a call the function makes itself is not the program's call of it
    if R.any fun (g, _) => (gather rf[g]!.body ({}, #[])).2.any fun c => c.1 == f && c.2 == as then continue
    if let some cert := counted R P as bs <|> inStep R P f g as bs then
      IO.print (preamble s!"{residual} against {twin}" ++ cert ++ "#print axioms optimal\n#print axioms starts\n")
      return 0
  if let some cert := progression r source <|> fixedPoint r source <|> fixedDown r source <|> rotated r source rf <|>
      tailOutput r rf P g bs <|>
      (if over.isEmpty then closedCall r source rf P false
       else if over == ["doubles"] then do
         let .list [.atom "let", _, .list [.atom g, _]] := source | none
         let full ← doubles source
         closedCall r source rf (← closed (gather full ({}, #[])).1 g) true
       else none) then
    IO.print (preamble s!"{residual} against {twin}" ++ cert ++ "#print axioms optimal\n#print axioms starts\n")
    return 0
  IO.println (whyNot rf defs)
  return 2
