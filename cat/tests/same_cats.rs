//! The desktop cat is drawn from the same pictures as the cat house cats (issue #24).

use std::collections::HashSet;

use windmill_cat::coat::COATS;
use windmill_cat::math::v2;
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::sprites::{ambient, Clip, Sprites};
use windmill_cat::world::{Desk, Monitor, Rect};

/// Her pack pixels are this big at 100 % display scaling.
const ZOOM: usize = 5;

/// Her picture after a few seconds on such a desktop: (width, height, premultiplied BGRA).
fn desktop_picture(coat: usize, seed: u64, hour: f32, room_light: bool) -> (usize, usize, Vec<u8>) {
    let desk = Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
        windows: Vec::new(),
    };
    let mut cat = Cat::new(Settings { coat, seed, ..Settings::default() }, &desk, None, 1_700_000_000.0);
    cat.room_light = room_light;
    let mut input = Input { now: 1_700_000_000.0, hour, day: 1, cursor: v2(5.0, 5.0), keys: 1e4, idle: 5.0, ..Default::default() };
    for _ in 0..90 {
        input.now += 1.0 / 30.0;
        cat.update(1.0 / 30.0, &input);
    }
    let (img, _) = cat.render().expect("she is there");
    (img.w, img.h, img.px.clone())
}

/// Every fur colour the cat house can show for this coat at `hour`.
fn room_colours(coat: usize, hour: f32) -> HashSet<[u8; 3]> {
    let sp = Sprites::for_coat(coat).unwrap();
    let light = ambient(hour);
    let clips = [Clip::Idle, Clip::Itch, Clip::Laying, Clip::Lick1, Clip::Lick2, Clip::Meow, Clip::Run, Clip::Sitting, Clip::Sleep1, Clip::Sleep2, Clip::Stretching, Clip::Walk];
    let mut out = HashSet::new();
    for clip in clips {
        for f in 0..sp.len(clip) {
            for p in sp.frame(clip, f).px.chunks_exact(4).filter(|p| p[3] > 0) {
                out.insert(std::array::from_fn(|i| (p[i] as f32 * light) as u8));
            }
        }
    }
    out
}

#[test]
fn the_desktop_cat_has_the_room_colours_for_every_coat_and_seed() {
    let zoom = ZOOM;
    for coat in 0..COATS.len() {
        // By day, at night beside the running cat house, and at night without it (undimmed).
        for (hour, room_light, lit_as) in [(12.0, true, 12.0), (23.0, true, 23.0), (23.0, false, 12.0)] {
            let colours = room_colours(coat, lit_as);
            for seed in [1, 987_654_321] {
                let (w, h, px) = desktop_picture(coat, seed, hour, room_light);
                assert!(w % zoom == 0 && h % zoom == 0, "{w}×{h}");
                let mut fur = 0;
                for y in 0..h {
                    for x in 0..w {
                        let p = &px[(y * w + x) * 4..][..4];
                        // Whole pack pixels, enlarged without smoothing.
                        assert_eq!(p, &px[((y / zoom * zoom) * w + x / zoom * zoom) * 4..][..4]);
                        if p[3] == 255 {
                            fur += 1;
                            assert!(colours.contains(&[p[2], p[1], p[0]]), "coat {coat} seed {seed} hour {hour}: {p:?}");
                        } else {
                            assert!(p[..3] == [0, 0, 0] && p[3] < 128, "only a faint shadow beside the fur: {p:?}");
                        }
                    }
                }
                assert!(fur > 50 * zoom * zoom);
            }
        }
    }
}
