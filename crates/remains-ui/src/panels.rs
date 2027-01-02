//! State independent of the SWF display tree and the simulation.
#[derive(Debug, Default)]
pub struct Navigation {
    pub page: i32,
    pub sheet: u8,
    pub selected: String,
    pub zoom: u8,
    pub pan: [i32; 2],
    pub offset: usize,
    pub hover: String,
}
impl Navigation {
    pub fn new(page: i32) -> Self {
        Self {
            page,
            zoom: 2,
            ..Self::default()
        }
    }
    pub fn switch_sheet(&mut self, sheet: u8) {
        *self = Self {
            sheet,
            ..Self::new(self.page)
        };
    }
    pub fn scroll(&mut self, delta: isize) {
        if self.page == 3 && self.sheet == 2 {
            self.zoom = self
                .zoom
                .saturating_add_signed(-delta.clamp(-5, 5) as i8)
                .clamp(1, 6);
        } else {
            self.offset = self.offset.saturating_add_signed(delta);
            self.selected.clear();
        }
        self.hover.clear();
    }
}

#[derive(PartialEq)]
pub struct HudVisibility {
    pub armed: bool,
    pub targeting: bool,
    pub favorites: bool,
    pub dialogue: bool,
    pub message: bool,
    pub info: bool,
    pub status: bool,
    pub resources: bool,
    pub item: bool,
}
impl HudVisibility {
    pub fn expanded(&self) -> bool {
        self.favorites && !self.targeting && !self.dialogue
    }
    pub fn visible(&self, part: &str) -> bool {
        match part {
            "hpBar" | "hp" | "xpBar" | "manaBar" => true,
            "fav" | "status" => self.expanded(),
            "textWeapon" => self.armed,
            "odBar" => self.armed || self.targeting,
            "info" => self.info,
            "dial" => self.dialogue,
            "mess" => self.message && !self.dialogue,
            "toptext" => self.status,
            "textItem" | "vItem" => self.item,
            "textMana" => self.resources,
            _ => false,
        }
    }
}
#[test]
fn changing_sheet_discards_stale_targets() {
    let mut nav = Navigation::new(3);
    nav.selected = "quest/4".into();
    nav.scroll(2);
    nav.hover = "quest/4".into();
    nav.switch_sheet(1);
    assert_eq!((nav.page, nav.sheet, nav.offset), (3, 1, 0));
    assert!(nav.hover.is_empty() && nav.selected.is_empty());
}
#[test]
fn dialogue_hides_favorites_and_hints() {
    let mut hud = HudVisibility {
        armed: false,
        targeting: false,
        favorites: true,
        dialogue: true,
        message: true,
        info: false,
        status: false,
        resources: false,
        item: false,
    };
    assert!(hud.visible("dial") && !hud.visible("mess") && !hud.visible("fav"));
    hud.dialogue = false;
    assert!(hud.visible("mess") && hud.visible("fav"));
    hud.targeting = true;
    assert!(hud.visible("odBar") && !hud.visible("fav"));
}
