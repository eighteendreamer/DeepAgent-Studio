//! One native theme owner; serialized saves coalesce live edits and roll back on failure.
use super::{
    model::{Result, ThemeState},
    tokens, wallpaper,
};
use crate::{backend, feedback};
use gpui_kit::*;

struct ThemeController(Entity<Controller>);
impl Global for ThemeController {}
pub struct Controller {
    pub value: ThemeState,
    saved: ThemeState,
    pub loaded: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub sample: Option<image::DynamicImage>,
    pixels: Option<std::sync::Arc<image::RgbaImage>>,
    pub wallpaper: Option<ImageSource>,
    pub wallpaper_preview: Option<ImageSource>,
    image_revision: u64,
    rendered: Option<(u64, u8)>,
    rendering: bool,
    cached_image: Option<super::model::BackgroundImage>,
    image_cache: Option<wallpaper::Cache>,
    saved_cache: Option<wallpaper::Cache>,
    applied: Option<(ThemeState, bool)>,
    window_material: Option<WindowBackgroundAppearance>,
    _appearance: Subscription,
    _activation: Subscription,
}
pub fn try_controller(cx: &App) -> Option<Entity<Controller>> {
    cx.try_global::<ThemeController>().map(|v| v.0.clone())
}
pub fn controller(cx: &App) -> Entity<Controller> {
    try_controller(cx).expect("theme attached to host")
}
#[cfg(test)]
pub fn snapshot(cx: &App) -> ThemeState {
    try_controller(cx)
        .map(|v| v.read(cx).value.clone())
        .unwrap_or_default()
}
pub fn attach(w: &mut Window, cx: &mut App) {
    if try_controller(cx).is_some() {
        return;
    }
    let entity = cx.new(|cx| {
        let observer = cx.observe_window_appearance(w, |p: &mut Controller, w, cx| {
            p.apply(w, cx);
            cx.notify();
        });
        let activation = cx.observe_window_activation(w, |p: &mut Controller, _, cx| {
            if p.value.preferences.reduce_motion == super::options::Motion::System {
                gpui_kit::base::apply_system_reduce_motion(cx);
            }
        });
        Controller {
            value: ThemeState::default(),
            saved: ThemeState::default(),
            loaded: false,
            busy: false,
            error: None,
            sample: None,
            pixels: None,
            wallpaper: None,
            wallpaper_preview: None,
            image_revision: 0,
            rendered: None,
            rendering: false,
            cached_image: None,
            image_cache: None,
            saved_cache: None,
            applied: None,
            window_material: None,
            _appearance: observer,
            _activation: activation,
        }
    });
    cx.set_global(ThemeController(entity.clone()));
    entity.update(cx, |p, cx| p.load(w, cx));
}
impl Controller {
    pub fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            |s| {
                let value = s.ui_preferences::<ThemeState>("appearance")?;
                value.validate_fields()?;
                let prepared = wallpaper::cache(value.preferences.background_image.as_ref())?;
                Ok((value, prepared))
            },
            |p, result, w, cx| {
                p.busy = false;
                match result {
                    Ok((value, cache)) => {
                        p.saved = value.clone();
                        p.value = value;
                        p.saved_cache = cache.clone();
                        p.accept_cache(cache);
                        p.loaded = true;
                        p.error = None;
                        p.apply(w, cx);
                    }
                    Err(error) => {
                        feedback::error(error.clone(), w, cx);
                        p.error = Some(error);
                    }
                }
            },
        );
    }
    pub fn change(
        &mut self,
        edit: impl FnOnce(&mut ThemeState) -> Result<()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !self.loaded {
            return Err("主题尚未加载，请重试加载".into());
        }
        let mut next = self.value.clone();
        edit(&mut next)?;
        if next == self.value {
            return Ok(());
        }
        let removed_image = self.value.preferences.background_image.is_some()
            && next.preferences.background_image.is_none();
        self.value = next;
        if removed_image {
            self.accept_cache(None);
        }
        self.error = None;
        self.apply(w, cx);
        if !self.busy {
            self.persist(w, cx);
        }
        cx.notify();
        Ok(())
    }
    pub fn preview(
        &mut self,
        contrast: Option<f32>,
        strength: Option<f32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.loaded {
            return;
        }
        if let Some(n) = contrast {
            let v = self.value.variant(tokens::system_dark(cx));
            self.value.edit(v, |p| p.contrast = n);
        }
        if let Some(n) = strength {
            self.value.preferences.background_strength = n;
        }
        self.apply(w, cx);
    }
    pub fn commit_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loaded && !self.busy && self.value != self.saved {
            self.persist(w, cx);
            cx.notify();
        }
    }
    fn persist(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let mut saving = self.value.clone();
        saving.revision = self.saved.revision + 1;
        let image_changed = saving.preferences.background_image != self.cached_image;
        let prepared_cache = self.image_cache.clone();
        backend::run(
            w,
            cx,
            move |s| {
                saving.validate_fields()?;
                let cache = if image_changed {
                    Some(wallpaper::cache(
                        saving.preferences.background_image.as_ref(),
                    )?)
                } else {
                    None
                };
                s.save_ui_preferences("appearance", &saving)?;
                Ok((saving, cache))
            },
            move |p, result, w, cx| {
                p.busy = false;
                match result {
                    Ok((saved, cache)) => {
                        // Ignore the revision when checking for edits made during the write.
                        let mut current = p.value.clone();
                        current.revision = saved.revision;
                        let pending = current != saved;
                        p.saved_cache = cache.clone().unwrap_or(prepared_cache);
                        let saved_image = saved.preferences.background_image.clone();
                        p.saved = saved;
                        if p.value.preferences.background_image == saved_image {
                            if let Some(cache) = cache {
                                p.accept_cache(cache);
                            }
                        }
                        if pending {
                            p.persist(w, cx);
                        } else {
                            p.value = p.saved.clone();
                        }
                    }
                    Err(error) => {
                        p.value = p.saved.clone();
                        p.accept_cache(p.saved_cache.clone());
                        p.error = Some(error.clone());
                        feedback::error(format!("主题保存失败，已恢复上次设置：{error}"), w, cx);
                    }
                }
                p.apply(w, cx);
            },
        );
    }
    fn accept_cache(&mut self, cache: Option<wallpaper::Cache>) {
        self.cached_image = self.value.preferences.background_image.clone();
        self.image_cache = cache.clone();
        self.applied = None;
        self.image_revision += 1;
        self.rendered = None;
        if let Some(cache) = cache {
            self.wallpaper_preview = Some(cache.preview.into());
            self.pixels = Some(cache.pixels);
            self.sample = Some(cache.sample);
        } else {
            self.pixels = None;
            self.sample = None;
            self.wallpaper = None;
            self.wallpaper_preview = None;
        }
    }
    /// Render the prepared pixels immediately; disk persistence remains serialized below.
    pub fn replace_wallpaper(
        &mut self,
        image: super::model::BackgroundImage,
        cache: Option<wallpaper::Cache>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !self.loaded {
            return Err("主题尚未加载".into());
        }
        self.value.preferences.background_image = Some(image);
        self.accept_cache(cache);
        self.error = None;
        self.apply(w, cx);
        if !self.busy {
            self.persist(w, cx);
        }
        cx.notify();
        Ok(())
    }
    fn refresh_wallpaper(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pixels) = self.pixels.clone() else {
            return;
        };
        let key = (
            self.image_revision,
            self.value
                .preferences
                .background_strength
                .round()
                .clamp(0., 100.) as u8,
        );
        if self.rendering || self.rendered == Some(key) {
            return;
        }
        self.rendering = true;
        let task = cx
            .background_executor()
            .spawn(async move { wallpaper::brighten(&pixels, key.1) });
        cx.spawn_in(w, async move |owner, cx| {
            let image = task.await;
            let _ = owner.update_in(cx, |p, w, cx| {
                p.rendering = false;
                let current = (
                    p.image_revision,
                    p.value
                        .preferences
                        .background_strength
                        .round()
                        .clamp(0., 100.) as u8,
                );
                if current == key {
                    p.wallpaper = Some(image.into());
                    p.rendered = Some(key);
                    cx.refresh_windows();
                }
                // At most one task at a time. Superseded drags render the latest strength.
                p.refresh_wallpaper(w, cx);
            });
        })
        .detach();
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut projection = self.value.clone();
        projection.revision = 0;
        let key = (projection, tokens::system_dark(cx));
        if self.applied.as_ref() != Some(&key) {
            tokens::apply(&self.value, self.sample.as_ref(), cx);
            super::options::apply(&self.value, cx);
            self.applied = Some(key);
        }
        let material = tokens::window_appearance(&self.value, cx);
        if self.window_material != Some(material) {
            w.set_background_appearance(material);
            self.window_material = Some(material);
        }
        self.refresh_wallpaper(w, cx);
    }
}
