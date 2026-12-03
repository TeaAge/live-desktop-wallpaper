//! cargo run -p windmill-cat --example one -- out.png pose yaw scale coat [pitch]
use windmill_cat::coat::COATS;
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = a[1].clone();
    let pose = match a[2].as_str() { "sit" => Pose::sit(), "loaf" => Pose::loaf(), "curl" => Pose::curl(), "side" => Pose::side(), _ => Pose::stand() };
    let yaw: f32 = a[3].parse().unwrap();
    let scale: f32 = a[4].parse().unwrap();
    let coat: usize = a[5].parse().unwrap();
    let an = Anatomy::default();
    let sk = Skeleton::build(&pose, &an);
    let pl = Placement { pos: v2(0.0, 0.0), scale, yaw, pitch: 0.0, ground: Some(0.0) };
    let mut scene = model::build(&pose, &sk, &an, &COATS[coat], &pl, 7);
    let (lo, hi) = model::bounds(&scene);
    model::translate(&mut scene, -lo);
    let (w, h) = ((hi.x - lo.x).ceil() as usize + 1, (hi.y - lo.y).ceil() as usize + 1);
    let mut img = Image::default();
    Raster::default().render(&scene, &mut img, w, h);
    // over light grey
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in img.px.chunks_exact(4) {
        let a = p[3] as u32;
        let bg = 225u32;
        rgba.extend_from_slice(&[(p[2] as u32 + bg * (255 - a) / 255) as u8, (p[1] as u32 + bg * (255 - a) / 255) as u8, (p[0] as u32 + bg * (255 - a) / 255) as u8, 255]);
    }
    std::fs::write(out, windmill_cat::png::encode_rgba(w, h, &rgba)).unwrap();
}
