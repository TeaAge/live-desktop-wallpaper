//! From skeleton to picture: projects the joints into the screen, splits the body into
//! layers by depth (far legs, far ear, body and head, near legs, tail) and places the face
//! (eyes, nose, mouth, whiskers, inner ears) in 3D, so the same head works in profile, in
//! three-quarter view and looking straight at you.

use crate::coat::{Coat, Region};
use crate::math::*;
use crate::raster::{Decal, HeadFrame, Layer, Prim, Scene, Shadow, Stroke, Style};
use crate::rig::{is_front, Anatomy, Pose, Skeleton, TAIL_N};

/// Where and how the cat is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// Screen position (pixels) of the cat frame's origin, the ground below the body.
    pub pos: V2,
    /// Pixels per centimetre.
    pub scale: f32,
    /// Facing: 0 right, π/2 towards the viewer, π left, −π/2 away.
    pub yaw: f32,
    /// Whole-body tilt (+ nose up), around the body's centre.
    pub pitch: f32,
    /// Screen y of the surface below (for the shadow), if any.
    pub ground: Option<f32>,
}

/// View rotation of the cat frame.
pub fn view_rot(pl: &Placement) -> M3 {
    M3::yaw(pl.yaw).mul(&M3::pitch(pl.pitch))
}

const PIVOT: V3 = v3(0.0, 15.0, 0.0);

/// Project a point of the cat frame: screen position and depth (larger = nearer).
pub fn project(pl: &Placement, r: &M3, p: V3) -> (V2, f32) {
    let q = r.apply(p - PIVOT) + PIVOT;
    (v2(pl.pos.x + q.x * pl.scale, pl.pos.y - q.y * pl.scale), q.z)
}

/// The point of the cat frame that projects to the screen point `p` at view depth `depth`
/// (cm, towards the viewer).
pub fn unproject(pl: &Placement, r: &M3, p: V2, depth: f32) -> V3 {
    let q = v3((p.x - pl.pos.x) / pl.scale, -(p.y - pl.pos.y) / pl.scale, depth) - PIVOT;
    // Inverse rotation: the transpose.
    r.r[0] * q.x + r.r[1] * q.y + r.r[2] * q.z + PIVOT
}

/// Direction to the viewer in the cat frame.
pub fn camera_dir(r: &M3) -> V3 {
    r.r[2]
}

/// Head geometry in head coordinates (cm, x forward, y up, z right).
mod face {
    use crate::math::*;
    pub const CRANIUM: (V3, f32) = (v3(-0.3, 0.35, 0.0), 4.4);
    pub const CHEEKS: (V3, f32) = (v3(1.0, -0.95, 1.85), 3.05);
    pub const MUZZLE: (V3, f32) = (v3(3.35, -1.3, 0.0), 1.75);
    pub const PADS: (V3, f32) = (v3(3.3, -1.45, 0.95), 1.35);
    pub const CHIN: (V3, f32) = (v3(2.55, -2.45, 0.0), 1.15);
    pub const BRIDGE: (V3, f32, V3, f32) = (v3(1.6, 1.25, 0.0), 2.4, v3(3.9, -0.35, 0.0), 1.15);
    pub const EYE: V3 = v3(2.85, 0.85, 1.72);
    pub const EYE_NORMAL: V3 = v3(0.8, 0.12, 0.58);
    pub const NOSE: V3 = v3(4.75, -0.5, 0.0);
    pub const EAR_FRONT: V3 = v3(0.9, 3.3, 1.5);
    pub const EAR_BACK: V3 = v3(-2.5, 2.8, 2.95);
    pub const EAR_TIP: V3 = v3(-0.9, 7.7, 3.3);
}

fn rgb_scale(c: [f32; 3], f: f32) -> [f32; 3] {
    [c[0] * f, c[1] * f, c[2] * f]
}

/// Build the frame. Coordinates of the result are screen pixels.
pub fn build(pose: &Pose, sk: &Skeleton, an: &Anatomy, coat: &Coat, pl: &Placement, seed: u32) -> Scene {
    let r = view_rot(pl);
    let s = pl.scale;
    let pj = |p: V3| project(pl, &r, p);
    // Which side faces the viewer: +1 the cat's right, −1 its left.
    let near = if r.apply(v3(0.0, 0.0, 1.0)).z >= 0.0 { 1.0 } else { -1.0 };
    let up_screen = {
        let u = r.apply(sk.up);
        v2(u.x, -u.y)
    };
    let dorsal_of = |a: V2, b: V2, upv: V2| -> f32 {
        let e = (b - a).norm();
        let n = e.perp();
        if (-n).dot(upv) >= 0.0 {
            1.0
        } else {
            -1.0
        }
    };
    let fluff = an.fluff;
    let mut layers: Vec<Layer> = Vec::new();

    // ---- body (and head, unless the head is in front of the body) -------------------------
    let mut body = Layer::new(0.0, 2.3 * s);
    body.fuzz = 0.42 * s * fluff;
    body.shadow = 0.0;
    let us = [0.0, 9.0, 13.0, 20.0, 30.0];
    let bp: Vec<(V2, f32, f32)> = sk.body.iter().map(|(c, rad)| {
        let (p, z) = pj(*c);
        (p, rad * s, z)
    }).collect();
    for (i, j) in [(0usize, 1usize), (1, 3), (3, 4)] {
        let d = dorsal_of(bp[i].0, bp[j].0, up_screen);
        body.prims.push(Prim::cone(bp[i].0, bp[j].0, bp[i].1, bp[j].1, Region::Body, us[i], us[j], d));
    }
    {
        let d = dorsal_of(bp[1].0, bp[3].0, up_screen);
        body.prims.push(Prim::cone(bp[2].0, bp[2].0, bp[2].1, bp[2].1, Region::Body, us[2], us[2], d));
    }
    let (n0, _) = pj(sk.neck[0].0);
    let (n1, _) = pj(sk.neck[1].0);
    body.prims.push(Prim::cone(n0, n1, sk.neck[0].1 * s, sk.neck[1].1 * s, Region::Body, 33.0, 40.0, dorsal_of(n0, n1, up_screen)));
    body.depth = bp.iter().map(|b| b.2).sum::<f32>() / bp.len() as f32;

    // ---- head -------------------------------------------------------------------------------
    let hs = sk.head_scale;
    let hrot = r.mul(&sk.head_rot); // head coordinates → view
    let hp = |q: V3| -> (V2, f32) { pj(sk.head + sk.head_rot.apply(q * hs)) };
    let mut head = Layer::new(0.0, 0.9 * s);
    head.fuzz = 0.28 * s * fluff;
    head.shadow = 0.25;
    let ball = |l: &mut Layer, c: V3, rad: f32, region: Region| {
        let (p, _) = hp(c);
        l.prims.push(Prim::ball(p, rad * hs * s, region, 48.0));
    };
    ball(&mut head, face::CRANIUM.0, face::CRANIUM.1, Region::Head);
    for side in [-1.0, 1.0] {
        let c = face::CHEEKS.0;
        ball(&mut head, v3(c.x, c.y, c.z * side), face::CHEEKS.1, Region::Head);
        let pd = face::PADS.0;
        ball(&mut head, v3(pd.x, pd.y, pd.z * side), face::PADS.1, Region::Head);
    }
    ball(&mut head, face::MUZZLE.0, face::MUZZLE.1, Region::Head);
    let jaw = pose.mouth * 1.1;
    ball(&mut head, face::CHIN.0 - v3(0.25 * pose.mouth, jaw, 0.0), face::CHIN.1, Region::Head);
    {
        let (a, _) = hp(face::BRIDGE.0);
        let (b, _) = hp(face::BRIDGE.2);
        head.prims.push(Prim::cone(a, b, face::BRIDGE.1 * hs * s, face::BRIDGE.3 * hs * s, Region::Head, 48.0, 50.0, 1.0));
    }
    let (hc, hz) = pj(sk.head);
    head.depth = hz;
    let to_head = {
        // Inverse of a rotation is its transpose.
        let m = hrot;
        M3 { r: [v3(m.r[0].x, m.r[1].x, m.r[2].x), v3(m.r[0].y, m.r[1].y, m.r[2].y), v3(m.r[0].z, m.r[1].z, m.r[2].z)] }
    };
    let head_frame = HeadFrame { center: hc, scale: s * hs, radius: face::CRANIUM.1 * hs * s * 1.15, to_head };

    // Ears: the near one with the head, the far one behind it.
    let mut far_ear = Layer::new(hz - 3.0, 0.5 * s);
    far_ear.shade = 0.8;
    far_ear.fuzz = 0.2 * s * fluff;
    far_ear.shadow = 0.0;
    for (idx, side) in [(0usize, -1.0f32), (1, 1.0)] {
        let e = pose.ears[idx];
        let ear_scale = an.ears;
        let mirror = |v: V3| v3(v.x, v.y, v.z * side);
        let front = mirror(face::EAR_FRONT);
        let back = mirror(face::EAR_BACK);
        let base = (front + back) * 0.5;
        let mut tip = mirror(face::EAR_TIP);
        // Turn the opening sideways/back around the ear's own vertical axis.
        let turn = M3::yaw(-e.turn * side * 0.9);
        let rot = |v: V3| -> V3 { turn.apply(v - base) + base };
        let front = rot(front);
        let back = rot(back);
        tip = rot(tip);
        // Tilt forward/back, flatten outwards and down.
        let tip_rel = tip - base;
        let tilt = M3::pitch(-e.tilt);
        let flat = M3::roll(-e.flat * 1.2 * side);
        let tip = base + flat.apply(tilt.apply(tip_rel)) * ear_scale;
        let front = base + (front - base) * ear_scale;
        let back = base + (back - base) * ear_scale;
        let (pf, zf) = hp(front);
        let (pb, _) = hp(back);
        let (pt, zt) = hp(tip);
        let ear_depth = (zf + zt) * 0.5;
        let is_near = (side > 0.0) == (near > 0.0);
        let round = 0.45 * s;
        let prim = Prim { a: pf, b: pt, ra: round, rb: round, tri: Some([pf, pb, pt]), region: Region::Ear, ua: 0.0, ub: 1.0, dorsal: 1.0, fade_a: 1.0, fade_b: 1.0 };
        // Inner ear: visible when the opening faces the viewer.
        let opening = hrot.apply(turn.apply(mirror(v3(0.75, 0.15, 0.55))).norm());
        let inner_a = clamp01(opening.z * 1.6 + 0.1);
        let shrink = |p: V2, c: V2, f: f32| c + (p - c) * f;
        let cen = (pf + pb + pt) * (1.0 / 3.0);
        let inner = Decal::Tri { pts: [shrink(pf, cen, 0.55), shrink(pb, cen, 0.5), shrink(pt, cen, 0.6) + (cen - pt) * 0.08], round: 0.3 * s, color: coat.pink, alpha: inner_a * 0.9 };
        if is_near {
            head.prims.push(prim);
            head.decals.push(inner);
        } else {
            far_ear.prims.push(prim);
            far_ear.decals.push(inner);
            far_ear.depth = ear_depth.min(hz - 0.5);
        }
    }

    // Eyes.
    for (idx, side) in [(0usize, -1.0f32), (1, 1.0)] {
        let c = v3(face::EYE.x, face::EYE.y, face::EYE.z * side);
        let nrm = v3(face::EYE_NORMAL.x, face::EYE_NORMAL.y, face::EYE_NORMAL.z * side).norm();
        let nv = hrot.apply(nrm);
        let vis = smoothstep(-0.12, 0.25, nv.z);
        if vis <= 0.01 {
            continue;
        }
        // Tangents of the eye: horizontal (inner → outer corner) and vertical.
        let th = v3(0.0, 1.0, 0.0).cross(nrm).norm() * -side;
        let tv = nrm.cross(th * -side).norm();
        let thv = hrot.apply(th);
        let tvv = hrot.apply(tv);
        let size = an.eyes * hs;
        let half_w = 0.98 * size * s * v2(thv.x, thv.y).len();
        let half_h = 0.74 * size * s * v2(tvv.x, tvv.y).len().max(0.3);
        let axis = v2(thv.x, -thv.y).norm();
        let (ec, _) = hp(c);
        let g = pose.gaze.norm();
        let gaze = v2(g.dot(th), g.dot(tv) * 1.0) * 1.6;
        head.decals.push(Decal::Eye {
            center: ec,
            axis,
            half: v2(half_w.max(0.6), half_h.max(0.6)),
            open: pose.eyes[idx],
            pupil: pose.pupil,
            gaze: v2(gaze.x.clamp(-1.0, 1.0), gaze.y.clamp(-1.0, 1.0)),
            iris: coat.eye,
            alpha: vis,
        });
    }

    // Nose, mouth.
    {
        let fwd = hrot.apply(v3(1.0, 0.0, 0.0));
        let front_vis = smoothstep(0.05, 0.6, fwd.z.abs());
        let (tip, _) = hp(face::NOSE);
        let (l, _) = hp(face::NOSE + v3(-0.2, 0.3, -0.62));
        let (rr, _) = hp(face::NOSE + v3(-0.2, 0.3, 0.62));
        let (b, _) = hp(face::NOSE + v3(-0.05, -0.55, 0.0));
        head.decals.push(Decal::Tri { pts: [l, rr, b], round: 0.25 * s, color: coat.nose, alpha: front_vis });
        // In profile: the nose leather is a small rounded tip.
        head.decals.push(Decal::Ellipse { center: tip + (b - tip) * 0.4, axis: v2(1.0, 0.0), half: v2(0.42 * s * hs, 0.36 * s * hs), color: coat.nose, alpha: 1.0 - front_vis });
        let dark = rgb_scale(coat.mark, 0.55);
        let line_w = (0.22 * s).max(0.8);
        let (m0, _) = hp(v3(4.5, -1.15, 0.0));
        let (m1, _) = hp(v3(4.2, -1.95 - jaw * 0.3, 0.0));
        head.decals.push(Decal::Line { a: m0, c: (m0 + m1) * 0.5, b: m1, width: line_w, color: dark, alpha: 0.75 * front_vis });
        for side in [-1.0, 1.0] {
            let (e, _) = hp(v3(3.2, -2.05, 1.05 * side));
            let (cc, _) = hp(v3(3.9, -2.3, 0.55 * side));
            head.decals.push(Decal::Line { a: m1, c: cc, b: e, width: line_w, color: dark, alpha: 0.7 * front_vis });
        }
        if pose.mouth > 0.04 {
            let (mc, _) = hp(v3(3.7, -2.0 - jaw * 0.45, 0.0));
            let open = pose.mouth;
            let wide = 0.9 + 0.5 * front_vis;
            head.decals.push(Decal::Ellipse { center: mc, axis: v2(1.0, 0.0), half: v2(0.8 * s * hs * wide, (0.25 + 0.75 * open) * s * hs), color: [0.18, 0.06, 0.07], alpha: clamp01(open * 4.0) });
            if pose.tongue > 0.02 {
                let (tc, _) = hp(v3(3.9 + pose.tongue * 0.9, -2.35 - jaw * 0.6, 0.0));
                head.decals.push(Decal::Ellipse { center: tc, axis: v2(1.0, 0.0), half: v2((0.45 + 0.4 * pose.tongue) * s * hs, 0.42 * s * hs), color: coat.pink, alpha: clamp01(pose.tongue * 3.0) });
            }
            if open > 0.5 {
                for side in [-1.0, 1.0] {
                    let (f0, _) = hp(v3(4.05, -1.55, 0.45 * side));
                    let (f1, _) = hp(v3(3.95, -2.15, 0.4 * side));
                    head.decals.push(Decal::Line { a: f0, c: (f0 + f1) * 0.5, b: f1, width: (0.32 * s).max(0.8), color: [0.97, 0.96, 0.92], alpha: clamp01((open - 0.5) * 3.0) });
                }
            }
        }
        // Whiskers.
        let wc = [0.93, 0.92, 0.88];
        for side in [-1.0f32, 1.0] {
            let fwd_side = hrot.apply(v3(0.0, 0.0, side)).z;
            let alpha = 0.55 * (0.45 + 0.55 * clamp01(fwd_side + 0.6));
            for k in 0..4 {
                let kf = k as f32;
                let root = v3(3.55, -1.25 - kf * 0.22, 1.05 * side);
                let ang = -0.25 + kf * 0.17 - pose.whiskers * 0.35;
                let dir = v3(0.55 + pose.whiskers * 0.4, -ang, side * 0.85).norm();
                let len = 5.4 - kf * 0.35;
                let tip = root + dir * len;
                let mid = (root + tip) * 0.5 + v3(0.0, -0.55, 0.0);
                let (a, _) = hp(root);
                let (cc, _) = hp(mid);
                let (b, _) = hp(tip);
                head.strokes.push(Stroke { a, c: cc, b, width: (0.16 * s).max(0.7), color: wc, alpha });
            }
        }
    }

    // ---- legs -------------------------------------------------------------------------------
    let mut near_legs = Layer::new(0.0, 0.55 * s);
    near_legs.fuzz = 0.22 * s * fluff;
    near_legs.shadow = 0.45;
    let mut far_legs = Layer::new(0.0, 0.55 * s);
    far_legs.fuzz = 0.18 * s * fluff;
    far_legs.shade = 0.72;
    far_legs.shadow = 0.0;
    let (mut zn, mut nn, mut zf, mut nf) = (0.0, 0, 0.0, 0);
    for leg in 0..4 {
        let j = sk.legs[leg];
        let rad = sk.leg_r[leg];
        let pts: Vec<(V2, f32)> = j.iter().map(|&q| pj(q)).collect();
        let z = pts.iter().map(|p| p.1).sum::<f32>() / 4.0;
        let is_near = (crate::rig::leg_side(leg) > 0.0) == (near > 0.0);
        let region = if is_front(leg) { Region::FrontLeg } else { Region::HindLeg };
        let l = if is_near { &mut near_legs } else { &mut far_legs };
        let len = |a: usize, b: usize| (j[a] - j[b]).len();
        let u3 = 0.0;
        let u2 = len(2, 3);
        let u1 = u2 + len(1, 2);
        let u0 = u1 + len(0, 1);
        let dorsal = |a: V2, b: V2| {
            // The front of the leg counts as "outside".
            let e = (b - a).norm();
            let fwd = { let f = r.apply(v3(1.0, 0.0, 0.0)); v2(f.x, -f.y) };
            if (-e.perp()).dot(fwd) >= 0.0 { 1.0 } else { -1.0 }
        };
        let fade_top = if is_near { 0.0 } else { 1.0 };
        l.prims.push(Prim::cone(pts[0].0, pts[1].0, rad[0] * s, rad[1] * s, region, u0, u1, dorsal(pts[0].0, pts[1].0)).fade(fade_top, 1.0));
        l.prims.push(Prim::cone(pts[1].0, pts[2].0, rad[1] * s, rad[2] * s, region, u1, u2, dorsal(pts[1].0, pts[2].0)));
        // Paw: a little longer than the foot bone, toes forward.
        let toe_dir = {
            let f = r.apply(v3(1.0, 0.0, 0.0) + v3(0.0, -pose.paw_curl[leg] * 0.6, 0.0));
            v2(f.x, -f.y)
        };
        let paw_end = pts[3].0 + toe_dir * (0.9 * s);
        l.prims.push(Prim::cone(pts[2].0, pts[3].0, rad[2] * s, rad[3] * s, region, u2, u3, dorsal(pts[2].0, pts[3].0)));
        l.prims.push(Prim::cone(pts[3].0, paw_end, rad[3] * s, rad[3] * 0.82 * s, region, u3, u3, 1.0));
        if is_near {
            zn += z;
            nn += 1;
        } else {
            zf += z;
            nf += 1;
        }
    }
    near_legs.depth = if nn > 0 { zn / nn as f32 } else { 5.0 };
    far_legs.depth = if nf > 0 { zf / nf as f32 } else { -5.0 };
    // Legs always sit in front of / behind the trunk.
    near_legs.depth = near_legs.depth.max(body.depth + 0.5);
    far_legs.depth = far_legs.depth.min(body.depth - 0.5);

    // ---- tail -------------------------------------------------------------------------------
    let mut tail = Layer::new(0.0, 0.5 * s);
    tail.fuzz = 0.55 * s * fluff * (1.0 + pose.tail_puff);
    tail.shadow = 0.3;
    let tp: Vec<(V2, f32)> = sk.tail.iter().map(|&q| pj(q)).collect();
    let mut tz = 0.0;
    for i in 0..TAIL_N - 1 {
        let ua = -(i as f32) * 2.9 * an.tail;
        let ub = -((i + 1) as f32) * 2.9 * an.tail;
        let d = dorsal_of(tp[i].0, tp[i + 1].0, up_screen);
        let fade_a = if i == 0 { 0.55 } else { 1.0 };
        tail.prims.push(Prim::cone(tp[i].0, tp[i + 1].0, sk.tail_r[i] * s, sk.tail_r[i + 1] * s, Region::Tail, ua, ub, d).fade(fade_a, 1.0));
        tz += tp[i + 1].1;
    }
    tail.depth = tz / (TAIL_N - 1) as f32;

    // The head melts into the body unless it is clearly in front of it (grooming the flank).
    let head_in_front = hz > body.depth + 4.0;
    if head_in_front {
        head.depth = head.depth.max(body.depth + 0.6);
        layers.push(head);
    } else {
        // Head parts join the body layer; its decals and whiskers come along.
        let k_head = head.k;
        let _ = k_head;
        body.prims.extend(head.prims);
        body.decals.extend(head.decals);
        body.strokes.extend(head.strokes);
    }
    layers.push(body);
    layers.push(far_ear);
    layers.push(near_legs);
    layers.push(far_legs);
    layers.push(tail);

    // ---- shadow on the ground ---------------------------------------------------------------
    let mut shadows = Vec::new();
    if let Some(gy) = pl.ground {
        let (hipp, _) = pj(sk.body[0].0);
        let (chp, _) = pj(sk.body[4].0);
        let height = (gy - pl.pos.y).abs() / s; // cm above the ground
        let fade = smoothstep(80.0, 0.0, height);
        let cx = (hipp.x + chp.x) * 0.5;
        let half_x = ((hipp.x - chp.x).abs() * 0.5 + 6.0 * s).max(8.0 * s);
        shadows.push(Shadow { center: v2(cx, gy), half: v2(half_x * (1.0 + height * 0.01), 1.6 * s + height * 0.02 * s), alpha: 0.3 * fade });
    }

    Scene { style: Style::Fur, layers, shadows, head: Some(head_frame), coat: *coat, seed, light: v3(-0.35, 0.8, 0.55).norm(), puff: pose.puff, scale: s }
}

/// Bounding box (min, max) of everything in the scene, in pixels.
pub fn bounds(scene: &Scene) -> (V2, V2) {
    let mut lo = v2(f32::MAX, f32::MAX);
    let mut hi = v2(f32::MIN, f32::MIN);
    let mut add = |p: V2, r: f32| {
        lo = v2(lo.x.min(p.x - r), lo.y.min(p.y - r));
        hi = v2(hi.x.max(p.x + r), hi.y.max(p.y + r));
    };
    for l in &scene.layers {
        let pad = l.fuzz * 2.5 + l.k * 0.5 + 2.0;
        for p in &l.prims {
            if let Some(t) = p.tri {
                for c in t {
                    add(c, p.ra + pad);
                }
            } else {
                add(p.a, p.ra + pad);
                add(p.b, p.rb + pad);
            }
        }
        for s in &l.strokes {
            add(s.a, 2.0);
            add(s.b, 2.0);
            add(s.c, 2.0);
        }
    }
    for s in &scene.shadows {
        add(s.center, s.half.x.max(s.half.y) * 1.3);
    }
    (lo, hi)
}

/// Move everything by `d` pixels.
pub fn translate(scene: &mut Scene, d: V2) {
    for l in scene.layers.iter_mut() {
        for p in l.prims.iter_mut() {
            p.a += d;
            p.b += d;
            if let Some(t) = p.tri.as_mut() {
                for c in t.iter_mut() {
                    *c += d;
                }
            }
        }
        for dec in l.decals.iter_mut() {
            match dec {
                Decal::Eye { center, .. } | Decal::Ellipse { center, .. } => *center += d,
                Decal::Tri { pts, .. } => {
                    for c in pts.iter_mut() {
                        *c += d;
                    }
                }
                Decal::Line { a, c, b, .. } => {
                    *a += d;
                    *b += d;
                    *c += d;
                }
            }
        }
        for s in l.strokes.iter_mut() {
            s.a += d;
            s.b += d;
            s.c += d;
        }
    }
    for s in scene.shadows.iter_mut() {
        s.center += d;
    }
    if let Some(h) = scene.head.as_mut() {
        h.center += d;
    }
}
