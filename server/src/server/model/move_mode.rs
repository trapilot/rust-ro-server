use configuration::configuration::MoveModeConfig;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepOutcome {
    pub stamina_changed: bool,
    pub walking_changed: bool,
}

pub type RegenOutcome = StepOutcome;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Posture {
    #[default]
    Standing = 0,
    Meditating = 1,
    Transferring = 2,
}

impl Posture {
    pub fn value(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, Default)]
pub struct MoveMode {
    pub posture: Posture,
    pub pk_mode: bool,
    pub mounted: bool,
    pub walking: bool,
    pub stamina: u16,
    pub last_stamina_regen_at: u128,
}

impl MoveMode {
    pub fn new(cfg: &MoveModeConfig) -> Self {
        Self {
            stamina: cfg.max_stamina,
            ..Default::default()
        }
    }

    pub fn recover_threshold(cfg: &MoveModeConfig) -> u16 {
        (cfg.max_stamina as u32 * cfg.recover_percent as u32).div_ceil(100) as u16
    }

    pub fn on_step(&mut self, cfg: &MoveModeConfig) -> StepOutcome {
        if !self.pk_mode || self.walking {
            return StepOutcome::default();
        }
        let drain = if self.mounted {
            cfg.drain_per_cell_mounted
        } else {
            cfg.drain_per_cell
        };
        let before = self.stamina;
        self.stamina = self.stamina.saturating_sub(drain);
        self.walking = self.stamina == 0;
        StepOutcome {
            stamina_changed: self.stamina != before,
            walking_changed: self.walking,
        }
    }

    pub fn regen(&mut self, cfg: &MoveModeConfig, tick: u128, last_moved_at: u128) -> RegenOutcome {
        let interval = cfg.regen_interval_ms as u128;
        let resting = tick.saturating_sub(last_moved_at) >= interval;
        if tick.saturating_sub(self.last_stamina_regen_at) < interval || (self.pk_mode && !resting) {
            return RegenOutcome::default();
        }
        self.last_stamina_regen_at = tick;
        let before = self.stamina;
        self.stamina = self.stamina.saturating_add(self.regen_amount(cfg)).min(cfg.max_stamina);
        let recovered = self.walking && self.stamina >= Self::recover_threshold(cfg);
        if recovered {
            self.walking = false;
        }
        RegenOutcome {
            stamina_changed: self.stamina != before,
            walking_changed: recovered,
        }
    }

    fn regen_amount(&self, cfg: &MoveModeConfig) -> u16 {
        match self.posture {
            Posture::Standing => cfg.regen_per_interval,
            Posture::Meditating => {
                let boosted = cfg.regen_per_interval as u32 * cfg.meditate_regen_percent as u32 / 100;
                u16::try_from(boosted).unwrap_or(u16::MAX)
            }
            Posture::Transferring => todo!("transfer regen"),
        }
    }

    pub fn speed_percent(&self, cfg: &MoveModeConfig) -> i32 {
        let mount = if self.mounted { cfg.mount_speed_percent } else { 0 };
        let walk = if self.walking { cfg.walk_speed_percent } else { 0 };
        mount.saturating_add(walk)
    }
}
