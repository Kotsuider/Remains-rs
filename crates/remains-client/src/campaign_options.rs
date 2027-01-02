use crate::session::GameSession;
use remains_import::player::Appearance;
use remains_logic::Result;

#[derive(Clone, Debug, PartialEq)]
pub struct CampaignOptions {
    pub name: String,
    pub difficulty: u8,
    pub skip: bool,
    pub hardcore: bool,
    pub fast: bool,
    pub random: bool,
    pub reduced: bool,
    pub limited: bool,
    pub look: Appearance,
}
impl Default for CampaignOptions {
    fn default() -> Self {
        Self {
            name: String::new(),
            difficulty: 2,
            skip: false,
            hardcore: false,
            fast: false,
            random: false,
            reduced: false,
            limited: false,
            look: Appearance::default(),
        }
    }
}
impl CampaignOptions {
    pub fn new_slot() -> String {
        format!(
            "iron-{}.sav",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        )
    }
    pub fn hp(&self, level: u32) -> f64 {
        let (start, gain) = [
            (200., 25.),
            (150., 25.),
            (100., 20.),
            (70., 15.),
            (40., 10.),
        ][self.difficulty.min(4) as usize];
        start + gain * f64::from(level.saturating_sub(1))
    }
    pub fn threshold(&self, level: u32) -> f64 {
        remains_logic::xp_for_level(level as i32, self.xp() as f64) as f64
    }
    pub fn xp(&self) -> u32 {
        if self.fast { 3000 } else { 5000 }
    }
    pub fn tele_cost(&self) -> f64 {
        match self.difficulty {
            0 | 1 => 0.,
            2 => 1.,
            _ => 2.,
        }
    }
    pub fn flags(&self) -> [bool; 6] {
        [
            self.skip,
            self.hardcore,
            self.fast,
            self.random,
            self.reduced,
            self.limited,
        ]
    }
    pub fn toggle(&mut self, idx: usize) {
        let flags = [
            &mut self.skip,
            &mut self.hardcore,
            &mut self.fast,
            &mut self.random,
            &mut self.reduced,
            &mut self.limited,
        ];
        *flags[idx] = !*flags[idx];
    }
}
impl GameSession {
    pub(crate) fn apply_profile(&mut self) -> Result<()> {
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        c.set(pers.clone(), "persName", self.options.name.clone().into())?;
        c.set(pers.clone(), "xpDelta", self.options.xp().into())?;
        c.set(pers.clone(), "rndpump", self.options.random.into())?;
        c.set(pers, "hardcore", self.options.hardcore.into())?;
        if let Some(ui) = self.materials.ui.as_mut() {
            std::sync::Arc::make_mut(ui).set_appearance(self.options.look);
        }
        Ok(())
    }
    pub(crate) fn begin_campaign(&mut self, options: CampaignOptions) -> Result<()> {
        self.started_at = std::time::Instant::now();
        self.options = options;
        self.iron_slot = self.options.hardcore.then(CampaignOptions::new_slot);
        self.apply_profile()?;
        self.world.set_base_hp(self.options.hp(1));
        self.combat.player_hp = self.world.stats().hp;
        self.sync_health()?;
        self.combat.powers.skill_gain = if self.options.reduced { 3 } else { 5 };
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        c.set(pers, "xpNext", self.options.xp().into())?;
        self.set_hard_inventory(self.options.limited)?;
        self.start_encounters()?;
        if self.options.skip {
            let room = (remains_import::CAMP_X, 0);
            let at = self
                .entry_point(room)
                .ok_or_else(|| remains_logic::Flow::Error("Missing camp spawn".into()))?;
            self.add_perk("levitation", false)?;
            self.route
                .story
                .game
                .set_trigger("dial_dialCalam2", remains_import::Value::Number(1.));
            for (id, n) in [
                ("r32", 1),
                ("rech", 1),
                ("mont", 1),
                ("bat", 1),
                ("p32", 16),
                ("money", 50),
                ("pot0", 1),
                ("pot1", 1),
                ("screwdriver", 1),
            ] {
                self.logic.receive(id, n, &self.materials)?;
            }
            self.logic.select_weapon("r32")?;
            self.inventory.favorites[0] = "mont".into();
            self.inventory.favorites[1] = "r32".into();
            self.commit_travel(room, at)?;
            self.start_encounters()?;
        }
        self.route.autosave = true;
        Ok(())
    }
}

#[test]
fn difficulty_and_modifiers() {
    let mut d = CampaignOptions::default();
    assert_eq!((d.difficulty, d.xp(), d.flags()), (2, 5000, [false; 6]));
    for (i, hp) in [225., 175., 120., 85., 50.].into_iter().enumerate() {
        d.difficulty = i as u8;
        assert_eq!(d.hp(2), hp);
    }
    for i in 0..6 {
        d.toggle(i);
    }
    assert_eq!(d.flags(), [true; 6]);
    assert_eq!(d.xp(), 3000);
}
