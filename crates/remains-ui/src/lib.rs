//! Presentation of completed interactions. No simulation or runtime access.
pub mod menu;
pub mod panels;
use remains_game::lock::Notice;
use remains_game::{Action, Kind, Preview, Status};
use std::collections::HashMap;
pub type Line = (String, String);

#[derive(Default)]
pub struct Labels<'a>(pub Option<&'a HashMap<String, String>>);
impl Labels<'_> {
    fn get<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.0
            .and_then(|m| m.get(key))
            .map_or(fallback, String::as_str)
    }
    pub fn notification(&self, notice: Notice) -> Option<String> {
        use Notice::*;
        let (key, fallback) = match notice {
            Silent => return None,
            Remaining(n) => {
                return Some(
                    self.get("info.unTermLockFail", "Осталось попыток: @1")
                        .replace("@1", &n.to_string()),
                );
            }
            Key => ("info.unLockKey", "Открыто ключом"),
            MineFailed => ("info.remineFail", "Не удалось обезвредить"),
            Triggered => ("info.trapActivate", "Ловушка сработала"),
            Disarmed => ("info.remine", "Обезврежено"),
            Hacked => ("info.unTermLock", "Терминал взломан"),
            Unlocked => ("info.unLock", "Замок открыт"),
            Failed => ("info.unLockFail", "Взлом не удался"),
            LastAttempt => ("info.unTermLockFail1", "Осталась одна попытка"),
            Blocked => ("info.unLockBlock", "Терминал заблокирован"),
            Broken => ("info.unLockZhopa", "Замок сломан"),
            PinBroken => ("info.unLockFailP", "Отмычка сломана"),
            Resisted => ("info.unLockFailA", "Замок не поддаётся"),
        };
        Some(self.get(key, fallback).to_owned())
    }
    pub fn tooltip(&self, p: &Preview, id: &str, e: &str, q: &str) -> Vec<Line> {
        let name = match p.kind {
            Kind::Terminal => self.get("obj.term", "Терминал"),
            Kind::Door => self.get("client.door", "Door"),
            Kind::Chest => self.get("obj.chest", "Сундук"),
            Kind::Container => self.get("obj.box", "Контейнер"),
        };
        let state = match p.status {
            Status::Trapped => self.get("gui.mined", "ловушка"),
            Status::Blocked if p.kind == Kind::Terminal => self.get("gui.block", "заблокирован"),
            Status::Blocked => self.get("gui.zhopa", "замок сломан"),
            Status::Locked => self.get("gui.lock", "заперто"),
            Status::Ready => "",
        };
        let mut lines = vec![(
            self.get(&format!("obj.{id}"), name).to_owned(),
            if state.is_empty() {
                String::new()
            } else {
                format!(" [{state}]")
            },
        )];
        if p.can_grab && !q.is_empty() {
            lines.push((
                format!("[{q}] - {}", self.get("gui.tele", "телекинез")),
                String::new(),
            ));
        }
        let hold = |verb: &str| format!("[{e}] ({}) - {verb}", self.get("gui.hold", "удерживать"));
        let action = match p.action {
            Action::MasterRequired => format!(
                "{} {}",
                self.get("gui.required", "Требуется"),
                self.get("pip.lockpick", "навык взлома")
            ),
            Action::Pick(_) => hold(self.get(
                if p.kind == Kind::Terminal {
                    "gui.termunlock"
                } else {
                    "gui.unlock"
                },
                "взлом",
            )),
            Action::Key => hold(self.get("gui.usekey", "ключ")),
            Action::Disarm => hold(self.get("gui.disarm", "обезвредить")),
            Action::Use { hold: true } => hold(self.get("gui.use", "использовать")),
            Action::Use { hold: false } => {
                format!("[{e}] - {}", self.get("gui.use", "использовать"))
            }
            Action::Close => format!("[{e}] - {}", self.get("gui.close", "закрыть")),
            Action::Open => format!("[{e}] - {}", self.get("gui.open", "открыть")),
            Action::ToolRequired => format!(
                "{} {}",
                self.get("gui.required", "Нужна"),
                self.get("item.screwdriver", "отвёртка")
            ),
            Action::Unavailable => self.get("gui.undef0", "Взлом недоступен").into(),
        };
        lines.push((action, String::new()));
        if let Action::Pick(percent) = p.action {
            lines.push((
                format!("{}: ", self.get("gui.chance", "Шанс успеха")),
                format!("{percent}%"),
            ));
        }
        if let Some(percent) = p.progress {
            lines.push((
                format!("{}: ", self.get("gui.hold", "Прогресс")),
                format!("{percent}%"),
            ));
        }
        lines
    }
}
#[test]
fn tooltip_uses_current_bindings_and_progress() {
    let mut p = Preview {
        id: remains_game::DeviceId {
            room: (4, 0),
            generation: 1,
            slot: 0,
        },
        kind: Kind::Chest,
        status: Status::Locked,
        can_grab: false,
        action: Action::Pick(35),
        progress: Some(20),
        anchor: [0., 0.],
    };
    let text = Labels::default().tooltip(&p, "chest", "X", "Y");
    assert_eq!(text[0], ("Сундук".into(), " [заперто]".into()));
    assert!(text[1].0.starts_with("[X]"));
    assert_eq!(text[2].1, "35%");
    assert_eq!(text[3].1, "20%");
    p.can_grab = true;
    assert!(
        Labels::default().tooltip(&p, "chest", "X", "Y")[1]
            .0
            .starts_with("[Y]")
    );
}
