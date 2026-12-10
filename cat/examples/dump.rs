//! Prints a pack frame as letters with its colours: cargo run -p windmill-cat --example dump -- CLIP FRAME [cat]
use windmill_cat::sprites::*;

const KEYS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let clips = [Clip::Idle, Clip::Itch, Clip::Laying, Clip::Lick1, Clip::Lick2, Clip::Meow, Clip::Run, Clip::Sitting, Clip::Sleep1, Clip::Sleep2, Clip::Stretching, Clip::Walk];
    let clip = clips.iter().copied().find(|c| format!("{c:?}") == args[1]).expect("clip");
    let i: usize = args[2].parse().unwrap();
    let cats: Vec<usize> = args.get(3).map(|s| vec![s.parse().unwrap()]).unwrap_or((0..6).collect());
    for cat in cats {
        let sp = Sprites::load(Tint { cat, hue: 0.0, mul: [1.0; 3] }).unwrap();
        let f = sp.frame(clip, i);
        let mut pal: Vec<[u8; 3]> = Vec::new();
        let mut rows = Vec::new();
        for y in 0..CELL {
            let mut line = String::new();
            for x in 0..CELL {
                let p = &f.px[(y * CELL + x) * 4..][..4];
                if p[3] == 0 {
                    line.push('.');
                    continue;
                }
                let c = [p[0], p[1], p[2]];
                let k = pal.iter().position(|q| *q == c).unwrap_or_else(|| {
                    pal.push(c);
                    pal.len() - 1
                });
                line.push(KEYS[k] as char);
            }
            if line.chars().any(|c| c != '.') {
                rows.push(format!("{y:2} {}", &line[14..40]));
            }
        }
        println!("## cat {cat} {clip:?} {i}   (x from 14)");
        for (k, c) in pal.iter().enumerate() {
            print!("{}={:?} ", KEYS[k] as char, c);
        }
        println!();
        for r in rows {
            println!("{r}");
        }
    }
}
