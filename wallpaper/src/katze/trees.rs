//! Presentation of the growing trees (#34): one click-through, never-activated overlay window
//! per tree (at most two), under the cat's own windows. Which trees exist, how far they have
//! grown and when they fade is `windmill_cat::tree`; this file only draws them, redrawing a
//! tree when it has grown a little and fading it with the window's opacity.
//!
//! Like the slide, the trees are never drawn over fullscreen apps, while the session is away or
//! while the cat is hidden. Nothing here touches another program.

use super::host::Role;
use super::sys::{Shell, Sprite};
use windmill_cat::raster::Image;
use windmill_cat::tree::{Tree, MAX_TREES};

struct Slot {
    sprite: Sprite,
    img: Image,
    at: (i32, i32),
    /// What the picture shows now: the tree, how grown (in steps) and the pixel size.
    key: Option<(u32, u32, usize)>,
    opacity: f32,
}

pub struct TreeHost {
    slots: Vec<Slot>,
    hide_from_capture: bool,
}

impl TreeHost {
    pub fn new(shell: &Shell, hide_from_capture: bool) -> Result<Self, String> {
        let mut slots = Vec::new();
        for i in 0..MAX_TREES {
            let sprite = shell.sprite(Role::Other(-5 - i as isize))?;
            sprite.exclude_from_capture(hide_from_capture);
            slots.push(Slot { sprite, img: Image::default(), at: (0, 0), key: None, opacity: -1.0 });
        }
        Ok(TreeHost { slots, hide_from_capture })
    }

    pub fn exclude_from_capture(&self, on: bool) {
        for s in &self.slots {
            s.sprite.exclude_from_capture(on);
        }
    }

    /// Show the trees (`visible`: no fullscreen app, not away, the cat not hidden). Returns
    /// whether a window appeared or went, so the cat's windows can be raised above them.
    pub fn frame(&mut self, trees: &[Tree], visible: bool) -> bool {
        let mut changed = false;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(t) = trees.get(i).filter(|_| visible) else {
                if slot.key.take().is_some() || slot.sprite.shown() {
                    slot.sprite.hide();
                    slot.opacity = -1.0;
                    changed = true;
                }
                continue;
            };
            let zoom = ((t.scale / 0.45).round() as usize).clamp(2, 12);
            // A new picture every 1 % of growth (about three seconds).
            let key = (t.id, (t.growth * 100.0) as u32, zoom);
            let mut redraw = false;
            if slot.key != Some(key) {
                slot.at = t.draw(zoom, &mut slot.img);
                slot.key = Some(key);
                redraw = true;
            }
            if redraw || (slot.opacity - t.fade).abs() > 0.02 || !slot.sprite.shown() {
                changed |= !slot.sprite.shown();
                slot.sprite.show(&slot.img, slot.at, t.fade);
                slot.opacity = t.fade;
            }
        }
        let _ = self.hide_from_capture;
        changed
    }

    pub fn shutdown(&mut self) {
        for s in &mut self.slots {
            s.sprite.hide();
            s.key = None;
        }
    }
}
