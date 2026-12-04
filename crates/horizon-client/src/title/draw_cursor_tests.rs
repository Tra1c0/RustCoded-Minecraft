use super::*;

#[test]
fn hovered_buttons_ask_for_the_hand_or_not_allowed() {
    use crate::widgets::Cursor;
    let mut f = Fixture::new();
    let atlas =
        crate::hud::HudAtlas::build(&horizon_assets::resource_source::ResourceSource::directory(
            (Path::new("/nonexistent/horizon-test-assets")).to_owned(),
        ))
        .unwrap();
    let cursor_over = |title: &Title, label: Option<&str>| {
        let mouse = label.map_or((0.0, 0.0), |label| {
            let buttons = title.buttons(480.0, 262.0);
            let b = buttons.iter().find(|b| b.label == label).unwrap();
            (b.x + b.w / 2.0, b.y + 10.0)
        });
        let _ = crate::widgets::take_cursor();
        title.draw(
            &atlas,
            &mut HudBatch::scratch([480, 262]),
            mouse,
            true,
            &mut |_, _| {},
        );
        crate::widgets::take_cursor()
    };
    assert_eq!(
        cursor_over(&f.title, Some("Singleplayer")),
        Cursor::PointingHand
    );
    assert_eq!(cursor_over(&f.title, None), Cursor::Arrow);
    // The world list's footer is inactive until a world is selected.
    f.world("A", "Alpha");
    f.title.enter_singleplayer();
    assert_eq!(cursor_over(&f.title, Some("Edit")), Cursor::NotAllowed);
}

/// The title screen's buttons draw their sprite as its `gui.scaling` says: a pack's
/// `widget/button.png` marked `"type": "tile"` (16 × 16) repeats over the 200 × 20 button
/// instead of stretching once (the old left-and-right-halves draw), as `blitSprite` does.
#[test]
fn title_buttons_follow_a_pack_s_tiled_button_sprite() {
    use horizon_assets::resource_source::{Resource, ResourceSource};
    let f = Fixture::new();
    let mut atlas = crate::hud::HudAtlas::build(&ResourceSource::directory(
        (Path::new("/nonexistent/horizon-test-assets")).to_owned(),
    ))
    .unwrap();
    // The button sprite somewhere no glyph is, at vanilla's 200 × 20 GUI pixels.
    let (u0, u1) = (0.97, 0.98);
    atlas.sprites.insert(
        "gui/sprites/widget/button".to_owned(),
        crate::hud::Rect {
            u0,
            v0: u0,
            u1,
            v1: u1,
            w: 200,
            h: 20,
        },
    );
    let pack = ResourceSource::indexed(std::collections::BTreeMap::from([(
        "assets/minecraft/textures/gui/sprites/widget/button.png.mcmeta".to_owned(),
        Resource::bytes(br#"{"gui":{"scaling":{"type":"tile","width":16,"height":16}}}"#.to_vec()),
    )]));
    let buttons = f.title.buttons(480.0, 262.0);
    let b = buttons.iter().find(|b| b.label == "Singleplayer").unwrap();
    let in_sprite = |v: &crate::hud::HudVertex| {
        (u0..=u1).contains(&v.uv[0])
            && (u0..=u1).contains(&v.uv[1])
            && (b.x..=b.x + b.w).contains(&v.pos[0])
            && (b.y..=b.y + 20.0).contains(&v.pos[1])
    };
    let drawn = |metadata: Option<crate::ui::UiMetadata>| {
        let mut batch = HudBatch::scratch([480, 262]);
        let mut draw = || {
            // Away from every button: none is highlighted.
            f.title.draw(&atlas, &mut batch, (0.0, 0.0), true, &mut |_, _| {});
        };
        match metadata {
            Some(metadata) => crate::ui::with_metadata(metadata, draw),
            None => draw(),
        }
        batch
            .vertices
            .iter()
            .filter(|v| in_sprite(v))
            .map(|v| v.pos)
            .collect::<Vec<_>>()
    };
    let tiled = drawn(Some(crate::ui::read_metadata(&pack)));
    // 13 columns (the last 8 wide) by 2 rows (the last 4 high), six vertices each.
    let columns = (b.w / 16.0).ceil() as usize;
    assert_eq!(tiled.len(), columns * 2 * 6, "a button {} wide", b.w);
    assert!(tiled.iter().any(|pos| pos[0] == b.x + 16.0));
    // Without the pack's metadata the sprite fits the button at its own size: one quad.
    assert_eq!(drawn(None).len(), 6);
}
