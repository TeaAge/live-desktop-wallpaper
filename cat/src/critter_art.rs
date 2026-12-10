//! The pixel pictures of the other animals, drawn for this project in the manner of the cats'
//! sprite pack: small, flat colours, a few tones each, no outlines, feet on the bottom row.
//! Every picture faces right. One letter is one pixel; `.` is empty.

use crate::sprites::{Frame, CELL, FOOT};

/// A picture: rows of letters, all the same length.
pub type Art = &'static [&'static str];

/// The colour of a letter.
fn colour(c: u8) -> Option<[u8; 3]> {
    Some(match c {
        // The hedgehog: spines from their shadow to their pale tips, face and paws.
        b'D' => [66, 47, 37],
        b'B' => [105, 76, 55],
        b'T' => [158, 124, 92],
        b'W' => [204, 177, 142],
        b'F' => [226, 194, 156],
        b'S' => [190, 151, 116],
        b'K' => [32, 23, 21],
        b'P' => [146, 98, 84],
        // The robin: back, wing, breast, belly, beak, legs.
        b'b' => [133, 101, 72],
        b'd' => [91, 68, 51],
        b'o' => [229, 108, 46],
        b'r' => [196, 82, 34],
        b'w' => [233, 224, 208],
        b'y' => [222, 168, 62],
        b'l' => [112, 78, 56],
        b'k' => [22, 17, 15],
        // The butterfly: dark wing edges, orange, a deeper inner orange, cream and blue spots,
        // the body.
        b'N' => [58, 38, 34],
        b'M' => [232, 124, 44],
        b'R' => [196, 84, 38],
        b'C' => [240, 222, 164],
        b'L' => [86, 122, 192],
        b'G' => [78, 62, 54],
        // The snail: the shell from its dark spiral to its light rim, the body and its shadow.
        b'h' => [96, 60, 40],
        b'j' => [156, 101, 60],
        b'q' => [208, 156, 98],
        b's' => [186, 170, 146],
        b'v' => [138, 124, 108],
        // The firefly: its light, the soft glow round it, its dark body.
        b'Y' => [238, 255, 150],
        b'i' => [168, 214, 92],
        b'e' => [70, 60, 46],
        // The ladybird: red, its shaded side, black spots, head and legs, the thin wings.
        b'A' => [214, 44, 36],
        b'E' => [156, 28, 28],
        b'O' => [26, 22, 22],
        b'Q' => [214, 206, 190],
        _ => return None,
    })
}

// ---- the hedgehog -----------------------------------------------------------------------------

pub const HEDGEHOG_WALK_A: Art = &[
    ".....WDBWD......",
    "...WDBTDBTDW....",
    "..DBTDBTDBTDW...",
    ".BTDBTDBTDBTDW..",
    "WDBTDBTDBTDBSF..",
    "BTDBTDBTDBSSFFF.",
    "DBTDBTDBTSFFKFF.",
    "DDBTDBBSSFFFFFKK",
    ".DDSSSSSSSSSSS..",
    "...PP.....PP....",
];

pub const HEDGEHOG_WALK_B: Art = &[
    ".....WDBWD......",
    "...WDBTDBTDW....",
    "..DBTDBTDBTDW...",
    ".BTDBTDBTDBTDW..",
    "WDBTDBTDBTDBSF..",
    "BTDBTDBTDBSSFFF.",
    "DBTDBTDBTSFFKFF.",
    "DDBTDBBSSFFFFFKK",
    ".DDSSSSSSSSSSS..",
    "..PP.PP.PP...PP.",
];

/// Nose down in the grass, sniffing.
pub const HEDGEHOG_SNIFF: Art = &[
    ".....WDBWD......",
    "...WDBTDBTDW....",
    "..DBTDBTDBTDW...",
    ".BTDBTDBTDBTDW..",
    "WDBTDBTDBTDBTD..",
    "BTDBTDBTDBTSSF..",
    "DBTDBTDBTDSFFFF.",
    "DDBTDBBSSSFFKFF.",
    ".DDSSSSSSSSFFFFK",
    "...PP.....PP..K.",
];

/// Rolled up: nothing but spines.
pub const HEDGEHOG_BALL: Art = &[
    "....W.T.W...",
    "..TDTBTDTBT.",
    ".WBTDTBTBTDW",
    ".DTBTBTDTBTB",
    "TBTDTBTBTDTD",
    "WDBTBTDTBTBW",
    ".BTDTBTBTDT.",
    ".DDBTDBTDBD.",
    "...DDDDDD...",
];

/// Still rolled up, the face peeking out again.
pub const HEDGEHOG_PEEK: Art = &[
    "....W.T.W....",
    "..TDTBTDTBT..",
    ".WBTDTBTBTDW.",
    ".DTBTBTDTBTB.",
    "TBTDTBTBTDTS.",
    "WDBTBTDTBTSFF",
    ".BTDTBTBTSFKF",
    ".DDBTDBTSFFFK",
    "...DDDDDSSS..",
];

// ---- the robin --------------------------------------------------------------------------------

pub const ROBIN_STAND: Art = &[
    "......bbb..",
    ".....bbbbb.",
    ".....bookoy",
    "....bbooooy",
    "..bbddooor.",
    ".bddddboor.",
    "bbdddbwwr..",
    "d...bwww...",
    ".....l.l...",
    ".....ll.ll.",
];

/// Head turned up a touch, looking about.
pub const ROBIN_LOOK: Art = &[
    "......bbb..",
    ".....bbkbyy",
    ".....boooo.",
    "....bboooo.",
    "..bbddooor.",
    ".bddddboor.",
    "bbdddbwwr..",
    "d...bwww...",
    ".....l.l...",
    ".....ll.ll.",
];

/// Pecking at something on the ground.
pub const ROBIN_PECK: Art = &[
    "d..........",
    "bd.........",
    ".bdbb......",
    "..bddbbb...",
    "..bddddbbb.",
    "...bdddbbbb",
    "....bwwooko",
    ".....wwooor",
    ".....l.l..y",
    "....ll.ll.y",
];

/// In the air between two hops, legs tucked.
pub const ROBIN_HOP: Art = &[
    "......bbb..",
    ".....bbbbb.",
    ".....bookoy",
    "....bbooooy",
    "..bbddooor.",
    ".bddddboor.",
    "bbdddbwwr..",
    "d...bwww...",
    ".....ll....",
];

pub const ROBIN_FLY_UP: Art = &[
    "....d........",
    "....dd.......",
    "....bdd......",
    ".....bdd.bbb.",
    ".....bddbbbbb",
    "d....bddbokoy",
    "bdbbbbddooooy",
    ".dbbbbbooor..",
    "....bwwwwr...",
];

pub const ROBIN_FLY_DOWN: Art = &[
    ".........bbb.",
    "........bbbbb",
    "d.......bokoy",
    "bdbbbbbboooyy",
    ".dbbdddbooor.",
    "....bddddor..",
    ".....bdddw...",
    ".....bdd.....",
    "......d......",
];

// ---- the butterfly ----------------------------------------------------------------------------

/// In the air, seen from the front: wings spread wide.
pub const BUTTERFLY_UP: Art = &[
    "....N.N....",
    ".NN..G..NN.",
    "NMMN.G.NMMN",
    "NMCMNGNMCMN",
    "NMMRMGMRMMN",
    ".NMMRGRMMN.",
    "..NMLGLMN..",
    "...NN.NN...",
];

/// In the air, seen from the front: wings clapped together over its back.
pub const BUTTERFLY_DOWN: Art = &[
    "....N.N....",
    "....NMN....",
    "...NMCMN...",
    "...NMRMN...",
    "...NMRMN...",
    "....NGN....",
    "....NLN....",
    ".....N.....",
];

/// Sitting, wings shut over its back (from the side).
pub const BUTTERFLY_SHUT: Art = &[
    "..NN.....",
    ".NMMN....",
    "NMCMMN...",
    "NMMRMN..N",
    ".NMMLN.N.",
    "..NNGGGG.",
    "...N.N.N.",
];

/// Sitting, wings opened in the sun.
pub const BUTTERFLY_OPEN: Art = &[
    "....N.N....",
    ".NN..G..NN.",
    "NMMN.G.NMMN",
    "NMCMNGNMCMN",
    "NMMRMGMRMMN",
    ".NMMRGRMMN.",
    "..NMLGLMN..",
    "...N.N.N...",
];

// ---- the snail --------------------------------------------------------------------------------

/// Gliding along, the feelers out.
pub const SNAIL_CRAWL_A: Art = &[
    "...........K..K...",
    "....hhhh...s..s...",
    "..hhjjjjh..s..s...",
    ".hjjqqqjjh.s.s....",
    ".hjqhhhqjh..ss....",
    "hjqhjqhqjh.sss....",
    "hjqqhhqjjhsssss...",
    ".hjjjjjjh.ssss....",
    "vssssssssssssssv..",
];

/// Stretched a little further, the next moment of the glide.
pub const SNAIL_CRAWL_B: Art = &[
    "............K..K..",
    "....hhhh....s..s..",
    "..hhjjjjh...s..s..",
    ".hjjqqqjjh..s.s...",
    ".hjqhhhqjh...ss...",
    "hjqhjqhqjh..sss...",
    "hjqqhhqjjhssssss..",
    ".hjjjjjjh.sssss...",
    "vvssssssssssssssv.",
];

/// Stopped, the feelers stretched up high.
pub const SNAIL_FEEL: Art = &[
    "............K..K..",
    "............s..s..",
    "....hhhh....s..s..",
    "..hhjjjjh...s.s...",
    ".hjjqqqjjh...ss...",
    ".hjqhhhqjh...ss...",
    "hjqhjqhqjh..sss...",
    "hjqqhhqjjhssssss..",
    ".hjjjjjjh.sssss...",
    "vssssssssssssssv..",
];

/// Pulled into its shell.
pub const SNAIL_SHELL: Art = &[
    "....hhhh..",
    "..hhjjjjh.",
    ".hjjqqqjjh",
    ".hjqhhhqjh",
    "hjqhjqhqjh",
    "hjqqhhqjjh",
    ".hjjjjjjh.",
    "..vvvvvv..",
];

/// Coming out again, the head first.
pub const SNAIL_PEEK: Art = &[
    "....hhhh.....",
    "..hhjjjjh....",
    ".hjjqqqjjh...",
    ".hjqhhhqjh...",
    "hjqhjqhqjh.K.",
    "hjqqhhqjjhss.",
    ".hjjjjjjh.sss",
    "..vvvvvvvsss.",
];

// ---- the firefly ------------------------------------------------------------------------------

/// Its light on, glowing round its tail; the head a dark speck in front.
pub const FIREFLY_GLOW: Art = &[
    "..ii...",
    ".iYYiek",
    "iYYYYi.",
    ".iYYi..",
    "..ii...",
];

/// Its light off: hardly more than a speck.
pub const FIREFLY_DARK: Art = &[
    ".......",
    "...eek.",
    "..ee...",
    ".......",
    ".......",
];

// ---- the ladybird -----------------------------------------------------------------------------

/// Crawling: the red dome with its spots, the head in front, three legs.
pub const LADYBIRD_A: Art = &[
    "..AAAA...",
    ".AAOAAA..",
    "AOAAAOAOO",
    "EEAAEAEOO",
    ".O.O.O...",
];

/// The next step.
pub const LADYBIRD_B: Art = &[
    "..AAAA...",
    ".AAOAAA..",
    "AOAAAOAOO",
    "EEAAEAEOO",
    "..O.O.O..",
];

/// In the air, the wings up.
pub const LADYBIRD_FLY_A: Art = &[
    "QQ...QQ..",
    "..AAAA...",
    ".AAOAAA..",
    "AOAAAOAOO",
    "EEAAEAEOO",
];

/// In the air, the wings out.
pub const LADYBIRD_FLY_B: Art = &[
    ".........",
    "QQAAAAQQ.",
    ".AAOAAA..",
    "AOAAAOAOO",
    "EEAAEAEOO",
];

/// Every picture, with a name, for tests and previews.
pub const ALL: [(&str, Art); 26] = [
    ("hedgehog walk", HEDGEHOG_WALK_A),
    ("hedgehog step", HEDGEHOG_WALK_B),
    ("hedgehog sniff", HEDGEHOG_SNIFF),
    ("hedgehog ball", HEDGEHOG_BALL),
    ("hedgehog peek", HEDGEHOG_PEEK),
    ("robin", ROBIN_STAND),
    ("robin look", ROBIN_LOOK),
    ("robin peck", ROBIN_PECK),
    ("robin hop", ROBIN_HOP),
    ("robin wings up", ROBIN_FLY_UP),
    ("robin wings down", ROBIN_FLY_DOWN),
    ("butterfly wings up", BUTTERFLY_UP),
    ("butterfly wings down", BUTTERFLY_DOWN),
    ("butterfly shut", BUTTERFLY_SHUT),
    ("butterfly open", BUTTERFLY_OPEN),
    ("snail", SNAIL_CRAWL_A),
    ("snail glide", SNAIL_CRAWL_B),
    ("snail feelers", SNAIL_FEEL),
    ("snail shell", SNAIL_SHELL),
    ("snail peek", SNAIL_PEEK),
    ("firefly", FIREFLY_GLOW),
    ("firefly dark", FIREFLY_DARK),
    ("ladybird", LADYBIRD_A),
    ("ladybird step", LADYBIRD_B),
    ("ladybird wings up", LADYBIRD_FLY_A),
    ("ladybird wings out", LADYBIRD_FLY_B),
];

/// The picture as a frame of the cats' size, standing on their foot point, so that it is
/// composed, lit and shadowed exactly like them.
pub fn frame(art: Art) -> Frame {
    let mut px = vec![0u8; CELL * CELL * 4];
    let w = art.iter().map(|r| r.len()).max().unwrap_or(0);
    let (x0, y0) = (FOOT.0 as usize - w / 2, FOOT.1 as usize - art.len());
    for (y, row) in art.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            if let Some(rgb) = colour(c) {
                px[((y0 + y) * CELL + x0 + x) * 4..][..4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
    Frame { px }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_is_a_proper_rectangle_of_known_colours() {
        for (name, art) in ALL {
            assert!(art.iter().all(|r| r.len() == art[0].len()), "{name}: rows differ in length");
            assert!(art.iter().all(|r| r.bytes().all(|c| c == b'.' || colour(c).is_some())), "{name}: unknown letter");
            assert!(art.len() < FOOT.1 as usize && art[0].len() < 2 * FOOT.0 as usize, "{name}: too big");
            let f = frame(art);
            let drawn = f.px.chunks_exact(4).filter(|p| p[3] > 0).count();
            // Something to see; a firefly is meant to be a speck.
            let least = if name.starts_with("firefly") || name.starts_with("ladybird") { 4 } else { 25 };
            assert!(drawn > least, "{name}: {drawn}");
        }
    }
}
