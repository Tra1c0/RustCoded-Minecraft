//! Options > Mods > Import Mod...: an `.hmod` the player picked or dropped on the Mods screen,
//! read with the package's own reader (its manifest: id, name, version and content API) and
//! copied into the game folder's `horizon-mods/`, over the copy of the same mod already there
//! once the player said yes. Nothing of the mod runs here. Native mods are refused: the launcher
//! builds them into the game (`horizon-native-mods/`). Turning the mod on is the caller's
//! (`horizon-mods.txt` belongs to the game's settings): [`turn_on`].
//!
//! Everything here blocks on the disk; a mod file is small, and the game calls it from the
//! Mods screen (`game/interface/mod_import.rs`).
use crate::mod_list::{DIR, ModList, NATIVE_DIR};
use horizon_mod_package::Package;
use std::fs;
use std::path::{Path, PathBuf};

/// What kind of mod an `.hmod` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Data and assets only.
    Content,
    /// A `mod.wasm`, which runs in its sandbox once the game loads it.
    Wasm,
}

/// The copies of a mod already in `horizon-mods/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The version of the first copy, by file name.
    pub version: String,
    /// Every `.hmod` there with the mod's id: an import replaces them all.
    pub paths: Vec<PathBuf>,
}

/// An `.hmod` that can be imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: Kind,
    /// The mod is in `horizon-mods/` already: importing replaces it.
    pub installed: Option<Installed>,
}

/// Why an import was refused: a translation key of the Mods screen and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Refusal {
    fn new<const N: usize>(key: &'static str, args: [String; N]) -> Self {
        Self {
            key,
            args: args.into(),
        }
    }
}

/// Reads the `.hmod` at `file` and what it would replace in the game folder `home`, without
/// changing anything. Refused: a file that is not an `.hmod`, one the package reader refuses
/// (its manifest, its id, a content API this game doesn't read), a native mod, and a mod that
/// the launcher manages here or that `horizon-mods/` has as a folder.
pub fn inspect(home: &Path, file: &Path) -> Result<Candidate, Refusal> {
    let shown = file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let hmod = file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("hmod"));
    if !hmod || !file.is_file() {
        return Err(Refusal::new("horizon.mods.import.not_hmod", [shown]));
    }
    let package = Package::read(file)
        .map_err(|why| Refusal::new("horizon.mods.import.unreadable", [shown, why]))?;
    let m = package.manifest;
    if m.native.is_some() {
        return Err(Refusal::new("horizon.mods.import.native", [m.name]));
    }
    if home
        .join(NATIVE_DIR)
        .join(format!("{}.hmod", m.id))
        .exists()
    {
        return Err(Refusal::new("horizon.mods.import.native_installed", [m.name]));
    }
    let dir = home.join(DIR);
    let mut installed: Option<Installed> = None;
    for path in horizon_mod_package::find(&dir) {
        let Ok(package) = Package::read(&path) else {
            continue;
        };
        if package.manifest.id != m.id {
            continue;
        }
        if path.is_dir() {
            return Err(Refusal::new("horizon.mods.import.folder", [m.id]));
        }
        match &mut installed {
            Some(installed) => installed.paths.push(path),
            None => {
                installed = Some(Installed {
                    version: package.manifest.version,
                    paths: vec![path],
                })
            }
        }
    }
    // The mod's own file name, held by a file that is not this mod.
    let target = target(home, &m.id);
    if target.exists()
        && !installed
            .as_ref()
            .is_some_and(|installed| installed.paths.contains(&target))
    {
        return Err(Refusal::new(
            "horizon.mods.import.taken",
            [format!("{}.hmod", m.id)],
        ));
    }
    Ok(Candidate {
        kind: if m.wasm.is_some() {
            Kind::Wasm
        } else {
            Kind::Content
        },
        id: m.id,
        name: m.name,
        version: m.version,
        installed,
    })
}

/// Imports the `.hmod` at `file` into the game folder `home`: `horizon-mods/<id>.hmod`, which
/// replaces every copy of the mod that was there. The copy is read back before it takes the
/// mod's name, and the browser's record of an old copy is dropped, so that the launcher does not
/// update over the player's file. Refused as [`inspect`] refuses, and when the launcher is
/// changing the mods folder at the same moment.
pub fn install(home: &Path, file: &Path) -> Result<Candidate, Refusal> {
    let failed = |why: String| Refusal::new("horizon.mods.import.copy_failed", [why]);
    let Some(_lock) = horizon_mod_package::install_lock::try_lock_home(home) else {
        return Err(Refusal::new("horizon.mods.import.busy", []));
    };
    let candidate = inspect(home, file)?;
    let dir = home.join(DIR);
    fs::create_dir_all(&dir).map_err(|e| failed(format!("{}: {e}", dir.display())))?;
    let target = target(home, &candidate.id);
    if !same_file(file, &target) {
        let part = dir.join(format!(".{}.hmod.part", candidate.id));
        let copied = fs::copy(file, &part)
            .map_err(|e| format!("{}: {e}", part.display()))
            .and_then(|_| Package::read(&part))
            .and_then(|copy| {
                let same = copy.manifest.id == candidate.id
                    && copy.manifest.version == candidate.version;
                same.then_some(())
                    .ok_or_else(|| format!("{} changed while it was copied", file.display()))
            })
            .and_then(|()| {
                fs::rename(&part, &target).map_err(|e| format!("{}: {e}", target.display()))
            });
        if let Err(why) = copied {
            let _ = fs::remove_file(&part);
            return Err(failed(why));
        }
    }
    let old = candidate
        .installed
        .iter()
        .flat_map(|installed| &installed.paths)
        .filter(|path| **path != target);
    let mut records = vec![format!("{DIR}/{}.hmod", candidate.id)];
    for path in old {
        fs::remove_file(path).map_err(|e| failed(format!("{}: {e}", path.display())))?;
        if let Some(name) = path.file_name() {
            records.push(format!("{DIR}/{}", name.to_string_lossy()));
        }
    }
    crate::mod_registry::forget(home, &records).map_err(failed)?;
    Ok(candidate)
}

/// Turns mod `id` on in the player's mod list, as an install from the registry does.
pub fn turn_on(mods: &mut ModList, id: &str) {
    mods.enabled.insert(id.to_owned());
    mods.disabled.remove(id);
}

/// Where mod `id` is imported to.
fn target(home: &Path, id: &str) -> PathBuf {
    home.join(DIR).join(format!("{id}.hmod"))
}

/// Whether `a` and `b` are one file on the disk (a mod imported from `horizon-mods/` itself).
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "horizon-mod-import-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("downloads")).unwrap();
        dir
    }

    /// A content mod `ruby` at `version`, as a file in `home/downloads`.
    fn ruby(home: &Path, file: &str, version: &str) -> PathBuf {
        let manifest = format!(
            "id = \"ruby\"\nname = \"Ruby\"\nversion = \"{version}\"\napi = \"0.2\"\nside = \"both\"\ncapabilities = [\"registries\"]\n"
        );
        let bytes = Package::write_files(
            &manifest,
            &[(
                "assets/ruby/lang/en_us.json",
                br#"{"item.ruby.ruby": "Ruby"}"#,
            )],
        )
        .unwrap();
        let path = home.join("downloads").join(file);
        fs::write(&path, bytes).unwrap();
        path
    }

    /// A native mod `zoom`, which only the launcher can build.
    fn zoom(home: &Path) -> PathBuf {
        let manifest = format!(
            "id = 'zoom'\nname = 'Zoom'\nversion = '0.3.0'\napi = '0.2'\nside = 'both'\ncapabilities = ['registries']\n[native]\ngame = '26.3'\nhorizon = '{}'\nmixins = '{}'\n",
            "a".repeat(40),
            "b".repeat(40)
        );
        let files: &[(&str, &[u8])] = &[
            ("Cargo.toml", b"[package]\nname='zoom'\nversion='0.3.0'\n"),
            ("src/lib.rs", b"pub fn hooks() {}"),
        ];
        let path = home.join("downloads").join("zoom.hmod");
        fs::write(&path, Package::write_files(&manifest, files).unwrap()).unwrap();
        path
    }

    fn refused(result: Result<Candidate, Refusal>) -> &'static str {
        result.expect_err("refused").key
    }

    #[test]
    fn only_a_readable_content_or_wasm_hmod_is_taken() {
        let home = scratch("refusals");
        let text = home.join("downloads").join("notes.txt");
        fs::write(&text, "not a mod").unwrap();
        assert_eq!(
            refused(inspect(&home, &text)),
            "horizon.mods.import.not_hmod"
        );
        let broken = home.join("downloads").join("broken.hmod");
        fs::write(&broken, "not a zip").unwrap();
        let refusal = inspect(&home, &broken).unwrap_err();
        assert_eq!(refusal.key, "horizon.mods.import.unreadable");
        assert_eq!(refusal.args[0], "broken.hmod");
        assert_eq!(
            refused(inspect(&home, &zoom(&home))),
            "horizon.mods.import.native"
        );
        // A content mod under any file name.
        let candidate = inspect(&home, &ruby(&home, "Ruby Gems.HMOD", "1.0")).unwrap();
        assert_eq!(
            (candidate.id.as_str(), candidate.version.as_str()),
            ("ruby", "1.0")
        );
        assert_eq!(candidate.kind, Kind::Content);
        assert_eq!(candidate.installed, None);
        // Nothing was copied by looking.
        assert!(!home.join(DIR).exists());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_import_copies_the_mod_and_a_newer_one_replaces_every_old_copy() {
        let home = scratch("replace");
        let first = ruby(&home, "ruby-1.0.hmod", "1.0");
        let done = install(&home, &first).unwrap();
        assert_eq!((done.id.as_str(), done.installed), ("ruby", None));
        let target = home.join(DIR).join("ruby.hmod");
        assert_eq!(fs::read(&target).unwrap(), fs::read(&first).unwrap());
        // A second copy under another name, as a player may leave one.
        let stray = home.join(DIR).join("ruby-old.hmod");
        fs::copy(&first, &stray).unwrap();
        let newer = ruby(&home, "ruby-2.0.hmod", "2.0");
        let candidate = inspect(&home, &newer).unwrap();
        let installed = candidate.installed.expect("1.0 is installed");
        assert_eq!(installed.version, "1.0");
        assert_eq!(installed.paths.len(), 2);
        let done = install(&home, &newer).unwrap();
        assert_eq!(done.version, "2.0");
        assert_eq!(fs::read(&target).unwrap(), fs::read(&newer).unwrap());
        assert!(!stray.exists());
        let left: Vec<_> = horizon_mod_package::find(&home.join(DIR));
        assert_eq!(left, [target.clone()]);
        // The file in the mods folder imported again stays as it is.
        let again = install(&home, &target).unwrap();
        assert_eq!(again.version, "2.0");
        assert_eq!(fs::read(&target).unwrap(), fs::read(&newer).unwrap());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_mod_folder_another_file_or_the_launchers_native_copy_is_left_alone() {
        let home = scratch("left-alone");
        let file = ruby(&home, "ruby.hmod", "1.0");
        // Another mod's file under the mod's name.
        let mods = home.join(DIR);
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("ruby.hmod"), "someone else's").unwrap();
        assert_eq!(refused(install(&home, &file)), "horizon.mods.import.taken");
        assert_eq!(
            fs::read_to_string(mods.join("ruby.hmod")).unwrap(),
            "someone else's"
        );
        fs::remove_file(mods.join("ruby.hmod")).unwrap();
        // The launcher's native mod of the same id.
        let native = home.join(NATIVE_DIR);
        fs::create_dir_all(&native).unwrap();
        fs::write(native.join("ruby.hmod"), "native").unwrap();
        assert_eq!(
            refused(install(&home, &file)),
            "horizon.mods.import.native_installed"
        );
        fs::remove_dir_all(&native).unwrap();
        assert!(install(&home, &file).is_ok());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_browsers_record_of_a_replaced_copy_is_dropped_and_the_mod_turns_on() {
        let home = scratch("record");
        let file = ruby(&home, "ruby.hmod", "1.0");
        install(&home, &file).unwrap();
        let record = serde_json::json!({ "entries": [
            { "source": "horizon", "project": "ruby", "file": "horizon-mods/ruby.hmod", "version": "1.0" },
            { "source": "modrinth", "project": "pack", "file": "resourcepacks/pack.zip" },
        ]});
        fs::write(
            home.join(crate::mod_registry::MANIFEST),
            record.to_string(),
        )
        .unwrap();
        install(&home, &ruby(&home, "ruby-2.0.hmod", "2.0")).unwrap();
        let kept: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(home.join(crate::mod_registry::MANIFEST)).unwrap(),
        )
        .unwrap();
        assert_eq!(kept["entries"].as_array().unwrap().len(), 1);
        assert_eq!(kept["entries"][0]["project"], "pack");
        let mut mods = ModList::default();
        mods.disabled.insert("ruby".into());
        turn_on(&mut mods, "ruby");
        assert!(mods.enabled.contains("ruby") && !mods.disabled.contains("ruby"));
        assert_eq!(ModList::parse(&mods.serialize()).enabled, mods.enabled);
        fs::remove_dir_all(&home).unwrap();
    }
}
