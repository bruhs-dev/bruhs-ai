use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub enum Step {
    Start,
    Type(&'static str),
    ShiftLeft,
    Enter,
}

#[derive(Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub value: String,
    pub selection: Range<usize>,
    pub focused: bool,
}

pub fn replay(mut perform: impl FnMut(Step) -> [Field; 2]) {
    use Step::*;
    let mut expected = [
        Field {
            name: "Conversation".into(),
            value: String::new(),
            selection: 0..0,
            focused: true,
        },
        Field {
            name: "Draft".into(),
            value: String::new(),
            selection: 0..0,
            focused: false,
        },
    ];
    for (index, (step, active, value, selection)) in [
        (Start, 0, "", 0..0),
        (Type("Café"), 0, "Café", 5..5),
        (ShiftLeft, 0, "Café", 3..5),
        (Type("e"), 0, "Cafe", 4..4),
        (Enter, 1, "", 0..0),
        (Type("Hi🍊"), 1, "Hi🍊", 6..6),
        (ShiftLeft, 1, "Hi🍊", 2..6),
        (Type("!"), 1, "Hi!", 3..3),
    ]
    .into_iter()
    .enumerate()
    {
        expected[0].focused = active == 0;
        expected[1].focused = active == 1;
        expected[active].value = value.into();
        expected[active].selection = selection;
        let actual = perform(step);
        for (want, got) in expected.iter().zip(actual) {
            assert_eq!(
                &got, want,
                "step {index} {step:?}, text field {:?} (actual vs expected)",
                want.name
            );
        }
    }
}
