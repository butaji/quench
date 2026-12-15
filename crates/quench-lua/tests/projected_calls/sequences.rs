use super::{Effect, effects, project};

fn backing(source: &str) -> Option<(u32, u32)> {
    let bodies = project(source);
    let mut slots = bodies.iter().flatten().flat_map(|body| {
        effects(body).filter_map(|effect| match effect {
            Effect::LocalBytes { bytes, .. } => Some((body.source, bytes)),
            _ => None,
        })
    });
    let slot = slots.next();
    assert!(slots.next().is_none());
    slot
}

#[test]
fn dense_keys_include_the_last_slot_and_exclude_zero() {
    for (key, expected) in [(0, false), (1, true), (17, true), (18, false)] {
        let source = format!("local a={{}} for i=1,17 do a[i]=true end return a[{key}]");
        let bodies = project(&source);
        let read = bodies.iter().flatten().flat_map(effects).find_map(|effect| match effect {
            Effect::Element { bounded, write: None, .. } => Some(bounded),
            _ => None,
        });
        assert_eq!(read, Some(expected), "key {key}");
    }
}

#[test]
fn uniform_sequences_use_one_bit_per_element() {
    for initial in [true, false] {
        let source = format!(
            "local a={{}} for i=1,17 do a[i]={initial} end
             local n=0 for j=1,17 do if a[j] then n=n+1 end a[j]={} end return n",
            !initial
        );
        assert_eq!(backing(&source), Some((0, 3)));
    }
}

#[test]
fn only_the_terminal_consumer_owns_the_sequence() {
    let source = "local function count(a,n)
                    local hits=0
                    for j=1,n do if a[j] then hits=hits+1 end a[j]=false end
                    return hits
                  end
                  local function run()
                    local a={} for i=1,5000 do a[i]=true end
                    return count(a,5000)
                  end
                  return run()";
    // The closed call and its backing both disappear. Keep an observable
    // use to check the placement when the consumer must remain.
    assert_eq!(backing(source), None);
    let observed = source.replace("return hits", "print('counted') return hits");
    let source = observed.as_str();
    let (owner, size) = backing(source).unwrap();
    assert_ne!(owner, 0);
    assert_eq!(size, 625);
    for replacement in [
        "a[3]=false return count(a,5000)",
        "local n=count(a,5000) return n+count(a,5000)",
        "return a",
    ] {
        assert_eq!(
            backing(&source.replace("return count(a,5000)", replacement)),
            None
        );
    }
}

#[test]
fn observable_values_holes_and_aliases_keep_the_table() {
    for observer in [
        "return a",
        "a[2]=nil",
        "a[3]=0",
        "local b=a[4] if b then return b end",
        "if a[0] then return 1 end",
        "if a[18] then return 1 end",
        "local f=function() return a end return f",
    ] {
        let source = format!(
            "local a={{}} for i=1,17 do a[i]=true end
             local n=0 for j=1,17 do if a[j] then n=n+1 end end {observer}"
        );
        assert_eq!(backing(&source), None, "{observer}");
    }
}

const COUNT_SEQUENCE: &str = "local function count(a,n)
                    local hits=0
                    for i=1,n,2 do a[i]=false end
                    for i=1,n do if a[i] then hits=hits+1 end end
                    return hits
                  end
                  local function run()
                    local a={} for i=1,117 do a[i]=true end
                    return count(a,117)
                  end
                  if run() ~= 58 then error('wrong count') end
                  print('ok')";

#[test]
fn closed_sequence_results_decide_only_proven_edges() {
    let source = COUNT_SEQUENCE;
    for (input, abrupt) in [
        (source.to_owned(), false),
        (source.replace("58", "59"), true),
    ] {
        let bodies = project(&input);
        assert_eq!(
            bodies
                .iter()
                .flatten()
                .flat_map(effects)
                .any(|e| matches!(e, Effect::Abrupt)),
            abrupt
        );
        assert!(
            bodies
                .iter()
                .flatten()
                .flat_map(effects)
                .any(|e| matches!(e, Effect::Constant(n) if n.as_int()==Some(58)))
        );
    }
}

#[test]
fn observable_output_prevents_constant_replacement() {
    let dynamic = COUNT_SEQUENCE.replace("local hits=0", "local hits=0 print('observe')");
    let bodies = project(&dynamic);
    assert!(
        bodies
            .iter()
            .flatten()
            .flat_map(effects)
            .any(|e| matches!(e, Effect::Line))
    );
    assert!(
        !bodies
            .iter()
            .flatten()
            .flat_map(effects)
            .any(|e| matches!(e, Effect::Constant(n) if n.as_int()==Some(58)))
    );
}

const RECURSIVE_TABLE: &str = "
local s={}
function s:walk(i)
    if not self.a[i] then return false end
    self.a[i]=false
    if i==4 then return true end
    return self:walk(i+1)
end
function s:run()
    self.a={true,true,true,true}
    return self:walk(1)
end
if not s:run() then error('bad') end
print('ok')";

#[test]
fn recursive_updates_require_private_fields_and_private_calls() {
    for (observer, folded) in [
        ("", true),
        ("return s.a[1]", false),
        (
            "local function read(t) return t.a end return read(s)",
            false,
        ),
        ("return s:walk(1)", false),
        ("return s[arg[1]]", false),
    ] {
        let bodies = project(&format!("{RECURSIVE_TABLE}\n{observer}"));
        let root = bodies[0].as_ref().unwrap();
        let simplified = effects(root)
            .any(|row| matches!(row, Effect::Constant(n) if n.to_bits()==quench_runtime::Value::TRUE.to_bits()));
        assert_eq!(simplified, folded, "{observer}");
    }
}

#[test]
fn recursive_reads_observe_prior_writes_and_initial_contents() {
    for (source, abrupt) in [
        (RECURSIVE_TABLE.to_owned(), false),
        (
            RECURSIVE_TABLE.replace("true,true,true,true", "true,true,false,true"),
            true,
        ),
        (
            RECURSIVE_TABLE.replace("return self:walk(i+1)", "return self:walk(i)"),
            true,
        ),
    ] {
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert_eq!(
            effects(root).any(|row| matches!(row, Effect::Abrupt)),
            abrupt,
            "{source}"
        );
    }
}

#[test]
fn private_counter_updates_do_not_widen_after_repeated_calls() {
    let program = "
        local s={}
        function s:count(n)
            self.total=self.total+1
            if n~=0 then
                for i=n,1,-1 do self:count(n-1) end
            end
        end
        function s:run()
            self.total=0
            self:count(4)
            return self.total
        end
        if s:run() ~= 65 then error('bad') end";
    let base = program.replace("count(4)", "count(0)").replace("65", "1");
    let bodies = project(&base);
    let root = bodies[0].as_ref().unwrap();
    assert!(effects(root).any(|row| matches!(row, Effect::Constant(n) if n.as_int()==Some(1))));
    for (observer, folded) in [("", true), ("return s.total", false)] {
        let bodies = project(&format!("{program}\n{observer}"));
        let root = bodies[0].as_ref().unwrap();
        assert_eq!(
            effects(root).any(|row| matches!(row, Effect::Constant(n) if n.as_int()==Some(65))),
            folded
        );
        if folded {
            assert!(!effects(root).any(|row| matches!(row, Effect::Abrupt)));
        }
    }
}

const CHAIN: &str = "local s={}
local function pair(k) return {key=k,next=nil} end
function s:run()
 self.stack={}
 for i=1,4 do
   local node=pair(i)
   node.next=self.stack[1]
   self.stack[1]=node
 end
 local n=0
 for i=4,1,-1 do
   local node=self.stack[1]
   assert(node,'empty')
   self.stack[1]=node.next
   node.next=nil
   n=n*10+node.key
 end
 if self.stack[1] then return 0 end
 return n
end
if s:run()~=4321 then error('bad') end
print('ok')
";

#[test]
fn repeated_literal_allocations_keep_distinct_links_and_nil() {
    let bodies = project(CHAIN);
    let root = bodies[0].as_ref().unwrap();
    assert!(effects(root).any(|row| matches!(row, Effect::Constant(n) if n.as_int()==Some(4321))));
    assert!(!effects(root).any(|row| matches!(row, Effect::Abrupt)));
    assert_eq!(bodies.iter().flatten().count(), 1);
}

#[test]
fn an_exception_or_external_store_prevents_eliding_private_calls() {
    for replacement in ["assert(nil,'empty')", "_G.last=node", "print('observe')"] {
        let input = CHAIN.replace("assert(node,'empty')", replacement);
        let bodies = project(&input);
        let root = bodies[0].as_ref().unwrap();
        assert!(
            !effects(root).any(|row| matches!(row, Effect::Constant(n) if n.as_int()==Some(4321))),
            "{input}"
        );
    }
}

#[test]
fn sparse_stacks_have_no_value_in_the_skipped_slot() {
    let input = CHAIN
        .replace("stack[1]", "stack[3]")
        .replace("local n=0", "if self.stack[2] then return 0 end local n=0");
    let bodies = project(&input);
    let root = bodies[0].as_ref().unwrap();
    assert!(effects(root).any(|row| matches!(row, Effect::Constant(n) if n.as_int()==Some(4321))));
}

const DELEGATED: &str = "local T={tag='node'}
function T.new(x)
    local node={key=x, next=nil}
    return setmetatable(node, {__index=T})
end
function T:size()
    if self.next then return 1+self.next:size() end
    return 1
end
local s={}
function s:chain(n)
    if n==0 then return nil end
    local head=T.new(n)
    head.next=self:chain(n-1)
    return head
end
function s:pick(a,b) return b end
function s:run()
    local x=self:pick(self:chain(2),self:chain(4))
    return x:size()
end
if s:run()~=4 then error('bad') end
";

#[test]
fn packed_calls_preserve_argument_order_and_delegated_tail_returns() {
    for (pick, expected) in [("b", 4), ("a", 2)] {
        let source = DELEGATED.replace("return b end", &format!("return {pick} end"));
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert!(
            effects(root)
                .any(|row| matches!(row, Effect::Constant(n) if n.as_int() == Some(expected)))
        );
        assert_eq!(
            effects(root).any(|row| matches!(row, Effect::Abrupt)),
            expected != 4
        );
    }
}

#[test]
fn inherited_data_and_method_removal_invalidate_the_closed_result() {
    for change in ["T.next=true", "T.size=nil"] {
        let source = DELEGATED.replace("local s={}", &format!("{change} local s={{}}"));
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert!(!effects(root).any(|row| matches!(row, Effect::Constant(_))));
    }
}

const RECORDS: &str = "local s={}
local abs=math.abs
function s:run()
    local a={}
    for i=1,4 do a[i]={x=i,y=i,z=i,w=i} end
    local total=0
    for i=1,#a do
        local b=a[i]
        b.x=abs(0-b.y)
        total=total+((b.x*3)&7)%5
    end
    return total
end
if s:run()~=9 then error('bad') end
";

#[test]
fn private_record_arrays_have_a_border_only_when_dense() {
    for (source, dense) in [
        (RECORDS.to_owned(), true),
        (RECORDS.replace("a[i]={", "a[i+1]={"), false),
        (RECORDS.replace("local total", "a[2]=nil local total"), false),
    ] {
        let bodies = project(&source);
        let entry = bodies[0].as_ref().unwrap();
        assert_eq!(
            effects(entry).any(|row| matches!(row, Effect::Constant(v) if v.as_int()==Some(9))),
            dense
        );
    }
}

#[test]
fn fresh_tables_keep_named_fields_and_numeric_keys_distinct() {
    let mixed = RECORDS.replace("local a={}", "local a={n=12}")
        .replace("return total", "return total+a.n")
        .replace("~=9", "~=21");
    for (source, private) in [
        (mixed.clone(), true),
        (mixed.replace("local total", "_G.saved=a local total"), false),
        (mixed.replace("local total", "a[2]=nil local total"), false),
    ] {
        let bodies = project(&source);
        let entry = bodies[0].as_ref().unwrap();
        assert_eq!(
            effects(entry).any(|row| matches!(row, Effect::Constant(v) if v.as_int()==Some(21))),
            private
        );
    }
}

#[test]
fn scalar_loops_require_known_inputs_and_representable_intermediates() {
    let body = "local function fold(n)
        local i, sum = 0, 0
        while i < n do
            local x = (i * 2.0) / n
            if x*x > 1.0 then sum = (sum << 1) + 1 end
            if i == 2 then sum = sum + 3 end
            i = i + 1
        end
        return sum
    end";
    for arg in ["6", "arg[1]", "70"] {
        let bodies = project(&format!("{body} local v=fold({arg}) return v"));
        let entry = bodies[0].as_ref().unwrap();
        if arg == "6" {
            assert!(effects(entry).any(|e| matches!(e, Effect::Constant(v) if v.as_int()==Some(15))));
        } else {
            assert!(effects(entry).any(|e| matches!(e, Effect::Direct(_))));
        }
    }
}

#[test]
fn table_tail_uses_the_producers_result_count() {
    for (tail, writes, unknown) in [
        ("return", false, false),
        ("return nil", true, false),
        ("return 7", true, false),
        ("return 7,nil", true, true),
        ("if arg[1] then return end return 7", true, true),
    ] {
        let bodies = project(&format!(
            "local function f() {tail} end local a={{1,f()}} return a[2]"
        ));
        let root = bodies[0].as_ref().unwrap();
        let retained = effects(root).any(|effect| matches!(effect, Effect::Callee(_)));
        assert_eq!(retained, writes, "{tail}");
        assert_eq!(root.returned.ty == super::Type::ANY, unknown, "{tail}");
    }
}

#[test]
fn loop_preparation_does_not_publish_stale_window_scratch() {
    let bodies = project(
        "local C={}
         function C.new(n) local v={x=n} return setmetatable(v,{__index=C}) end
         function C.get() return C.new(1) end
         local function run()
           local a={C.get(), C.get()}
           local x,y,z=0,0,0
           for i=1,#a do local b=a[i] x=x+b.x end
           return a
         end
         return run()[1].x",
    );
    let result = bodies[0].as_ref().unwrap().returned.ty.int_range().unwrap();
    assert_eq!((result.min, result.max), (1, 1));
}

#[test]
fn border_bounds_follow_keys_even_when_the_payload_does_not_change() {
    let prefix = "local a={} a[7]=1
                  local function size() return #a end
                  local before=size() ";
    for (write, bound) in [
        ("", Some(8)),
        ("a[127]=1", Some(128)),
        ("a[2147483648]=1", None),
        ("a[arg[1]]=1", None),
    ] {
        let bodies = project(&format!("{prefix} {write} return size()"));
        let result = bodies[0].as_ref().unwrap().returned.ty;
        let interval = result.int_range().map(|range| (range.min, range.max));
        assert_eq!(interval, bound.map(|max| (0, max)), "{write}");
    }
}

#[test]
fn nested_loop_starts_require_exact_integer_arithmetic() {
    for (start, expected) in [
        ("i+1", Some((0, 9))),
        ("i-1", Some((-1, 8))),
        ("i+1.0", None),
        ("i+2147483647", None),
    ] {
        let bodies = project(&format!(
            "local a={{}} a[7]=1 local s=0
             for i=1,#a do for j={start},#a do s=j end end
             return s"
        ));
        let ty = bodies[0].as_ref().unwrap().returned.ty;
        assert_eq!(ty.int_range().map(|r| (r.min, r.max)), expected, "{start}");
    }
}
