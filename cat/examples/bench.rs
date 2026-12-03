use windmill_cat::coat::COATS;
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

fn main() {
    let an = Anatomy::default();
    let mut ras = Raster::default();
    let mut img = Image::default();
    for (name, pose) in [("stand", Pose::stand()), ("sit", Pose::sit()), ("curl", Pose::curl())] {
        for scale in [2.4f32, 4.0] {
            let n = 200;
            let t = std::time::Instant::now();
            let mut px = 0;
            for i in 0..n {
                let sk = Skeleton::build(&pose, &an);
                let pl = Placement { pos: v2(0.0, 0.0), scale, yaw: 0.3 * (i as f32 * 0.01).sin(), pitch: 0.0, ground: Some(0.0) };
                let mut scene = model::build(&pose, &sk, &an, &COATS[0], &pl, 7);
                let (lo, hi) = model::bounds(&scene);
                model::translate(&mut scene, -lo);
                let (w, h) = ((hi.x - lo.x).ceil() as usize + 1, (hi.y - lo.y).ceil() as usize + 1);
                px = w * h;
                ras.render(&scene, &mut img, w, h);
            }
            println!("{name} scale {scale}: {:.3} ms/frame ({} px)", t.elapsed().as_secs_f64() * 1000.0 / n as f64, px);
        }
    }
}
