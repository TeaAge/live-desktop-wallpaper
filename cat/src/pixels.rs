//! Pictures the pack does not have, made from its own pixels.
//!
//! The pack draws each cat in a few dozen frames. A cat that blinks, yawns, licks her nose,
//! lays her ears back or kneads needs more than that, so this module changes the pack's frames
//! a few pixels at a time, always with colours of the same cat: closed eyes take the colour the
//! pack's own sleeping frame gives them, the mouth and tongue are the red of the pack's licking
//! frames. Nothing is drawn in a colour or a style the pack does not use.
//!
//! Two kinds of change:
//!
//! - an [`Expr`] (eyes shut, mouth open, tongue, ears back) laid over whatever frame she shows,
//!   found from her animated pose, so the blinks, yawns and ear flicks of the rig show in the
//!   pixel look too;
//! - whole new strips (kneading, belly up, …), built once when the strips are loaded.

use crate::sprites::{Clip, Frame, CELL};

/// The red of the pack's tongue (the same in all six cats).
pub const TONGUE: [u8; 3] = [168, 62, 62];
/// Inside of an open mouth.
pub const MOUTH: [u8; 3] = [92, 36, 38];

/// Where her face is in one frame, found once when the strips are loaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    /// Eye pixels and the colour each takes when shut.
    pub eyes: Vec<(usize, usize, [u8; 3])>,
    /// She looks at the viewer (both eyes on one row, the nose two rows below between them).
    pub front: bool,
    /// The tips of her ears: the topmost pixels of the head.
    pub ears: Vec<(usize, usize)>,
}

/// A change of expression laid over a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Expr {
    pub shut: bool,
    /// 0 closed, 1 open, 2 wide (a yawn).
    pub mouth: u8,
    pub tongue: bool,
    /// Ears laid back (irritated, scared, or in a yawn).
    pub ears_back: bool,
    /// One ear flicks: −1 the one on the left of the picture, 1 the right one, 0 none.
    pub flick: i8,
}

impl Expr {
    pub fn none(&self) -> bool {
        *self == Expr::default()
    }
}

pub(crate) fn px(f: &Frame, x: usize, y: usize) -> [u8; 4] {
    let i = (y * CELL + x) * 4;
    [f.px[i], f.px[i + 1], f.px[i + 2], f.px[i + 3]]
}

pub(crate) fn set(f: &mut Frame, x: usize, y: usize, c: [u8; 3]) {
    if x < CELL && y < CELL {
        let i = (y * CELL + x) * 4;
        f.px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
    }
}

pub(crate) fn clear(f: &mut Frame, x: usize, y: usize) {
    if x < CELL && y < CELL {
        let i = (y * CELL + x) * 4;
        f.px[i..i + 4].fill(0);
    }
}

pub(crate) fn opaque(f: &Frame, x: usize, y: usize) -> bool {
    x < CELL && y < CELL && px(f, x, y)[3] > 0
}

/// The drawn rectangle of a frame: (x0, y0, x1, y1), inclusive.
pub fn bounds(f: &Frame) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (CELL, CELL, 0, 0);
    for y in 0..CELL {
        for x in 0..CELL {
            if opaque(f, x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    (x0 <= x1).then_some((x0, y0, x1, y1))
}

/// The cat's eye colours and what each turns into when she shuts her eyes: the pack's lying
/// frame and its sleeping frame are the same picture except for the eyes.
pub fn eye_colours(open: &Frame, shut: &Frame) -> Vec<([u8; 3], [u8; 3])> {
    let mut found: Vec<([u8; 3], [u8; 3])> = Vec::new();
    for y in 0..CELL {
        for x in 0..CELL {
            let (a, b) = (px(open, x, y), px(shut, x, y));
            if a[3] > 0 && b[3] > 0 && a != b {
                let pair = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
                if !found.iter().any(|p| p.0 == pair.0) {
                    found.push(pair);
                }
            }
        }
    }
    found
}

/// Find the face in a frame. `front`: the pack draws this strip facing the viewer.
pub fn find_face(f: &Frame, eyes: &[([u8; 3], [u8; 3])], front: bool) -> Face {
    let Some((_, y0, _, _)) = bounds(f) else { return Face::default() };
    let mut found = Vec::new();
    // The head is at the top of the picture; eyes are within its first rows.
    for y in y0..(y0 + 8).min(CELL) {
        for x in 0..CELL {
            let c = px(f, x, y);
            if c[3] == 0 {
                continue;
            }
            if let Some(&(_, shut)) = eyes.iter().find(|e| e.0 == [c[0], c[1], c[2]]) {
                found.push((x, y, shut));
            }
        }
    }
    // Both eyes are on one row: the first row with any (some cats have the colour elsewhere too,
    // a black cat's yellow on her chest).
    if let Some(row) = found.first().map(|e| e.1) {
        found.retain(|e| e.1 == row);
    }
    // A front face has two eyes on one row, two apart.
    let front = front && found.len() == 2 && found[0].1 == found[1].1 && found[1].0 == found[0].0 + 2;
    let mut ears = Vec::new();
    if let Some(&(ex, ey, _)) = found.first() {
        // Ear tips: the topmost pixel of a column around the eyes, with nothing on one side.
        let (xa, xb) = if front { (ex.saturating_sub(2), ex + 4) } else { (ex.saturating_sub(3), ex + 2) };
        for x in xa..=xb.min(CELL - 1) {
            if let Some(y) = (y0..ey).find(|&y| opaque(f, x, y)) {
                ears.push((x, y));
            }
        }
        let top = ears.iter().map(|e| e.1).min().unwrap_or(0);
        ears.retain(|e| e.1 <= top + 1 && !(opaque(f, e.0.wrapping_sub(1), e.1) && opaque(f, e.0 + 1, e.1)));
    }
    Face { eyes: found, front, ears }
}

/// The frame with an expression laid over it.
pub fn express(f: &Frame, face: &Face, e: Expr) -> Frame {
    let mut out = Frame { px: f.px.clone() };
    if e.shut {
        for &(x, y, c) in &face.eyes {
            set(&mut out, x, y, c);
        }
    }
    if face.front && face.eyes.len() == 2 && (e.mouth > 0 || e.tongue) {
        // The nose is two rows below the eyes, between them; the mouth opens under it.
        let (x, y) = (face.eyes[0].0 + 1, face.eyes[0].1 + 3);
        match e.mouth {
            0 => set(&mut out, x, y, TONGUE),
            1 => set(&mut out, x, y, MOUTH),
            _ => {
                for dx in [x - 1, x, x + 1] {
                    set(&mut out, dx, y, MOUTH);
                }
                set(&mut out, x, y + 1, TONGUE);
            }
        }
    }
    let mid = face.eyes.first().map(|e| e.0 + 1).unwrap_or(0);
    let flicked = |x: usize| (e.flick < 0 && x < mid) || (e.flick > 0 && x > mid);
    if e.ears_back || e.flick != 0 {
        for &(x, y) in face.ears.iter().filter(|ear| e.ears_back || !face.front || flicked(ear.0)) {
            if face.front {
                // Laid back, the tips no longer show over the head.
                clear(&mut out, x, y);
            } else {
                // Back along the head.
                let c = px(f, x, y);
                clear(&mut out, x, y);
                if !opaque(f, x.wrapping_sub(1), y + 1) {
                    set(&mut out, x.wrapping_sub(1), y + 1, [c[0], c[1], c[2]]);
                }
            }
        }
    }
    out
}

/// The strips drawn facing the viewer.
pub fn front_clip(c: Clip) -> bool {
    matches!(c, Clip::Sitting | Clip::Lick1)
}

// ---- building new pictures ---------------------------------------------------------------------

/// An empty frame.
pub fn blank() -> Frame {
    Frame { px: vec![0; CELL * CELL * 4] }
}

/// Moved by (`dx`, `dy`) pixels; what leaves the cell is lost.
pub fn shifted(f: &Frame, dx: i32, dy: i32) -> Frame {
    let mut out = blank();
    for y in 0..CELL {
        for x in 0..CELL {
            let (tx, ty) = (x as i32 + dx, y as i32 + dy);
            if (0..CELL as i32).contains(&tx) && (0..CELL as i32).contains(&ty) && opaque(f, x, y) {
                let c = px(f, x, y);
                set(&mut out, tx as usize, ty as usize, [c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// Upside down about row `axis` (row `axis` stays where it is).
pub fn flipped(f: &Frame, axis: usize) -> Frame {
    let mut out = blank();
    for y in 0..CELL {
        let ty = 2 * axis as i32 - y as i32;
        if !(0..CELL as i32).contains(&ty) {
            continue;
        }
        for x in 0..CELL {
            if opaque(f, x, y) {
                let c = px(f, x, y);
                set(&mut out, x, ty as usize, [c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// The pixels of `f` inside the rectangle (inclusive), the rest empty.
pub fn part(f: &Frame, x0: usize, y0: usize, x1: usize, y1: usize) -> Frame {
    let mut out = blank();
    for y in y0..=y1.min(CELL - 1) {
        for x in x0..=x1.min(CELL - 1) {
            if opaque(f, x, y) {
                let c = px(f, x, y);
                set(&mut out, x, y, [c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// `top` laid over `under`.
pub fn over(under: &Frame, top: &Frame) -> Frame {
    let mut out = Frame { px: under.px.clone() };
    for y in 0..CELL {
        for x in 0..CELL {
            if opaque(top, x, y) {
                let c = px(top, x, y);
                set(&mut out, x, y, [c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// Standing on the pack's ground row again: moved down so the lowest pixel is on row 31.
pub fn grounded(f: &Frame) -> Frame {
    match bounds(f) {
        Some((_, _, _, y1)) => shifted(f, 0, crate::sprites::FOOT.1 - 1 - y1 as i32),
        None => blank(),
    }
}

/// Columns `x0..=x1`, rows `y0..=y1` moved up by `dy` pixels (a paw lifted off the ground).
pub fn lift(f: &Frame, x0: usize, x1: usize, y0: usize, y1: usize, dy: usize) -> Frame {
    let mut out = Frame { px: f.px.clone() };
    for x in x0..=x1 {
        for y in y0..=y1 {
            clear(&mut out, x, y);
        }
        for y in y0..=y1 {
            if opaque(f, x, y) && y >= dy {
                let c = px(f, x, y);
                set(&mut out, x, y - dy, [c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// The facing-the-viewer head (from the top of the picture down to the chin) moved down by
/// `dy` rows (nodding off), and one half of it a row lower still for a curious tilt (`tilt` −1:
/// her right side, the left of the picture; 1 the other one).
pub fn head_moved(f: &Frame, face: &Face, dy: usize, tilt: i32) -> Frame {
    let (Some(&(ex, ey, _)), Some((_, y0, _, _))) = (face.eyes.first(), bounds(f)) else { return Frame { px: f.px.clone() } };
    let (x0, x1, chin) = (ex.saturating_sub(3), ex + 5, ey + 3);
    let mut out = Frame { px: f.px.clone() };
    let mut head = blank();
    for y in y0..=chin {
        for x in x0..=x1 {
            if opaque(f, x, y) {
                let c = px(f, x, y);
                set(&mut head, x, y, [c[0], c[1], c[2]]);
                // The chin row stays, so the neck has no gap.
                if y < chin {
                    clear(&mut out, x, y);
                }
            }
        }
    }
    let mid = ex + 1;
    let (l, r) = (dy as i32 + (tilt < 0) as i32, dy as i32 + (tilt > 0) as i32);
    let left = shifted(&part(&head, 0, 0, mid - 1, CELL - 1), 0, l);
    let right = shifted(&part(&head, mid, 0, CELL - 1, CELL - 1), 0, r);
    // The middle column (nose) goes with the lower half.
    let centre = shifted(&part(&head, mid, 0, mid, CELL - 1), 0, l.max(r));
    over(&over(&over(&out, &left), &right), &centre)
}

/// Her front paws in the side-on sitting picture, treading in turn (`step` 0 or 1): the
/// right-most run of pixels at the bottom is the front legs, two columns wide.
pub fn knead(side_sit: &Frame, step: usize) -> Frame {
    let Some((_, _, x1, ground)) = bounds(side_sit) else { return Frame { px: side_sit.px.clone() } };
    let front = (0..=x1).rev().find(|&x| opaque(side_sit, x, ground - 1)).unwrap_or(x1);
    let x = if step == 0 { front } else { front - 1 };
    lift(side_sit, x, x, ground - 3, ground, 1)
}

/// The tail of the facing-the-viewer sitting picture, swishing (`k` 0, 1 or 2): the end of it
/// stands up off the ground, near the tip (1) or further in (2).
pub fn sit_tail(f: &Frame, k: usize) -> Frame {
    let Some((_, _, _, ground)) = bounds(f) else { return Frame { px: f.px.clone() } };
    // The tail lies on the ground left of the body.
    let body = (0..CELL).find(|&x| opaque(f, x, ground - 2)).unwrap_or(0);
    let tail: Vec<usize> = (0..body).filter(|&x| opaque(f, x, ground)).collect();
    let mut out = Frame { px: f.px.clone() };
    if tail.len() <= k || k == 0 {
        return out;
    }
    // The last `k` pixels leave the ground and stand up over the next one.
    let colours: Vec<[u8; 3]> = tail[..k].iter().map(|&x| {
        let c = px(f, x, ground);
        [c[0], c[1], c[2]]
    }).collect();
    for &x in &tail[..k] {
        clear(&mut out, x, ground);
    }
    let at = tail[k];
    for (i, c) in colours.iter().rev().enumerate() {
        set(&mut out, at, ground - 1 - i, *c);
    }
    out
}

/// The facing-the-viewer sitting picture with the tail wrapped round the front paws: it no
/// longer lies on the ground beside her but along the bottom of the paws, the tip curled up at
/// the far side.
pub fn tail_wrapped(f: &Frame) -> Frame {
    let Some((_, _, _, ground)) = bounds(f) else { return Frame { px: f.px.clone() } };
    let body = (0..CELL).find(|&x| opaque(f, x, ground - 2)).unwrap_or(0);
    let right = (0..CELL).rev().find(|&x| opaque(f, x, ground)).unwrap_or(body);
    // The tail's own colours, from its root outwards.
    let mut tail: Vec<[u8; 3]> = (0..body).rev().filter(|&x| opaque(f, x, ground)).map(|x| {
        let c = px(f, x, ground);
        [c[0], c[1], c[2]]
    }).collect();
    if tail.is_empty() {
        return Frame { px: f.px.clone() };
    }
    let mut out = Frame { px: f.px.clone() };
    for y in ground - 1..=ground {
        for x in 0..body {
            clear(&mut out, x, y);
        }
    }
    // Along the bottom row from the root past the far paw, then the tip up.
    let main = tail[tail.len() / 2];
    let tip = *tail.last().unwrap_or(&main);
    tail.truncate(2);
    let mut x = body.saturating_sub(1);
    let mut i = 0;
    while x <= right {
        set(&mut out, x, ground, *tail.get(i).unwrap_or(&main));
        x += 1;
        i += 1;
    }
    set(&mut out, right + 1, ground, main);
    set(&mut out, right + 1, ground - 1, tip);
    out
}

/// The standing side-on picture (facing right) with the near front paw lifted `dy` rows off the
/// ground and, if `forward`, its foot pushed a pixel forward (shaking something off it).
pub fn paw_up(stand: &Frame, dy: usize, forward: bool) -> Frame {
    let Some((_, _, _, ground)) = bounds(stand) else { return Frame { px: stand.px.clone() } };
    // The front leg: the right-most run of pixels just above the ground.
    let row = ground - 1;
    let Some(b) = (0..CELL).rev().find(|&x| opaque(stand, x, row)) else { return Frame { px: stand.px.clone() } };
    let mut a = b;
    while a > 0 && opaque(stand, a - 1, row) {
        a -= 1;
    }
    let top = ground - 3;
    let mut out = lift(stand, a, b, top, ground, dy);
    if forward {
        // The bottom pixel of the paw kicks forward.
        let y = ground - dy;
        for x in (a..=b).rev() {
            if opaque(&out, x, y) {
                let c = px(&out, x, y);
                clear(&mut out, x, y);
                set(&mut out, x + 1, y, [c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// The standing side-on picture with the head shaken from side to side (`k` 0 or 1): the head
/// a column back or forward, the tips of the ears a column further still.
pub fn shaken(stand: &Frame, face: &Face, k: usize) -> Frame {
    let (Some(&(ex, ey, _)), Some((_, y0, _, _))) = (face.eyes.first(), bounds(stand)) else { return Frame { px: stand.px.clone() } };
    let (x0, chin) = (ex.saturating_sub(4), ey + 1);
    let dx = if k == 0 { -1 } else { 1 };
    let mut out = Frame { px: stand.px.clone() };
    for y in y0..chin {
        for x in x0..CELL {
            clear(&mut out, x, y);
        }
    }
    let ears = part(stand, x0, y0, CELL - 1, y0 + 1);
    let head = part(stand, x0, y0 + 2, CELL - 1, chin - 1);
    over(&over(&out, &shifted(&head, dx, 0)), &shifted(&ears, 2 * dx, 0))
}

/// The picture of her lying flat (facing right) with the paws moving: the front paws (the
/// bottom rows of the right third) `front` columns forward, the hind legs and tail (the bottom
/// row of the left third) `hind` columns, −1 back, 1 forward.
pub fn paddle(flat: &Frame, front: i32, hind: i32) -> Frame {
    let Some((x0, _, x1, y1)) = bounds(flat) else { return blank() };
    let third = (x1 - x0) / 3;
    let (fa, ha, top) = (x1 - third, x0 + third, y1 - 1);
    let mut out = Frame { px: flat.px.clone() };
    for y in top..=y1 {
        for x in fa..=x1 {
            clear(&mut out, x, y);
        }
    }
    for x in x0..=ha {
        clear(&mut out, x, y1);
    }
    let paws = shifted(&part(flat, fa, top, x1, y1), front, 0);
    let legs = shifted(&part(flat, x0, y1, ha, y1), hind, 0);
    over(&over(&out, &paws), &legs)
}

/// Where the scruff is in [`held`] pictures: the point the hand holds, on the pack's foot point
/// so that the picture hangs from it.
pub const SCRUFF: (usize, usize) = (crate::sprites::FOOT.0 as usize, crate::sprites::FOOT.1 as usize);

/// The colours a drawn picture names: those of the pack's first idle frame, in the order they
/// first appear row by row, before the coat's tint. Letters `0`–`9`, then `a`–`z`, pick them.
pub fn palette(f: &Frame) -> Vec<[u8; 3]> {
    let mut out: Vec<[u8; 3]> = Vec::new();
    for y in 0..CELL {
        for x in 0..CELL {
            let c = px(f, x, y);
            if c[3] > 0 && !out.contains(&[c[0], c[1], c[2]]) {
                out.push([c[0], c[1], c[2]]);
            }
        }
    }
    out
}

/// A picture drawn in `colours` (see [`palette`]): one letter per pixel, `.`
/// empty. Its point (`at`, in the picture) goes to `to` in the cell.
pub fn drawn(art: &[&str], colours: &[[u8; 3]], at: (usize, usize), to: (usize, usize)) -> Frame {
    let mut out = blank();
    for (y, row) in art.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            let i = match ch {
                b'0'..=b'9' => (ch - b'0') as usize,
                b'a'..=b'z' => (ch - b'a') as usize + 10,
                _ => continue,
            };
            if let Some(&c) = colours.get(i) {
                let (cx, cy) = (to.0 as i32 + x as i32 - at.0 as i32, to.1 as i32 + y as i32 - at.1 as i32);
                if (0..CELL as i32).contains(&cx) && (0..CELL as i32).contains(&cy) {
                    set(&mut out, cx as usize, cy as usize, c);
                }
            }
        }
    }
    out
}

/// Held up by the scruff, for each pack cat, in the colours of its idle picture: seen from the
/// side like her other pictures (facing right), the head up, the front legs dangling, the back
/// half hanging straight down with the hind legs a little drawn up, the tail hanging. The
/// scruff (where the hand holds her, behind the ears) is at [`HELD_SCRUFF`].
pub const HELD: [&[&str]; 6] = [
    // The red tabby.
    &[
        ".....0...",
        "....100..",
        "...21111.",
        "..322141.",
        "..312201.",
        ".1113005.",
        ".111110..",
        ".131116.6",
        ".311116.6",
        ".311116.6",
        ".311116.0",
        ".3111166.",
        ".3111166.",
        "..311111.",
        "..71178..",
        "..7..88..",
        "..9..80..",
        "..9......",
        "...9.....",
    ],
    // The black one.
    &[
        ".....0...",
        "....000..",
        "...00000.",
        "..000010.",
        "..000003.",
        ".0000000.",
        ".000000..",
        ".000002.2",
        ".200002.2",
        ".200002.2",
        ".200002.2",
        ".2000022.",
        ".2200022.",
        "..222222.",
        "..22244..",
        "..2..44..",
        "..5..42..",
        "..5......",
        "...5.....",
    ],
    // The Siamese.
    &[
        ".....0...",
        "....000..",
        "...00110.",
        "..001121.",
        "..011111.",
        ".0011114.",
        ".000011..",
        ".300001.1",
        ".300001.1",
        ".000001.1",
        ".000001.8",
        ".0000011.",
        ".0000011.",
        "..000000.",
        "..00055..",
        "..1..55..",
        "..6..58..",
        "..6......",
        "...7.....",
    ],
    // The hairless one.
    &[
        ".......0..",
        ".......10.",
        ".......110",
        "......21122",
        "......22232",
        ".....4222225",
        ".....422220",
        "....4442220",
        "....422221.1",
        "....422221.1",
        "....422221.1",
        "....422221.0",
        "....4222211.",
        "....4222211.",
        ".....422222.",
        ".....22266..",
        ".....2..66..",
        ".....4..67..",
        "......4.....",
    ],
    // The white one with patches.
    &[
        "...0...0..",
        "..010101..",
        ".0111111..",
        ".3104150..",
        ".1300100..",
        ".1131613..",
        ".1113331..",
        "22211111..",
        "2223311.7.",
        "2233311.7.",
        "3333311.7.",
        "3333311.9.",
        ".3333377..",
        ".3333377..",
        "..33333...",
        "..77399...",
        "..7..99...",
        "..8..93...",
        "..8.......",
        "...8......",
    ],
    // The grey tabby.
    &[
        ".....0...",
        "....000..",
        "...12000.",
        "..111230.",
        "..101124.",
        ".2005226.",
        ".200255..",
        ".020215.5",
        ".200215.5",
        ".020225.5",
        ".200215.6",
        ".2002255.",
        ".0200255.",
        "..200220.",
        "..77288..",
        "..7..88..",
        "..1..86..",
        "..1......",
        "...0.....",
    ],
];

/// Where the hand holds each of the [`HELD`] pictures: behind the ears.
pub const HELD_SCRUFF: [(usize, usize); 6] = [(4, 1), (4, 1), (4, 1), (6, 3), (2, 2), (4, 1)];

/// The picture of [`HELD`] for pack cat `cat` (0..5) in its `colours` (see [`palette`]), with the lower body swayed by `sway`
/// (−1, 0, 1) pixels, hung from [`SCRUFF`].
pub fn held(cat: usize, colours: &[[u8; 3]], sway: i32) -> Frame {
    let art = HELD[cat.min(5)];
    let still = drawn(art, colours, HELD_SCRUFF[cat.min(5)], SCRUFF);
    if sway == 0 {
        return still;
    }
    // Below the chest the body swings.
    let cut = SCRUFF.1 + 10;
    over(&part(&still, 0, 0, CELL - 1, cut), &shifted(&part(&still, 0, cut + 1, CELL - 1, CELL - 1), sway, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::{Sprites, Tint, FOOT};

    fn cats() -> Vec<Sprites> {
        (0..6).map(|cat| Sprites::load(Tint { cat, hue: 0.0, mul: [1.0; 3] }).unwrap()).collect()
    }

    fn diff(a: &Frame, b: &Frame) -> Vec<(usize, usize)> {
        (0..CELL * CELL).filter(|i| a.px[i * 4..i * 4 + 4] != b.px[i * 4..i * 4 + 4]).map(|i| (i % CELL, i / CELL)).collect()
    }

    #[test]
    fn every_cat_has_eyes_where_she_looks_at_you_from() {
        for (n, sp) in cats().iter().enumerate() {
            let front = sp.face(Clip::Sitting, 0);
            assert!(front.front && front.eyes.len() == 2, "cat {n}: {front:?}");
            assert!((2..=4).contains(&front.ears.len()), "cat {n}: {front:?}");
            for (clip, i) in [(Clip::Idle, 0), (Clip::Laying, 7), (Clip::Walk, 3), (Clip::Meow, 0)] {
                let f = sp.face(clip, i);
                assert!(!f.front && (1..=2).contains(&f.eyes.len()), "cat {n} {clip:?}: {f:?}");
            }
        }
    }

    #[test]
    fn expressions_change_only_the_face() {
        for (n, sp) in cats().iter().enumerate() {
            let plain = sp.frame(Clip::Sitting, 0);
            let face = sp.face(Clip::Sitting, 0);
            let (ex, ey, _) = face.eyes[0];
            for e in [
                Expr { shut: true, ..Expr::default() },
                Expr { mouth: 1, ..Expr::default() },
                Expr { mouth: 2, shut: true, ears_back: true, ..Expr::default() },
                Expr { tongue: true, ..Expr::default() },
                Expr { ears_back: true, ..Expr::default() },
            ] {
                let changed = diff(plain, &sp.expressed(Clip::Sitting, 0, e));
                assert!(!changed.is_empty(), "cat {n} {e:?}");
                for (x, y) in changed {
                    assert!(x + 3 >= ex && x <= ex + 5 && y + 5 >= ey && y <= ey + 4, "cat {n} {e:?}: ({x}, {y}) is not in the face");
                }
            }
            assert!(diff(plain, &sp.expressed(Clip::Sitting, 0, Expr::default())).is_empty());
        }
    }

    #[test]
    fn made_strips_stand_on_the_ground_and_differ_from_frame_to_frame() {
        for (n, sp) in cats().iter().enumerate() {
            for clip in [Clip::Knead, Clip::SitTail, Clip::Nod, Clip::Tilt] {
                let frames: Vec<&Frame> = (0..sp.len(clip)).map(|i| sp.frame(clip, i)).collect();
                for f in &frames {
                    let (_, _, _, y1) = bounds(f).expect("drawn");
                    assert_eq!(y1 as i32, FOOT.1 - 1, "cat {n} {clip:?}");
                }
                if frames.len() > 1 {
                    assert!(frames.windows(2).all(|w| !diff(w[0], w[1]).is_empty()), "cat {n} {clip:?}");
                }
            }
            // The head moves, the body stays.
            let sit = sp.frame(Clip::Sitting, 0);
            assert!(diff(sit, sp.frame(Clip::Nod, 0)).iter().all(|p| p.1 < 25), "cat {n}");
            // Kneading lifts one paw, nothing else.
            let side = sp.frame(crate::sprites::SIDE_SIT.0, crate::sprites::SIDE_SIT.1 + 1);
            assert!(diff(side, sp.frame(Clip::Knead, 0)).iter().all(|p| p.1 >= 27), "cat {n}");
        }
    }

    #[test]
    fn a_shaken_head_and_paddling_paws_keep_her_whole() {
        for (cat, sp) in cats().iter().enumerate() {
            let count = |f: &Frame| (0..CELL * CELL).filter(|&i| f.px[i * 4 + 3] > 0).count();
            let stand = sp.frame(Clip::Idle, 0);
            for k in 0..2 {
                let s = sp.frame(Clip::Shake, k);
                // The head moved, nothing got lost but what left at the edge of the head.
                assert_ne!(s.px, stand.px);
                assert!(count(s).abs_diff(count(stand)) < 8, "cat {cat}");
                assert_eq!(bounds(s).map(|b| b.3), bounds(stand).map(|b| b.3));
            }
            let flat = sp.frame(Clip::Sleep2, 0);
            for f in (0..4).map(|i| sp.frame(Clip::Flop, i)).chain((0..2).map(|i| sp.frame(Clip::Kick, i))) {
                assert!(count(f).abs_diff(count(flat)) < 6, "cat {cat}");
                assert_eq!(bounds(f).map(|b| b.3), bounds(flat).map(|b| b.3), "on the ground");
            }
            assert_ne!(sp.frame(Clip::Flop, 2).px, flat.px);
            assert_ne!(sp.frame(Clip::Kick, 0).px, sp.frame(Clip::Kick, 1).px);
        }
    }

    #[test]
    fn held_cats_hang_from_the_scruff_in_their_own_colours() {
        for (n, sp) in cats().iter().enumerate() {
            // Every letter of the drawing names one of the cat's colours.
            let colours = palette(sp.frame(Clip::Idle, 0));
            for row in HELD[n] {
                for ch in row.bytes().filter(|&c| c != b'.') {
                    let i = if ch.is_ascii_digit() { ch - b'0' } else { ch - b'a' + 10 } as usize;
                    assert!(i < colours.len(), "cat {n}: '{}'", ch as char);
                }
            }
            let still = sp.frame(Clip::Held, 1);
            let (x0, y0, x1, y1) = bounds(still).expect("drawn");
            // The scruff is the top of her, the rest hangs below it, about as tall as she
            // stands and narrow.
            assert!(opaque(still, SCRUFF.0, SCRUFF.1), "cat {n}");
            assert!(SCRUFF.1 - y0 <= 3 && y1 - SCRUFF.1 >= 15, "cat {n}");
            assert!(x1 - x0 <= 12, "cat {n}");
            // Swaying moves only what is below the chest, and only sideways.
            for i in [0, 2] {
                let d = diff(still, sp.frame(Clip::Held, i));
                assert!(!d.is_empty() && d.iter().all(|p| p.1 > SCRUFF.1 + 8), "cat {n}");
            }
        }
    }
}
