use crate::config::DockConfig;
use crate::physics::dock_cosine_scale;

pub struct DockIconSlot {
    pub name: String,
    pub scale: f32,
    pub running: bool,
}

pub struct SmartDockState {
    pub base_size: f32,
    pub max_scale: f32,
    pub auto_hide: bool,
    pub slots: Vec<DockIconSlot>,
    hovered_x: Option<f32>,
}

impl SmartDockState {
    pub fn from_config(cfg: &DockConfig) -> Self {
        let slots = cfg
            .pinned_apps
            .iter()
            .map(|name| DockIconSlot {
                name: name.clone(),
                scale: 1.0,
                running: false,
            })
            .collect();
        Self {
            base_size: cfg.base_icon_size_px as f32,
            max_scale: cfg.magnification_scale,
            auto_hide: cfg.auto_hide,
            slots,
            hovered_x: None,
        }
    }

    pub fn update_pointer(&mut self, pointer_x: Option<f32>, spacing_px: f32) {
        self.hovered_x = pointer_x;
        let radius = self.base_size * 2.4;
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            let center_x = idx as f32 * (self.base_size + spacing_px) + self.base_size * 0.5;
            slot.scale = match pointer_x {
                Some(px) => dock_cosine_scale((px - center_x).abs(), radius, self.max_scale),
                None => 1.0,
            };
        }
    }

    pub fn is_magnifying(&self) -> bool {
        self.hovered_x.is_some()
    }
}
