use actionshellengine::{
    engine::Result,
    procedure::Count::{Bytes, Lines, Words},
    reduction::{
        Candidate,
        Op::{Add, Input, Literal},
    },
};

#[test]
fn only_live_work_survives_and_counts_expire_between_calls() -> Result<()> {
    let trace = [
        Input(0, Lines),
        Input(1, Words),
        Input(0, Lines),
        Add(0, 2),
        Literal("one two", Words),
        Literal("á", Bytes),
        Add(4, 5),
        Add(3, 6),
    ];
    let plan = Candidate::compile(&trace, 2, 7)?;
    assert_eq!(plan.counts(), 1);
    assert_eq!(plan.evaluate(&["a\nb", "ignored"], false)?, 8);
    assert_eq!(plan.evaluate(&["", "changed"], true)?, 4);
    assert!(plan.evaluate(&["incomplete"], true).is_err());
    Ok(())
}

#[test]
fn parallel_results_equal_independent_reference_for_held_out_inputs() -> Result<()> {
    let trace = [
        Input(0, Words),
        Input(1, Lines),
        Input(0, Bytes),
        Add(0, 2),
        Add(1, 3),
    ];
    let plan = Candidate::compile(&trace, 2, 4)?;
    assert_eq!(plan.counts(), 3);
    for left in ["", "x", "red\nblue", "a\u{2003}b", "漢字\t🦋"] {
        for right in ["", "\n", "a\r\nb", "two\n\n", "x\ry"] {
            let expected = Words
                .check(left)
                .checked_add(Bytes.check(left))
                .and_then(|count| count.checked_add(Lines.check(right)));
            assert_eq!(Some(plan.evaluate(&[left, right], false)?), expected);
            assert_eq!(Some(plan.evaluate(&[left, right], true)?), expected);
        }
    }
    Ok(())
}

#[test]
fn pruning_cannot_hide_invalid_slots_or_cycles() {
    assert!(Candidate::compile(&[Input(0, Lines), Add(0, 1)], 1, 0).is_err());
    assert!(Candidate::compile(&[Input(0, Lines), Input(1, Lines)], 1, 0).is_err());
    assert!(Candidate::compile(&[Input(0, Lines); 33], 1, 0).is_err());
    assert!(Candidate::compile(&[Input(0, Lines)], 1, 1).is_err());
    assert!(Candidate::compile(&[], 0, 0).is_err());
}
