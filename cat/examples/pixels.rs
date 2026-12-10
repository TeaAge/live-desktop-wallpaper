//! Contact sheets of the pictures `pixels.rs` makes from the pack, for looking at them:
//! cargo run --release -p windmill-cat --example pixels -- out.png [set] [zoom]
//! One row per pack cat, on a light and a dark ground.
use windmill_cat::pixels::Expr;
use windmill_cat::sprites::*;

type Make = Box<dyn Fn(&Sprites) -> Frame>;

fn plain(c: Clip, i: usize) -> Make {
    Box::new(move |sp: &Sprites| Frame { px: sp.frame(c, i).px.clone() })
}

fn expr(c: Clip, i: usize, e: Expr) -> Make {
    Box::new(move |sp: &Sprites| sp.expressed(c, i, e))
}

fn set(name: &str) -> Vec<Make> {
    let shut = Expr { shut: true, ..Expr::default() };
    let yawn = Expr { shut: true, mouth: 2, ears_back: true, ..Expr::default() };
    let open = Expr { mouth: 1, ..Expr::default() };
    let lick = Expr { tongue: true, ..Expr::default() };
    let back = Expr { ears_back: true, ..Expr::default() };
    match name {
        "face" => vec![
            plain(Clip::Sitting, 0),
            expr(Clip::Sitting, 0, shut),
            expr(Clip::Sitting, 0, open),
            expr(Clip::Sitting, 0, yawn),
            expr(Clip::Sitting, 0, lick),
            expr(Clip::Sitting, 0, back),
            plain(Clip::Idle, 0),
            expr(Clip::Idle, 0, shut),
            expr(Clip::Idle, 0, back),
            expr(Clip::Laying, 5, shut),
            expr(Clip::Walk, 2, shut),
            expr(Clip::Meow, 2, Expr { shut: true, ..Expr::default() }),
        ],
        "derived" => vec![
            plain(Clip::Sitting, 0),
            Box::new(|sp: &Sprites| windmill_cat::pixels::head_moved(sp.frame(Clip::Sitting, 0), sp.face(Clip::Sitting, 0), 1, 0)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::head_moved(sp.frame(Clip::Sitting, 0), sp.face(Clip::Sitting, 0), 0, 1)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::head_moved(sp.frame(Clip::Sitting, 0), sp.face(Clip::Sitting, 0), 0, -1)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::sit_tail(sp.frame(Clip::Sitting, 0), 1)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::sit_tail(sp.frame(Clip::Sitting, 0), 2)),
            plain(Clip::Laying, 5),
            Box::new(|sp: &Sprites| windmill_cat::pixels::knead(sp.frame(Clip::Laying, 5), 0)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::knead(sp.frame(Clip::Laying, 5), 1)),
            plain(Clip::Laying, 4),
            Box::new(|sp: &Sprites| windmill_cat::pixels::knead(sp.frame(Clip::Laying, 4), 0)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::knead(sp.frame(Clip::Laying, 4), 1)),
        ],
        "new" => vec![
            plain(Clip::Sitting, 0),
            plain(Clip::Wrapped, 0),
            plain(Clip::Idle, 0),
            plain(Clip::PawUp, 0),
            plain(Clip::PawUp, 1),
            plain(Clip::Shake, 0),
            plain(Clip::Shake, 1),
            plain(Clip::Flop, 2),
            plain(Clip::Kick, 0),
            plain(Clip::Kick, 1),
            Box::new(|sp: &Sprites| sp.expressed(Clip::Sitting, 0, windmill_cat::pixels::Expr { flick: -1, ..Default::default() })),
            Box::new(|sp: &Sprites| sp.expressed(Clip::Sitting, 0, windmill_cat::pixels::Expr { flick: 1, ..Default::default() })),
            Box::new(|sp: &Sprites| sp.expressed(Clip::Sitting, 0, windmill_cat::pixels::Expr { tongue: true, ..Default::default() })),
            Box::new(|sp: &Sprites| sp.expressed(Clip::Sitting, 0, windmill_cat::pixels::Expr { mouth: 1, ..Default::default() })),
        ],
        "roll" => vec![
            plain(Clip::Idle, 0),
            Box::new(|sp: &Sprites| windmill_cat::pixels::shaken(sp.frame(Clip::Idle, 0), sp.face(Clip::Idle, 0), 0)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::shaken(sp.frame(Clip::Idle, 0), sp.face(Clip::Idle, 0), 1)),
            plain(Clip::Sleep2, 0),
            Box::new(|sp: &Sprites| windmill_cat::pixels::paddle(sp.frame(Clip::Sleep2, 0), 1, 0)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::paddle(sp.frame(Clip::Sleep2, 0), 2, 0)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::paddle(sp.frame(Clip::Sleep2, 0), 0, -1)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::paddle(sp.frame(Clip::Sleep2, 0), 0, 1)),
            Box::new(|sp: &Sprites| windmill_cat::pixels::paddle(sp.frame(Clip::Sleep2, 0), 1, -2)),
        ],
        "lying" => vec![
            plain(Clip::Laying, 0),
            plain(Clip::Laying, 2),
            plain(Clip::Laying, 4),
            plain(Clip::Laying, 6),
            plain(Clip::Laying, 7),
            plain(Clip::Sleep1, 0),
            plain(Clip::Sleep2, 0),
            plain(Clip::Stretching, 0),
            plain(Clip::Stretching, 6),
            plain(Clip::Stretching, 9),
            plain(Clip::Stretching, 12),
        ],
        "held" => vec![
            plain(Clip::Idle, 0),
            plain(Clip::Held, 0),
            plain(Clip::Held, 1),
            plain(Clip::Held, 2),
        ],
        "all" => {
            let mut v = Vec::new();
            for c in [Clip::Idle, Clip::Laying, Clip::Meow, Clip::Walk, Clip::Run, Clip::Stretching, Clip::Lick1, Clip::Lick2, Clip::Itch] {
                for i in 0..13 {
                    v.push(Box::new(move |sp: &Sprites| if i < sp.len(c) { sp.expressed(c, i, Expr { shut: true, ears_back: true, ..Expr::default() }) } else { Frame { px: vec![0; CELL * CELL * 4] } }) as Make);
                }
            }
            v
        }
        _ => panic!("unknown set"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("pixels.png".into());
    let which = args.get(2).cloned().unwrap_or("face".into());
    let z: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(6);
    let cols = set(&which);
    let crop: Vec<usize> = std::env::var("CROP").unwrap_or("7,8,36,26".into()).split(',').map(|n| n.parse().unwrap()).collect();
    let (cx, cy, cw, ch) = (crop[0], crop[1], crop[2], crop[3]);
    let only: Option<usize> = std::env::var("CAT").ok().and_then(|s| s.parse().ok());
    let (cellw, cellh) = (cw * z, ch * z);
    let per_row = std::env::var("COLS").ok().and_then(|s| s.parse().ok()).unwrap_or(13).min(cols.len());
    let rows_per_cat = cols.len().div_ceil(per_row);
    let cats: Vec<usize> = match std::env::var("CATS") { Ok(l) => l.split(',').map(|c| c.parse().unwrap()).collect(), Err(_) => match only { Some(c) => vec![c], None => (0..6).collect() } };
    let grounds = if std::env::var("LIGHT").is_ok() { 1 } else { 2 };
    let (w, h) = (per_row * cellw, cats.len() * grounds * rows_per_cat * cellh);
    let mut img = vec![0u8; w * h * 4];
    for (slot, &cat) in cats.iter().enumerate() {
        let sp = Sprites::load(Tint { cat, hue: 0.0, mul: [1.0; 3] }).unwrap();
        for (n, make) in cols.iter().enumerate() {
            let f = make(&sp);
            for dark in [false, true].into_iter().take(grounds) {
                let (col, row) = (n % per_row, (slot * rows_per_cat + n / per_row) * grounds + dark as usize);
                for y in 0..ch {
                    for x in 0..cw {
                        let s = &f.px[((cy + y) * CELL + cx + x) * 4..][..4];
                        let bg = if dark { [40, 42, 48] } else { [236, 233, 226] };
                        let c = if s[3] > 0 { [s[0], s[1], s[2]] } else { bg };
                        for yy in 0..z {
                            for xx in 0..z {
                                let (px, py) = (col * cellw + x * z + xx, row * cellh + y * z + yy);
                                let edge = xx == 0 && x == 0 || yy == 0 && y == 0;
                                let c = if edge { [150, 150, 150] } else { c };
                                img[(py * w + px) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                            }
                        }
                    }
                }
            }
        }
    }
    std::fs::write(&out, windmill_cat::png::encode_rgba(w, h, &img)).unwrap();
}
