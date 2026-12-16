use super::{Effect, effects, project};

#[path = "sequences/recursive.rs"]
mod recursive;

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
                .any(|e| matches!(e, Effect::Abrupt(_))),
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
