use postio_body::markdown::to_document;
use postio_body::{
    BlockKind, Document, EditHistory, EditIntent, EditStep, HeadingLevel, Href, Mark, Selection,
    Unit, draft_document, message_body, project,
};

const STARTS: &[&str] = &[
    "",
    "Plain words.",
    "A sentence long enough that the flowed text half has to wrap it at least once, \
     and then a second time, before it ends.",
    "Some **bold** and *italic* and `code` and ~~struck~~.",
    "A [link](https://example.com/a) here.",
    "# A heading\n\nA paragraph under it.",
    "- one\n- two\n  - inner",
    "1. first\n2. second",
    "- [ ] open\n- [x] done",
    "> a quote\n>\n> > nested",
    "```\nlet x = 1;\n\nlet y = 2;\n```",
    "before\n\n---\n\nafter",
    "first line\\\nsecond line",
    "Plan\n----\n\n- a\n\n> b\n\n```\nc\n```",
];

const TYPED: &[&str] = &["a", "word ", " ", "é", "x\u{301}", "😀", "--", "* ", "1. "];

// xorshift64*: a failure names its seed, and the seed alone replays it.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

fn intent(rng: &mut Rng) -> EditIntent {
    use EditIntent as I;
    let unit = *rng.pick(&[Unit::Char, Unit::Word, Unit::Line]);
    let level = *rng.pick(&[HeadingLevel::One, HeadingLevel::Two, HeadingLevel::Six]);
    let kind = *rng.pick(&[
        BlockKind::Heading(level),
        BlockKind::BulletList,
        BlockKind::NumberedList,
        BlockKind::TaskList,
        BlockKind::Quote,
        BlockKind::CodeBlock,
    ]);
    let mark = *rng.pick(&[
        Mark::Strong,
        Mark::Emphasis,
        Mark::Strikethrough,
        Mark::Code,
    ]);
    match rng.below(18) {
        0..=3 => I::Insert(rng.pick(TYPED).to_string()),
        4 | 5 => I::DeleteBackward(unit),
        6 => I::DeleteForward(unit),
        7 | 8 => I::SplitBlock,
        9 => I::InsertBreak,
        10 => I::ToggleMark(mark),
        11 | 12 => I::ToggleBlock(kind),
        13 => rng.pick(&[I::Indent, I::Outdent]).clone(),
        14 => rng.pick(&[I::InsertRule, I::ToggleTask]).clone(),
        15 => rng.pick(&[I::NormalText, I::ClearFormatting]).clone(),
        16 => I::SetLink(
            (rng.below(2) == 0)
                .then(|| Href::parse("https://example.com/x").expect("a valid href")),
        ),
        _ => I::Paste(to_document(rng.pick(STARTS))),
    }
}

fn selection(rng: &mut Rng, document: &Document) -> Selection {
    let projection = project(document, None);
    let len = projection.len() as usize;
    let anchor = projection.position_of(rng.below(len + 1) as u32);
    if rng.below(3) == 0 {
        Selection::range(anchor, projection.position_of(rng.below(len + 1) as u32))
    } else {
        Selection::caret(anchor)
    }
}

#[derive(Clone, Debug)]
struct Step {
    selection: Selection,
    intent: EditIntent,
}

fn script(seed: u64, steps: usize) -> (Document, Vec<Step>) {
    let mut rng = Rng(seed.max(1));
    let start = to_document(rng.pick(STARTS));
    let mut document = start.clone();
    let mut script = Vec::with_capacity(steps);
    for _ in 0..steps {
        let step = Step {
            selection: selection(&mut rng, &document),
            intent: intent(&mut rng),
        };
        document = postio_body::apply(&document, &step.selection, step.intent.clone()).document;
        script.push(step);
    }
    (start, script)
}

fn broken(start: &Document, script: &[Step]) -> Option<String> {
    let mut document = start.clone();
    let mut history = EditHistory::new();
    let mut seen = vec![document.clone()];
    for (n, step) in script.iter().enumerate() {
        if !step.selection.is_valid_in(&document) {
            return None;
        }
        let applied = document.edit(&step.selection, step.intent.clone());
        if !applied.selection.is_valid_in(&document) {
            return Some(format!(
                "step {n} left the caret outside the document: {:?}",
                applied.selection
            ));
        }
        history.record(
            EditStep::of(&applied, &document, step.selection.clone()),
            applied.join,
        );
        history.seal();
        if let Some(why) = refiled_differently(&document) {
            return Some(format!("step {n}: {why}"));
        }
        if seen.last() != Some(&document) {
            seen.push(document.clone());
        }
    }
    let end = document.clone();
    for expected in seen.iter().rev().skip(1) {
        history.undo(&mut document);
        if &document != expected {
            return Some(format!(
                "undo did not give back the earlier text\n expected: {expected:?}\n got:      {document:?}"
            ));
        }
    }
    while history.redo(&mut document).is_some() {}
    (document != end)
        .then(|| format!("redo did not reach the end\n expected: {end:?}\n got: {document:?}"))
}

// Reopening a draft and saving it again must file the same message. Comparing what is filed,
// not the documents, lets two shapes that mean the same text (a double break, a paragraph
// break) stand for each other.
fn refiled_differently(document: &Document) -> Option<String> {
    let filed = message_body(document);
    let reopened = draft_document(&filed);
    let refiled = message_body(&reopened);
    let same = refiled == filed;
    (!same).then(|| {
        format!(
            "the saved draft reopens as something else\n wrote:    {document:?}\n reopened: {reopened:?}\n filed:    {filed:?}\n refiled:  {refiled:?}"
        )
    })
}

fn shrunk(start: &Document, mut script: Vec<Step>) -> Vec<Step> {
    let mut n = 0;
    while n < script.len() {
        let mut shorter = script.clone();
        shorter.remove(n);
        if broken(start, &shorter).is_some() {
            script = shorter;
        } else {
            n += 1;
        }
    }
    script
}

fn runs() -> u64 {
    std::env::var("POSTIO_EDIT_SEQUENCES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300)
}

#[test]
fn no_edit_sequence_loses_the_draft_or_breaks_undo() {
    for seed in 1..=runs() {
        let (start, steps) = script(seed, 40);
        if broken(&start, &steps).is_none() {
            continue;
        }
        let steps = shrunk(&start, steps);
        let why = broken(&start, &steps).expect("the shrunk script still fails");
        let replay: Vec<_> = steps
            .iter()
            .map(|s| format!("  {:?} at {:?}", s.intent, s.selection))
            .collect();
        panic!(
            "seed {seed}, starting from {start:?}:\n{}\n{why}",
            replay.join("\n")
        );
    }
}
