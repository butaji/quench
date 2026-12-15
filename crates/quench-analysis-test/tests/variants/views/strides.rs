//! The residual storage of a typed view under a loop: a counter, a stride or a back edge that
//! keeps, or folds, the view's backing.

use super::super::*;

#[test]
fn paired_steps_preserve_the_offset_only_on_every_back_edge() {
    for (size, start, test, step, folded) in [
        (64, "i*8", "j=0;j<8;j++", "p++", true),
        (64, "i*8+7", "j=7;j>=0;j--", "p--", true),
        (63, "i*8", "j=0;j<8;j++", "p++", false),
        (64, "i*8", "j=0;j<8;j++", "p++; p++", false),
        (64, "i*8", "j=0;j<8;j++", "if(j<5)p++; p++", false),
        (64, "i*8", "j=0;j<8;j++", "p++; p=70", false),
        (64, "i*8", "j=0;j<8;j++", "p--", false),
        (64, "i*8+0.5", "j=0;j<8;j++", "p++", false),
    ] {
        let bodies = project(&format!(
            "function f() {{
            const a = new Uint16Array({size});
            let value = 0;
            for(let i=0; i<8; i++) {{
                let p={start};
                for(let {test}) {{ value=a[p]; {step}; }}
            }}
            return value;
        }} f();"
        ));
        let body = bodies
            .iter()
            .flatten()
            .find(|body| body.source == 1)
            .unwrap();
        let retained = body
            .before
            .iter()
            .flatten()
            .any(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(retained, !folded, "{size} {start} {test} {step}");
    }
}

#[test]
fn exit_uses_the_final_counter_and_includes_zero_iterations() {
    for (bound, read, folded) in [(8, "p-1", true), (8, "p", false), (0, "p-1", false)] {
        let bodies = project(&format!(
            "function f() {{
            const a = new Uint16Array(64);
            let value = 0;
            for (let i=0; i<8; i++) {{
                let p=i*8;
                for (let j=0; j<{bound}; j++) p++;
                value=a[{read}];
            }}
            return value;
        }} f();"
        ));
        let body = bodies
            .iter()
            .flatten()
            .find(|body| body.source == 1)
            .unwrap();
        let retained = body
            .before
            .iter()
            .flatten()
            .any(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(retained, !folded, "{bound} {read}");
    }
}

#[test]
fn one_counter_bounds_each_exact_stride_independently() {
    for (size, start, step, read, folded) in [
        (32, "0", "p+=4", "p+3", true),
        (31, "0", "p+=4", "p+3", false),
        (32, "31", "p-=4", "p-3", true),
        (32, "30", "p-=4", "p-3", false),
        (32, "0", "p+=4; p++", "p", false),
        (32, "0", "p+=4.5", "p", false),
        (32, "0", "p+=4; p=40", "p", false),
        (32, "0", "p+=2147483647", "p", false),
    ] {
        let bodies = project(&format!(
            "function f() {{
            const a=new Uint16Array({size});
            let p={start}, q=1, v=0;
            for(let j=0;j<8;j++) {{
                v=a[{read}]+a[q];
                {step}; q+=3;
            }}
            return v;
        }} f();"
        ));
        let body = bodies
            .iter()
            .flatten()
            .find(|body| body.source == 1)
            .unwrap();
        let retained = body
            .before
            .iter()
            .flatten()
            .any(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(retained, !folded, "{size} {start} {step} {read}");
    }
}

#[test]
fn changing_a_stride_inside_the_loop_revokes_the_initial_constant() {
    let bodies = project(
        "function f() {
        const a=new Uint16Array(32);
        let p=0, step=4, v=0;
        for(let j=0;j<8;j++) { v=a[p]; p+=step; step+=1; }
        return v;
    } f();",
    );
    let body = bodies
        .iter()
        .flatten()
        .find(|body| body.source == 1)
        .unwrap();
    assert!(
        body.before
            .iter()
            .flatten()
            .any(|row| matches!(row.effect, Some(Effect::FreshView(_))))
    );
}

#[test]
fn exit_of_one_stride_seeds_a_reverse_traversal() {
    let bodies = project(
        "function f() {
        const a=new Uint16Array(32);
        let p=0, v=0;
        for(let j=0;j<8;j++) p+=4;
        p-=4;
        for(let j=7;j>=0;j--) {v=a[p]; p-=4;}
        return v;
    } f();",
    );
    let body = bodies
        .iter()
        .flatten()
        .find(|body| body.source == 1)
        .unwrap();
    assert!(
        !body
            .before
            .iter()
            .flatten()
            .any(|row| matches!(row.effect, Some(Effect::FreshView(_))))
    );
}
