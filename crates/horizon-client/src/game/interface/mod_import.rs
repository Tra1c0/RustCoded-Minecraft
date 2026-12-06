//! Options > Mods > Import Mod... (`horizon_client::mod_import`): the system's Open dialog on
//! Windows (elsewhere the button opens the mods folder, as Open Pack Folder does), an `.hmod`
//! dropped on the Mods screen, and the question before one replaces an installed mod. The
//! window's game and the startup menu each use it. Nothing of the mod runs on import: the game
//! lists it at once and loads it as it loads any mod.
use super::Game;
use horizon_client::{
    mod_import::{self, Candidate, Kind},
    mod_list::ModList,
    options_ui::OptionsUi,
};
use std::path::{Path, PathBuf};
use winit::window::Window;

/// Asks the player for an `.hmod` with the system's Open dialog over `window`; `None` when they
/// cancelled it. Without one (not Windows) the mods folder in `home` opens for the player to
/// put the file in, and the answer is `None`.
pub(super) fn pick(window: Option<&Window>, home: &Path) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let _ = home;
        horizon_threads::file_dialog::open_file(
            window.and_then(super::hwnd),
            &horizon_client::lang::get("horizon.mods.import.pick"),
            &horizon_client::lang::get("horizon.mods.import.filter"),
            "*.hmod",
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        let dir = home.join(horizon_client::mod_list::DIR);
        let _ = std::fs::create_dir_all(&dir);
        super::packs::open_folder(&dir);
        None
    }
}

/// Imports the `.hmod` at `path` into the game folder `home` and turns it on in `mods`, giving
/// what was imported. A refusal, or the question whether it replaces the mod's installed copy
/// (unless the player said yes: `replace`), goes to `ui`'s Mods screen instead.
pub(super) fn import(
    ui: &mut OptionsUi,
    mods: &mut ModList,
    home: &Path,
    path: &Path,
    replace: bool,
) -> Option<Candidate> {
    let refuse = |ui: &mut OptionsUi, refusal: mod_import::Refusal| {
        log::warn!(
            "Horizon: {} wasn't imported: {} {:?}",
            path.display(),
            refusal.key,
            refusal.args
        );
        ui.mod_import_refused(refusal.key, &refusal.args);
    };
    let candidate = match mod_import::inspect(home, path) {
        Ok(candidate) => candidate,
        Err(refusal) => {
            refuse(ui, refusal);
            return None;
        }
    };
    if let Some(installed) = &candidate.installed
        && !replace
    {
        ui.mod_import_replaces(
            path.to_path_buf(),
            &candidate.name,
            &installed.version,
            &candidate.version,
        );
        return None;
    }
    match mod_import::install(home, path) {
        Ok(candidate) => {
            log::info!(
                "Horizon: imported the mod {} {} from {}",
                candidate.id,
                candidate.version,
                path.display()
            );
            mod_import::turn_on(mods, &candidate.id);
            Some(candidate)
        }
        Err(refusal) => {
            refuse(ui, refusal);
            None
        }
    }
}

/// What the Mods screen says of an imported mod: on now (a content mod the game switched to
/// live), or once the game restarts.
pub(super) fn imported_message(
    candidate: &Candidate,
    live: bool,
) -> (&'static str, Vec<String>) {
    let key = if live {
        "horizon.mods.browse.done"
    } else {
        "horizon.mods.import.restart"
    };
    (key, vec![candidate.name.clone(), candidate.version.clone()])
}

impl Game<'_> {
    /// The Mods screen's Import Mod... button.
    pub(super) fn pick_mod_to_import(&mut self) {
        if let Some(path) = pick(self.window.as_deref(), &Self::game_dir()) {
            self.import_mod(&path, false);
        }
    }

    /// A file dropped on the window: the Mods screen imports it. False when that screen is not
    /// the one shown, for the packs screens to take it.
    pub(super) fn drop_mod_file(&mut self, path: &Path) -> bool {
        if self.screen != super::Screen::Options || !self.ui.options.takes_mod_import() {
            return false;
        }
        self.import_mod(path, false);
        true
    }

    /// Imports the `.hmod` at `path` from the Mods screen, outside a world: the settings are
    /// saved, the mods listed again with it, and a content mod that needs no restart switched on
    /// as an install from Browse Mods is.
    pub(super) fn import_mod(&mut self, path: &Path, replace: bool) {
        if self.player.is_some() {
            return;
        }
        let Some(candidate) = import(
            &mut self.ui.options,
            &mut self.settings.mods,
            &Self::game_dir(),
            path,
            replace,
        ) else {
            return;
        };
        self.settings.save(&Self::options_path());
        self.start_mods();
        self.switch_mods();
        let live = candidate.kind == Kind::Content && self.applied_mods().contains(&candidate.id);
        let (key, args) = imported_message(&candidate, live);
        self.ui
            .options
            .mod_imported(&self.settings, &candidate.id, key, &args);
    }
}
