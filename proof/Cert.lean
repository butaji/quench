import Std.Data.HashMap
import Std.Data.HashSet
/-!
Writes the certificate of one program: `lean --run proof/Cert.lean RESIDUAL TWIN` reads what `mix` left of the
program and the typed program it was made from, finds the function that does the program's work, and prints a
Lean file that states and proves `Jones` about the two. Nothing here is trusted: a wrong guess is a proof
that Lean refuses. What is trusted is `term`, which reads QC into `E`, and the semantics in `Jones.lean`.
When no function of the residual is the program's, it says what stands in the way and exits with 2.
-/
inductive S | atom (s : String) | list (xs : List S) deriving Inhabited, BEq

partial def S.show : S → String
  | .atom s => s
  | .list xs => "(" ++ " ".intercalate (xs.map S.show) ++ ")"

/-- Reads the first term. Texts keep their quotes. -/
def read (bytes : ByteArray) : S := Id.run do
  let mut open_ : Array (Array S) := #[#[]]
  let mut i := 0
  while i < bytes.size do
    let c := bytes[i]!
    if c == 40 then open_ := open_.push #[]; i := i + 1
    else if c == 41 then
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
        i := i + 1
      else while i < bytes.size && bytes[i]! > 32 && bytes[i]! != 40 && bytes[i]! != 41 do i := i + 1
      let atom := S.atom (String.fromUTF8! (bytes.extract start i))
      open_ := open_.modify (open_.size - 1) (·.push atom)
  return open_[0]![0]!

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
  | .list [.atom "gc-point"] => pure .poll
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

structure Match where
  rows : Array (String × String) := #[]
  slot : Option (Nat × Int) := none

/-- Do the two bodies do the same, with the residual's answer handed back or left in a slot? `rs` and `ts` are
    the arguments that change from call to call. -/
partial def same (rs ts : List Nat) (R P : Array (String × T)) (r t : T) : StateT Match Option Unit := do
  let one (f g : String) : StateT Match Option Unit := do
    unless (← get).rows.contains (f, g) do
      modify fun m => { m with rows := m.rows.push (f, g) }
      let some a := R.toList.lookup f | failure
      let some b := P.toList.lookup g | failure
      if R.size == 1 && P.size == 1 then return
      same rs ts R P a b
  match r, t with
  | .op o as, .op p bs => if o == p && as.length == bs.length then (as.zip bs).forM fun (a, b) => same rs ts R P a b else failure
  | .ite c a b, .ite c' a' b' => same rs ts R P c c'; same rs ts R P a a'; same rs ts R P b b'
  | .call f as, .call g bs => do
    one f g
    -- by now both sides name parameters alike; what only one side carries was put in place already
    let as := rs.filterMap (as[·]?); let bs := ts.filterMap (bs[·]?)
    if as.length == bs.length then (as.zip bs).forM fun (a, b) => same rs ts R P a b else failure
  | .lete (.store (.var c) i v) (.lit "(.int 0)"), t => do
    if ((← get).slot.getD (c, i)) != (c, i) then failure
    modify fun m => { m with slot := some (c, i) }
    same rs ts R P v t
  | r, t => if r == t then pure () else failure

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

/-- Rule 2: is `f` a loop in pieces? -/
def counted (R P : Array (String × T)) (as bs : List S) : Option String := do
  let #[(f, whole), (piece, part)] := R | none
  let .lete (.op "eq" [.op "and" [.op "sub" [.lit n, .var 0], _], _]) _ := whole | none
  let .lete b (.ite (.op "eq" [.var 1, .var 2]) _ _) := part | none
  let #[(_, loop)] := P | none
  let [.atom i, _] := as | none
  let i ← i.toInt?
  let lits := bs.map fun | .atom a => a.toInt? | _ => none
  -- the parameter that counts, and the one the loop carries
  let moving := (List.range bs.length).filter fun k => !kept P k
  let steps (k : Nat) := (loop.over ((List.range 9).map T.var)).calls.all fun c => c.2[k]? == some (.op "add" [.var k, int 1])
  let count ← moving.find? steps
  let [carried] := moving.filter (· != count) | none
  let first ← (lits[count]?).join
  let off := first - i
  let arg (k : Nat) := if k == count then (if off == 0 then ".int i" else s!".int (i + {if off < 0 then s!"({off})" else s!"{off}"})")
    else if k == carried then "s" else ((bs[k]?).map given).getD "s"
  let args := ", ".intercalate ((List.range bs.length).map arg)
  let n := (n.drop 6).dropEnd 1
  some <| s!"/-- One pass; parameters: the pass, the last pass of the piece, what the loop carries. -/\ndef body : E := {b.text (index R)}\n" ++
    s!"def R : Prog := [pieces 0 1 {n}, piece 1 body]\n-- 0 is {f}, 1 is {piece}\n" ++
    s!"-- the same terms as mix left them:\nexample : R = [\n  {whole.text (index R)},\n  {part.text (index R)}] := rfl\n" ++
    prog "T" P (·.text (index P)) ++
    s!"def at_ (i : Int) (s : Val) : List Val := [{args}]\n" ++
    s!"def row : Row := \{ f := 0, g := 0, args := loopArgs {i} {n} at_ }\n" ++
    s!"theorem optimal : Jones R T row \{ once := 4, per := 8, every := 16384 } := by by_counting T body at_\n" ++
    s!"theorem starts (M : Model) (x : Val) : row.args [{", ".intercalate (as.map given)}] [{", ".intercalate (bs.map given)}] :=\n  ⟨{i}, _, by decide, by decide, rfl, rfl⟩\n"

/-- Rule 1: do `f` and `g` go in step? -/
def inStep (R P : Array (String × T)) (f g : String) (as bs : List S) : Option String := do
  let rs := (List.range as.length).filter fun k => !kept R k
  let ts := (List.range bs.length).filter fun k => !kept P k
  guard (rs.length == ts.length)
  let pairs := rs.zip ts
  -- both sides over the residual's parameters; what the program keeps is the number it was given
  let fixed ← (List.range bs.length).mapM fun (k : Nat) => match (pairs.find? (·.2 == k)) with
    | some (r, _) => some (T.var r)
    | none => match bs[k]? with | some (.atom a) => number? a | _ => none
  let vars := (List.range 9).map T.var
  let R' := R.map fun (f, t) => (f, t.over vars)
  let P' := P.map fun (g, t) => (g, t.over (if P.size == 1 then fixed else vars))
  let (_, m) ← (do
    modify fun (m : Match) => { m with rows := #[(f, g)] }
    same rs ts R' P' R'[0]!.2 P'[0]!.2 : StateT Match Option Unit).run {}
  let spare := (List.range as.length).filter fun k => !rs.contains k
  guard (spare.all fun k => (m.slot.map (·.1)) == some k)
  let nameR (k : Nat) := if spare.contains k then ".ref l" else s!"a{k}"
  let row (f g : String) := 
    let nf := as.length; let ng := bs.length
    let ras := (List.range nf).map nameR
    let tas := (List.range ng).map fun k => match pairs.find? (·.2 == k) with
      | some (r, _) => s!"a{r}" | none => ((bs[k]?).map given).getD "x"
    let ex := (List.range nf).map fun k => if spare.contains k then "l" else s!"a{k}"
    let ans := match m.slot with
      | some (k, i) => s!", ans := fun as v h _ h' => ∃ l, as[{k}]? = some (.ref l) ∧ h' = h.put l {i} v, once := 1"
      | none => ""
    s!"\{ f := {index R f}, g := {index P g}, args := fun as bs => ∃ {" ".intercalate ex}, as = [{", ".intercalate ras}] ∧ bs = [{", ".intercalate tas}]{ans} }"
  -- a function called with other arities than the first one is left to a later rule
  guard (R.size == 1 || R.all fun (_, t) => t.calls.all fun c => c.2.length == as.length)
  let rows := m.rows.toList.map fun (f, g) => row f g
  let given' (k : Nat) (a : S) := if spare.contains k then "(.ref l)" else given a
  let once := if m.slot.isSome then "{ once := 1 }" else "{}"
  some <| prog "R" R (·.text (index R)) ++ prog "T" P (·.text (index P)) ++
    s!"def rows : List Row := [\n  {",\n  ".intercalate rows}]\n" ++
    s!"theorem optimal : Jones R T rows[0] {once} := by by_steps rows R T\n" ++
    s!"theorem starts (M : Model) (x : Val) (l : Nat) : rows[0].args [{", ".intercalate (as.zipIdx.map fun (a, k) => given' k a)}] [{", ".intercalate (bs.map given)}] := by\n  simp [rows]\n"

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

def main (args : List String) : IO UInt32 := do
  let [residual, twin] := args | IO.eprintln "usage: Cert RESIDUAL TWIN"; return 1
  let r := read (← IO.FS.readBinFile residual)
  let t := read (← IO.FS.readBinFile twin)
  let tf := (gather t ({}, #[])).1
  let .list [_, defs, tmain] := t | IO.eprintln "the program is no let"; return 1
  let some (g, bs) := (gather tmain ({}, #[])).2.find? (fun c => tf.contains c.1) | IO.eprintln "the program calls nothing of its own"; return 1
  let some P := closed tf g | IO.eprintln "the program is not typed: it uses what no E has"; return 1
  let (rf, rcalls) := gather r ({}, #[])
  let mut tried : Std.HashSet String := {}
  for (f, as) in rcalls do
    -- the program's call hands over numbers and inputs, not what a function computes for itself
    if !rf.contains f || tried.contains f then continue
    if as.all (fun | .atom a => (number? a).isNone && a != "x" | _ => true) then continue
    let some R := closed rf f | tried := tried.insert f; continue
    -- a call the function makes itself is not the program's call of it
    if R.any fun (g, _) => (gather rf[g]!.body ({}, #[])).2.any fun c => c.1 == f && c.2 == as then continue
    if let some cert := counted R P as bs <|> inStep R P f g as bs then
      IO.print (preamble s!"{residual} against {twin}" ++ cert ++ "#print axioms optimal\n")
      return 0
  IO.println (whyNot rf defs)
  return 2
