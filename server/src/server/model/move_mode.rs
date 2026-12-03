use configuration::configuration::MoveModeJx1Config;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepOutcome {
    pub stamina_changed: bool,
    pub walking_changed: bool,
}

pub type RegenOutcome = StepOutcome;

#[derive(Debug, Clone, Default)]
pub struct MoveMode {
    pub pk_mode: bool,
    pub mounted: bool,
    pub walking: bool,
    pub stamina: u16,
    pub last_stamina_regen_at: u128,
}

impl MoveMode {
    pub fn new(_cfg: &MoveModeJx1Config) -> Self {
        Self::default()
    }

    pub fn recover_threshold(_cfg: &MoveModeJx1Config) -> u16 {
        todo!()
    }

    pub fn on_step(&mut self, _cfg: &MoveModeJx1Config) -> StepOutcome {
        todo!()
    }

    pub fn regen(&mut self, _cfg: &MoveModeJx1Config, _tick: u128, _last_moved_at: u128) -> RegenOutcome {
        todo!()
    }

    pub fn speed_percent(&self, _cfg: &MoveModeJx1Config) -> i32 {
        todo!()
    }
}
