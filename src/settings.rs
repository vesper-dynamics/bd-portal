//! FreeDesktop Settings backend using the actual shared GPUI appearance palette.
use bd_gui::ui::Rgba;
use bd_theme::{Theme, settings::ThemeStore};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};
use zbus::{
    fdo, interface,
    object_server::SignalEmitter,
    zvariant::{OwnedValue, Value},
};

pub const NAMESPACE: &str = "org.freedesktop.appearance";
pub const OBJECT: &str = "/org/freedesktop/portal/desktop";
type Dict = HashMap<String, OwnedValue>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    pub scheme: u32,
    pub accent: (f64, f64, f64),
}
impl Appearance {
    pub fn from_theme(theme: Theme) -> Self {
        let theme = bd_gui::DesktopTheme::from_id(theme.name()).unwrap_or_default();
        let palette = theme.palette();
        let rgb: Rgba = palette.accent.into();
        let bg: Rgba = palette.canvas.into();
        let light = (0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b) > 0.5;
        Self {
            scheme: if light { 2 } else { 1 },
            accent: (f64::from(rgb.r), f64::from(rgb.g), f64::from(rgb.b)),
        }
    }
    pub fn read(&self, key: &str) -> fdo::Result<OwnedValue> {
        match key {
            "color-scheme" => Ok(self.scheme.into()),
            "accent-color" => OwnedValue::try_from(Value::from(self.accent))
                .map_err(|_| fdo::Error::Failed("Invalid color tuple".into())),
            _ => Err(fdo::Error::UnknownProperty("Unknown appearance key".into())),
        }
    }
}
fn matches_namespace(names: &[String]) -> bool {
    names.is_empty()
        || names.iter().any(|name| {
            name.is_empty()
                || name == "*"
                || name == NAMESPACE
                || name.strip_suffix(".*").is_some_and(|prefix| {
                    NAMESPACE
                        .strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with('.'))
                })
        })
}
#[derive(Clone)]
pub struct Settings {
    state: Arc<RwLock<Appearance>>,
}
impl Settings {
    pub fn new(store: &ThemeStore) -> Self {
        let theme = store
            .read()
            .ok()
            .flatten()
            .unwrap_or(Theme::PRODUCT_DEFAULT);
        Self {
            state: Arc::new(RwLock::new(Appearance::from_theme(theme))),
        }
    }
    pub async fn refresh(
        &self,
        store: &ThemeStore,
        emitter: &SignalEmitter<'_>,
    ) -> zbus::Result<()> {
        let Ok(theme) = store.read() else {
            return Ok(());
        };
        let next = Appearance::from_theme(theme.unwrap_or(Theme::PRODUCT_DEFAULT));
        let old = {
            let Ok(mut state) = self.state.write() else {
                return Ok(());
            };
            let old = *state;
            *state = next;
            old
        };
        for (changed, key) in [
            (old.scheme != next.scheme, "color-scheme"),
            (old.accent != next.accent, "accent-color"),
        ] {
            if changed && let Ok(value) = next.read(key) {
                Self::setting_changed(emitter, NAMESPACE, key, value).await?;
            }
        }
        Ok(())
    }
}
#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
    fn read(&self, namespace: &str, key: &str) -> fdo::Result<OwnedValue> {
        if namespace != NAMESPACE {
            return Err(fdo::Error::UnknownProperty(
                "Unknown appearance namespace".into(),
            ));
        }
        self.state
            .read()
            .map_err(|_| fdo::Error::Failed("Settings unavailable".into()))?
            .read(key)
    }
    fn read_all(&self, namespaces: Vec<String>) -> fdo::Result<HashMap<String, Dict>> {
        let mut out = HashMap::new();
        if namespaces.len() > 128 || namespaces.iter().any(|s| s.len() > 256) {
            return Err(fdo::Error::InvalidArgs("Namespace limit".into()));
        }
        if matches_namespace(&namespaces) {
            let state = self
                .state
                .read()
                .map_err(|_| fdo::Error::Failed("Settings unavailable".into()))?;
            out.insert(
                NAMESPACE.into(),
                HashMap::from([
                    ("color-scheme".into(), state.read("color-scheme")?),
                    ("accent-color".into(), state.read("accent-color")?),
                ]),
            );
        }
        Ok(out)
    }
    #[zbus(signal)]
    async fn setting_changed(
        emitter: &SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: OwnedValue,
    ) -> zbus::Result<()>;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_appearance_matches_the_desktop_and_explicit_theme_wins() {
        let root = tempfile::tempdir().unwrap();
        let store = ThemeStore::at(root.path().join("settings.json"));
        let settings = Settings::new(&store);
        let default = Appearance::from_theme(Theme::Dragon);
        assert_eq!(*settings.state.read().unwrap(), default);
        assert!(!store.path().exists());
        store.write(Theme::Dark).unwrap();
        assert_eq!(
            *Settings::new(&store).state.read().unwrap(),
            Appearance::from_theme(Theme::Dark)
        );
    }

    #[test]
    fn namespaces_and_real_palette() {
        assert!(matches_namespace(&[]));
        assert!(matches_namespace(&["org.freedesktop.*".into()]));
        assert!(!matches_namespace(&["org.freedesktop.appearance.*".into()]));
        assert!(!matches_namespace(&["org.*.appearance".into()]));
        let a = Appearance::from_theme(Theme::Vesper);
        assert_eq!(a.scheme, 1);
        for theme in [Theme::Dawn, Theme::Arctic] {
            assert_eq!(Appearance::from_theme(theme).scheme, 2);
        }
        let palette = bd_gui::DesktopTheme::Vesper.palette();
        let rgb: Rgba = palette.accent.into();
        assert_eq!(a.accent, (rgb.r.into(), rgb.g.into(), rgb.b.into()));
    }
}
