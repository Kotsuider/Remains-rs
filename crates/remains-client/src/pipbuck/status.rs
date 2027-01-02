use crate::session::GameSession;
type Entry = (String, String, String, String);

pub(super) fn progression(s: &GameSession, perks: bool, hover: &str) -> (Vec<Entry>, String) {
    let p = &s.combat.powers;
    let name = |id: &str| s.label(&format!("eff.{id}"), id).to_owned();
    let info = |id: &str| s.label(&format!("eff.{id}.info"), "").replace("[br]", "\n");
    let level = s.label("pip.level", "Level");
    let mut entries = Vec::new();
    let mut detail = String::new();
    if !perks {
        for sk in &s.materials.skills {
            if sk.post && p.level < 20 {
                continue;
            }
            let id = &sk.id;
            let action = format!("train/{id}");
            if action == hover {
                detail = format!("{level} {}\n{}", p.mastery(id), info(id));
            }
            entries.push((
                name(id),
                format!("{}/{}", p.skill(id), sk.cap()),
                if p.can_train(sk) {
                    "+1".into()
                } else {
                    String::new()
                },
                action,
            ));
        }
    } else {
        for d in &s.materials.perks {
            let rank = p.perk(&d.id);
            if !d.selectable && rank == 0 {
                continue;
            }
            let action = format!("perk/{}", d.id);
            let state = if rank >= d.cap || !d.selectable {
                s.label("client.learned", "✓")
            } else if !p.eligible(d) {
                "×"
            } else if p.perk_points == 0 {
                s.label("client.need", "—")
            } else {
                s.label("client.learn", "+1")
            };
            if action == hover {
                if rank < d.cap && d.selectable {
                    for r in &d.requirements {
                        let (have, need) = p.requirement(r, rank);
                        let title = match r.id.as_str() {
                            "level" => level.to_owned(),
                            "guns" => format!("{} / {}", name("smallguns"), name("energy")),
                            id => name(id),
                        };
                        detail.push_str(&format!("{title} {have}/{need}\n"));
                    }
                }
                detail.push_str(&info(&d.id));
            }
            entries.push((
                name(&d.id),
                format!("{rank}/{}", d.cap),
                state.into(),
                action,
            ));
        }
    }
    (entries, detail)
}
