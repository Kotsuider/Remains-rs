//! Native list navigation. Hit testing and drawing share the same logical rectangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
    Resume,
    Load(usize),
    Saves,
    Languages,
    Language(usize),
    Back,
    Exit,
    ConfirmExit,
    Title,
    ConfirmTitle,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub text: String,
    pub command: Command,
}
#[derive(Default)]
pub struct Menu {
    pub rows: Vec<Row>,
    focus: usize,
    first: usize,
}
pub const PAGE: usize = 10;
impl Menu {
    pub fn replace(&mut self, rows: Vec<Row>, selected: Option<Command>) {
        self.rows = rows;
        self.focus = self
            .rows
            .iter()
            .position(|r| Some(r.command) == selected)
            .unwrap_or(0);
        self.first = self.focus.saturating_sub(PAGE - 1);
    }
    pub fn visible(&self) -> impl Iterator<Item = (usize, &Row, [f32; 4], bool)> {
        self.rows
            .iter()
            .enumerate()
            .skip(self.first)
            .take(PAGE)
            .map(|(i, row)| {
                let y = 194. + (i - self.first) as f32 * 49.;
                (i, row, [54., y, 414., y + 44.], i == self.focus)
            })
    }
    pub fn hit(&self, [x, y]: [f32; 2]) -> Option<usize> {
        self.visible()
            .find(|(_, _, [l, t, r, b], _)| (*l..*r).contains(&x) && (*t..*b).contains(&y))
            .map(|r| r.0)
    }
    pub fn select(&mut self, index: usize) {
        if index >= self.rows.len() {
            return;
        }
        self.focus = index;
        self.first = self.first.min(index).max((index + 1).saturating_sub(PAGE));
    }
    pub fn step(&mut self, delta: isize) {
        if !self.rows.is_empty() {
            self.select(
                (self.focus as isize + delta).rem_euclid(self.rows.len() as isize) as usize,
            );
        }
    }
    pub fn current(&self) -> Option<Command> {
        self.rows.get(self.focus).map(|r| r.command)
    }
}
#[test]
fn keyboard_mouse_and_scroll_share_focus() {
    let mut m = Menu::default();
    assert_eq!(m.current(), None);
    m.replace(
        (0..14)
            .map(|i| Row {
                text: i.to_string(),
                command: Command::Load(i),
            })
            .collect(),
        None,
    );
    m.step(-1);
    assert_eq!(m.current(), Some(Command::Load(13)));
    assert_eq!(m.hit([65., 200.]), Some(4));
    assert_eq!(m.hit([65., 240.]), None);
    m.step(1);
    assert_eq!(m.hit([65., 200.]), Some(0));
    m.replace(
        vec![Row {
            text: "Back".into(),
            command: Command::Back,
        }],
        None,
    );
    assert_eq!(m.current(), Some(Command::Back));
}
