use super::{Canvas, GameSession, plain_html};
use crate::save::land_id;
use remains_import::{CELL, Coord, HEIGHT, WIDTH};
use remains_ui::panels::Navigation;

pub(crate) struct Entry {
    pub title: String,
    pub status: String,
    pub action: String,
    pub detail: String,
}

pub(crate) fn quests(s: &GameSession) -> Vec<Entry> {
    let log = &s.route.story.game.quests;
    let mut list = Vec::new();
    for (i, q) in log.entries.iter().enumerate() {
        let Some(id) = q.id.as_deref() else { continue };
        if q.hidden || q.sub || q.invis || q.state <= 0 {
            continue;
        }
        let title = s.quest_name(id);
        let mut detail = title.clone();
        let mut stages: Vec<_> = log.save(i).subs.into_iter().collect();
        stages.sort_by_key(|(n, _)| n.parse::<usize>().unwrap_or(usize::MAX));
        for (n, stage) in stages {
            if stage.invis == Some(true) || stage.state <= 0 {
                continue;
            }
            let mark = if stage.state == 2 { "[+]" } else { "[ ]" };
            detail.push_str(&format!("\n{mark} {}", s.quest_name(&format!("{id}{n}"))));
        }
        let desc = s.label(&format!("txt.{id}.info"), "");
        if !desc.is_empty() {
            detail.push_str("\n\n");
            detail.push_str(&s.help_text(desc));
        }
        let status = if q.state == 2 {
            s.label("pip.done", "Done")
        } else {
            s.label("client.ongoing", "Active")
        };
        list.push((
            (q.state, !q.main, title.clone()),
            Entry {
                title,
                status: status.into(),
                action: format!("quest/{i}"),
                detail: plain_html(&detail),
            },
        ));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list.into_iter().map(|(_, e)| e).collect()
}

fn notes(s: &GameSession) -> Vec<Entry> {
    let mut result = Vec::new();
    let ids = &s.route.story.game.notes;
    let importance = |id: &String| s.label(&format!("txt.{id}.imp"), "0");
    let help = ids.iter().filter(|id| importance(id) == "3");
    let recent = ids
        .iter()
        .rev()
        .filter(|id| matches!(importance(id), "1" | "2"));
    let hero = if s.options.name.is_empty() {
        s.label("unit.littlepip", "Littlepip")
    } else {
        &s.options.name
    };
    for id in help.chain(recent) {
        let name = plain_html(&s.help_text(s.label(&format!("txt.{id}"), ""))).replace("@lp", hero);
        if name.is_empty() {
            continue;
        }
        let body = plain_html(&s.help_text(s.label(&format!("txt.{id}.info"), &name)))
            .replace("@lp", hero);
        let title: String = name.lines().next().unwrap_or(id).chars().take(35).collect();
        let mut pages = vec![String::new()];
        let mut used = 0;
        for paragraph in body.lines() {
            let mut line = 0;
            for word in paragraph.split_whitespace() {
                let size = word.chars().count() + 1;
                if line + size > 32 {
                    line = 0;
                }
                if line == 0 {
                    if used == 12 {
                        pages.push(String::new());
                        used = 0
                    }
                    if used > 0 {
                        pages.last_mut().unwrap().push('\n');
                    }
                    used += 1;
                } else {
                    pages.last_mut().unwrap().push(' ');
                }
                pages.last_mut().unwrap().push_str(word);
                line += size;
            }
        }
        let count = pages.len();
        for (i, detail) in pages.into_iter().enumerate() {
            result.push(Entry {
                title: title.clone(),
                status: if count > 1 {
                    format!("{}/{}", i + 1, count)
                } else {
                    String::new()
                },
                action: format!("note/{id}/{i}"),
                detail,
            });
        }
    }
    result
}

fn world(s: &GameSession) -> Vec<Entry> {
    let here = land_id(s.room);
    let lands = &s.route.story.game.lands;
    let mut ids = vec![here];
    for (id, a) in lands {
        if id != here && !a.test && (a.access || a.visited || a.passed) {
            ids.push(id.as_str());
        }
    }
    ids[1..].sort();
    ids.into_iter()
        .map(|id| {
            let title = s.label(&format!("map.{id}"), id).to_owned();
            let a = lands.get(id);
            let status = if id == here {
                "@"
            } else if !s.route.story.game.can_travel(id) {
                "×"
            } else if a.is_some_and(|a| a.passed) {
                s.label("pip.ls2", "Done")
            } else if !a.is_some_and(|a| a.visited) {
                s.label("pip.ls1", "—")
            } else {
                "+"
            };
            let mut detail = format!("{title}\n\n{}", s.label(&format!("map.{id}.info"), ""));
            if let Some(a) = a
                && (a.visited || id == here)
                && id.starts_with("random_")
            {
                detail.push_str(&format!(
                    "\n\n{} {}",
                    s.label("pip.ls3", "Level"),
                    a.landStage + 1
                ));
            }
            Entry {
                title,
                status: status.into(),
                action: format!("land/{id}"),
                detail: plain_html(&detail),
            }
        })
        .collect()
}

fn layer(r: Coord) -> (&'static str, i32) {
    let x = r.0;
    (
        land_id(r),
        remains_import::campaign_bank(x).map_or_else(
            || {
                if x >= remains_import::BACK_X {
                    2
                } else if (remains_import::BAR_X..remains_import::PLANT_X).contains(&x) {
                    1
                } else {
                    0
                }
            },
            |(_, base, _)| base,
        ),
    )
}
fn rooms(s: &GameSession) -> impl Iterator<Item = Coord> + '_ {
    s.route
        .seen
        .iter()
        .copied()
        .filter(|r| {
            *r != s.room
                && layer(*r) == layer(s.room)
                && s.land
                    .get(r)
                    .is_some_and(|room| !room.grid.1.template.has_option("nomap"))
        })
        .chain(std::iter::once(s.room))
}

pub(crate) fn entries(s: &GameSession, nav: &mut Navigation) -> (Vec<Entry>, String) {
    if nav.sheet == 2 {
        if s.land[&s.room].grid.1.template.has_option("nomap") {
            return (Vec::new(), s.label("pip.emptymap", "—").into());
        }
        let id = land_id(s.room);
        let title = s.label(&format!("map.{id}"), id);
        let detail = format!(
            "{title}\n\n@  {}\n+  {}\n\nPgUp / PgDn   ×{}\n← ↑ ↓ →    Home",
            s.options.name,
            rooms(s).count(),
            nav.zoom
        );
        return (
            (0..18)
                .map(|i| Entry {
                    title: String::new(),
                    status: String::new(),
                    action: format!("chart/{i}"),
                    detail: String::new(),
                })
                .collect(),
            detail,
        );
    }
    let list = match nav.sheet {
        0 => quests(s),
        1 => notes(s),
        _ => world(s),
    };
    nav.offset = nav.offset.min(list.len().saturating_sub(1) / 18);
    let page = &list[nav.offset * 18..list.len().min(nav.offset * 18 + 18)];
    let detail = page
        .iter()
        .find(|e| e.action == nav.hover)
        .or_else(|| page.iter().find(|e| e.action == nav.selected))
        .or_else(|| page.first())
        .map_or_else(
            || s.label("client.empty", "—").to_owned(),
            |e| e.detail.clone(),
        );
    (list, detail)
}

pub(super) fn draw_map(canvas: &mut Canvas, s: &GameSession, nav: &Navigation) {
    let (Some([l, t, r, _]), Some([_, _, _, b])) = (
        canvas.action_bounds("chart/0"),
        canvas.action_bounds("chart/17"),
    ) else {
        return;
    };
    canvas.rect([l, t, r, b], [8, 27, 25, 255]);
    let pos = s.world.sample(1.);
    let z = nav.zoom as f32;
    let px = (l + r) * 0.5 - nav.pan[0] as f32 * z;
    let py = (b + t) * 0.5 - nav.pan[1] as f32 * z;
    let mut rect = |x: f32, y: f32, w: f32, h: f32, color| {
        if x < r && x + w > l && y < b && y + h > t {
            canvas.rect([x.max(l), y.max(t), (x + w).min(r), (y + h).min(b)], color);
        }
    };
    for room in rooms(s) {
        let x = (px + ((room.0 - s.room.0) * WIDTH as i32) as f32 * z - (pos.x / CELL) as f32 * z)
            .round();
        let y = (py + ((room.1 - s.room.1) * HEIGHT as i32) as f32 * z - (pos.y / CELL) as f32 * z)
            .round();
        if x > r || y > b || x + z * (WIDTH as f32) < l || y + z * (HEIGHT as f32) < t {
            continue;
        }
        rect(
            x,
            y,
            WIDTH as f32 * z - 1.,
            HEIGHT as f32 * z - 1.,
            if room == s.room {
                [21, 79, 63, 255]
            } else {
                [16, 54, 49, 255]
            },
        );
        let grid = &s.land[&room].grid;
        for (i, tile) in grid.0.iter().enumerate() {
            let color = if tile.phis != 0 {
                [91, 174, 144, 255]
            } else if tile.water {
                [35, 130, 176, 255]
            } else {
                continue;
            };
            rect(
                x + (i % WIDTH) as f32 * z,
                y + (i / WIDTH) as f32 * z,
                z,
                z,
                color,
            );
        }
        for d in &grid.1.devices {
            let color = match d.id.as_str() {
                "checkpoint" => [255, 208, 87, 255],
                "plant_exit" => [248, 132, 90, 255],
                _ => continue,
            };
            rect(
                x + d.x as f32 * z - 2.,
                y + d.y as f32 * z - 2.,
                5.,
                5.,
                color,
            );
        }
    }
    rect(px - 4., py - 4., 9., 9., [5, 23, 21, 255]);
    rect(px - 3., py - 3., 7., 7., [205, 255, 170, 255]);
}
