use super::*;
use crate::mobs::{anim::Poses, load_model, render::draw};
use horizon_assets::resource_source::{Resource, ResourceSource};

#[test]
#[ignore = "daily"]
fn villager_client_partial_hat_cache_refreshes() {
    let root = std::path::PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let table = ResolvedProfessions::vanilla();
    for (species, folder, zombie) in [
        ("villager", "entity/villager", false),
        ("zombie_villager", "entity/zombie_villager", true),
    ] {
        let model = load_model(&root, &format!("minecraft:{species}#main")).unwrap();
        let no_hat = load_model(&root, &format!("minecraft:{species}_no_hat#main")).unwrap();
        for (type_hat, hidden) in [("full", true), ("none", false)] {
            let source = ResourceSource::indexed(std::collections::BTreeMap::from([
                (
                    format!("assets/minecraft/textures/{folder}/type/plains.png"),
                    Resource::bytes(vec![]),
                ),
                (
                    format!("assets/minecraft/textures/{folder}/type/plains.png.mcmeta"),
                    Resource::bytes(
                        format!(r#"{{"villager":{{"hat":"{type_hat}"}}}}"#).into_bytes(),
                    ),
                ),
                (
                    format!("assets/minecraft/textures/{folder}/profession/farmer.png"),
                    Resource::bytes(vec![]),
                ),
                (
                    format!("assets/minecraft/textures/{folder}/profession/farmer.png.mcmeta"),
                    Resource::bytes(br#"{"villager":{"hat":"partial"}}"#.to_vec()),
                ),
            ]));
            install(&table, &VillagerHats::load(&source));
            let mut poses = Poses::new(&model);
            poses.visible(
                "head",
                type_hat_shown(&ProfessionState::Vanilla(5), zombie, 0),
            );
            let expected_model = if hidden { &no_hat } else { &model };
            let (mut actual, mut expected) = (Vec::new(), Vec::new());
            draw(
                &model,
                glam::Mat4::IDENTITY,
                &poses,
                [0.0, 0.0, 1.0, 1.0],
                u32::MAX,
                0,
                0,
                &mut actual,
            );
            draw(
                expected_model,
                glam::Mat4::IDENTITY,
                &Poses::new(expected_model),
                [0.0, 0.0, 1.0, 1.0],
                u32::MAX,
                0,
                0,
                &mut expected,
            );
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&actual),
                bytemuck::cast_slice::<_, u8>(&expected),
                "{species}/{type_hat}"
            );
        }
    }
}

#[test]
fn profession_cache_names_remain_borrowed_after_interner_limit() {
    for index in 0..4096 {
        interned(format_args!("test/interner/{index}"));
    }
    assert!(matches!(
        profession_texture("entity/villager", "test:beyond_limit"),
        Cow::Borrowed("test:entity/villager/profession/beyond_limit")
    ));
    assert!(
        texture(
            &ProfessionState::Unresolved("missing:retired".into()),
            false
        )
        .is_none()
    );
    assert!(texture(&ProfessionState::None, false).is_none());
}

/// `VillagerProfessionLayer`'s rule, read from the textures' `villager.hat` metadata through the
/// resource view: the type layer keeps its hat under a profession hat of `none`, or of
/// `partial` when the type's own hat isn't `full`; a `full` profession hat always hides it.
/// Vanilla's own files: the farmer's hat is `full`, the butcher's `partial`, the desert and
/// snow types' `full`, the other types have none.
#[test]
fn profession_hats_hide_the_type_hat_as_their_metadata_says() {
    let table = ResolvedProfessions::vanilla();
    // Vanilla's indices: profession 5 is the farmer, type 0 plains and 1 desert.
    let (farmer, plains, desert) = (ProfessionState::Vanilla(5), 0, 1);
    for (zombie, folder) in [(false, "entity/villager"), (true, "entity/zombie_villager")] {
        for (profession_hat, type_hat, shown) in [
            ("none", "none", true),
            ("none", "partial", true),
            ("none", "full", true),
            ("partial", "none", true),
            ("partial", "partial", true),
            ("partial", "full", false),
            ("full", "none", false),
            ("full", "partial", false),
            ("full", "full", false),
        ] {
            let png = |path: &str| {
                (
                    format!("assets/minecraft/textures/{folder}/{path}.png"),
                    Resource::bytes(vec![]),
                )
            };
            let hat = |path: &str, hat: &str| {
                (
                    format!("assets/minecraft/textures/{folder}/{path}.png.mcmeta"),
                    Resource::bytes(format!(r#"{{"villager":{{"hat":"{hat}"}}}}"#).into_bytes()),
                )
            };
            // Plains has no metadata: no hat of its own.
            let source = ResourceSource::indexed(std::collections::BTreeMap::from([
                png("type/plains"),
                png("type/desert"),
                hat("type/desert", type_hat),
                png("profession/farmer"),
                hat("profession/farmer", profession_hat),
            ]));
            install(&table, &VillagerHats::load(&source));
            assert_eq!(
                type_hat_shown(&farmer, zombie, desert),
                shown,
                "{folder}: profession {profession_hat}, type {type_hat}"
            );
            assert_eq!(
                type_hat_shown(&farmer, zombie, plains),
                profession_hat != "full",
                "{folder}: profession {profession_hat}, plains"
            );
            // The other species' files are not this one's.
            assert!(type_hat_shown(&farmer, !zombie, desert), "{folder}");
            // No profession: no profession layer, the type keeps its hat.
            assert!(type_hat_shown(&ProfessionState::None, zombie, desert));
        }
    }
}
