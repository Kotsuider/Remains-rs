//! Opt-in trace of left-button events and simulated firing decisions.
use crate::session::GameSession;
use std::{fs::File, io::Write, path::Path, sync::OnceLock, time::Instant};

static TRACE: OnceLock<(Instant, File)> = OnceLock::new();

pub fn start(path: &Path) -> Result<(), String> {
    let file = File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    TRACE
        .set((Instant::now(), file))
        .map_err(|_| "duplicate --fire-log".to_owned())
}

pub fn event(s: &GameSession, reason: impl std::fmt::Display) {
    let Some((start, file)) = TRACE.get() else {
        return;
    };
    let mut out = file;
    let armory = s.logic.armory.borrow();
    let id = armory.equipped.as_deref().unwrap_or("-");
    let w = armory.active();
    let ammo = w.map_or(id, |w| w.ammo.as_str());
    let reserve = armory.reserve.get(ammo).copied().unwrap_or_default();
    let _ = writeln!(
        out,
        "{}ms t={} room={:?} {} gun={} ammo={} loaded={}/{} reserve={} hp={} cd={} reload={} holstered={} support={:?} flying={} velocity=({:.1},{:.1})",
        start.elapsed().as_millis(),
        s.world.ticks,
        s.room,
        reason,
        id,
        ammo,
        w.map_or(0, |w| w.loaded),
        w.map_or(0, |w| w.capacity),
        reserve,
        w.map_or(0., |w| w.hp),
        s.combat.cooldown,
        w.map_or(0, |w| w.loading),
        s.combat.holstered,
        s.world.support(),
        s.world.flying(),
        s.world.velocity().x,
        s.world.velocity().y
    );
}
