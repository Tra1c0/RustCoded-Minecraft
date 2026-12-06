//! The Mods screen's Import Mod...: the game reads and copies the `.hmod`
//! (`horizon_client::mod_import`); these put what it found on the screen.
use super::*;

/// A translation of the Mods screen's with plain-text arguments.
fn translated(key: &str, args: &[String]) -> Text {
    let args: Vec<Text> = args.iter().map(|arg| Text::literal(arg.clone())).collect();
    Text::translate(key, &args)
}

impl OptionsUi {
    /// Whether the Mods screen is shown and takes an `.hmod` to import: not over a world, and
    /// with no message box open on it.
    pub fn takes_mod_import(&self) -> bool {
        self.page() == Page::Mods
            && !self.in_world
            && self
                .mods_screen
                .as_ref()
                .is_some_and(|screen| !screen.noticing())
    }
    /// An import was refused: the Mods screen says why (`key` with `args`).
    pub fn mod_import_refused(&mut self, key: &str, args: &[String]) {
        if let Some(screen) = &mut self.mods_screen {
            screen.tell(tr("horizon.mods.import.failed"), translated(key, args));
        }
    }
    /// The `.hmod` at `path` would replace mod `name` at version `old` with version `new`:
    /// the Mods screen asks first, and its Yes is [`Event::ReplaceMod`].
    pub fn mod_import_replaces(
        &mut self,
        path: std::path::PathBuf,
        name: &str,
        old: &str,
        new: &str,
    ) {
        if let Some(screen) = &mut self.mods_screen {
            let title = translated("horizon.mods.import.replace", &[name.to_owned()]);
            let message = translated(
                "horizon.mods.import.replace.message",
                &[name.to_owned(), old.to_owned(), new.to_owned()],
            );
            screen.ask_replace(title, message, path);
        }
    }
    /// Mod `id` was imported: the Mods screen lists `s.mods` again with it selected, and says
    /// `key` with `args`.
    pub fn mod_imported(&mut self, s: &Settings, id: &str, key: &str, args: &[String]) {
        if let Some(screen) = &mut self.mods_screen {
            *screen = screen.relisted(&s.mods, id);
            screen.tell(tr("horizon.mods.import.done"), translated(key, args));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screen takes an import only when it is shown, not over a world and not asking.
    #[test]
    fn only_the_shown_mods_screen_takes_an_import() {
        let mut ui = OptionsUi::default();
        let s = Settings::default();
        assert!(!ui.takes_mod_import());
        ui.show(Page::Mods);
        ui.mods_page(&s, (427.0, 240.0));
        assert!(ui.takes_mod_import());
        ui.mod_import_refused("horizon.mods.import.not_hmod", &["notes.txt".into()]);
        assert!(!ui.takes_mod_import());
        ui.mods_screen.as_mut().unwrap().dismiss();
        ui.mod_import_replaces("ruby.hmod".into(), "Ruby", "1.0", "2.0");
        assert!(ui.mods_screen.as_ref().unwrap().noticing());
        ui.mods_screen.as_mut().unwrap().dismiss();
        ui.in_world = true;
        assert!(!ui.takes_mod_import());
    }
}
