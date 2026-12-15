//! A picture's subject found by an AI model, run on this computer: the
//! picture isn't sent anywhere. The model is BiRefNet lite (MIT licence,
//! <https://github.com/ZhengPeng7/BiRefNet>), fetched once when it's
//! first wanted, and run by tract, in Rust. It's slow (half a minute or
//! more a picture on a laptop) but finds a subject's edges well, hair and
//! fine detail too; so it's run once a picture, and what it finds kept.

use crate::trace::Image;
use anyhow::{Context, Result, anyhow};
use std::path::Path;
use tract_onnx::prelude::*;

/// Where the model is fetched from.
pub const MODEL_URL: &str =
    "https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx";
/// What it's kept as, and how big it is (bytes): a file of another size
/// isn't it.
pub const MODEL_FILE: &str = "birefnet-lite.onnx";
pub const MODEL_BYTES: u64 = 224_005_088;

/// The size the model sees a picture at, square.
const SIZE: usize = 1024;
/// ImageNet's mean and spread, per channel, as BiRefNet was trained on.
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

type Model = Arc<TypedRunnableModel>;

/// The model, loaded and ready (loading takes seconds: keep it).
pub struct Matte {
    model: Model,
}

impl Matte {
    pub fn load(path: &Path) -> Result<Matte> {
        let model = tract_onnx::onnx()
            .model_for_path(path)
            .with_context(|| format!("reading {}", path.display()))?
            .with_input_fact(0, f32::fact([1, 3, SIZE, SIZE]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Matte { model })
    }

    /// How much of each pixel of `img` is its subject, 0 (background) to
    /// 255, row by row.
    pub fn mask(&self, img: &Image) -> Result<Vec<u8>> {
        let (w, h) = img.size();
        let (w, h) = (w as usize, h as usize);
        let rgba = img.rgba();
        // The picture at the model's size (on white where it's
        // see-through), each channel as it was trained on.
        let mut planes = vec![Vec::with_capacity(w * h); 3];
        for px in rgba.chunks_exact(4) {
            let a = f32::from(px[3]) / 255.0;
            for c in 0..3 {
                planes[c].push((f32::from(px[c]) * a + 255.0 * (1.0 - a)) / 255.0);
            }
        }
        let small: Vec<Vec<f32>> = planes.iter().map(|p| resize(p, w, h, SIZE, SIZE)).collect();
        let input: Tensor = tract_ndarray::Array4::from_shape_fn((1, 3, SIZE, SIZE), |(_, c, y, x)| {
            (small[c][y * SIZE + x] - MEAN[c]) / STD[c]
        })
        .into();
        let out = self.model.run(tvec!(input.into()))?;
        let logits = out
            .first()
            .ok_or_else(|| anyhow!("the model gave nothing back"))?
            .to_plain_array_view::<f32>()?;
        let shape = logits.shape().to_vec();
        if shape.len() != 4 || shape[2] != SIZE || shape[3] != SIZE {
            return Err(anyhow!("the model gave back {shape:?}"));
        }
        let found: Vec<f32> = logits.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect();
        Ok(resize(&found, SIZE, SIZE, w, h)
            .into_iter()
            .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
            .collect())
    }
}

/// `v` (`w` × `h`) at `tw` × `th`, bilinear.
fn resize(v: &[f32], w: usize, h: usize, tw: usize, th: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(tw * th);
    let (sx, sy) = (w as f32 / tw as f32, h as f32 / th as f32);
    for ty in 0..th {
        let y = ((ty as f32 + 0.5) * sy - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, fy) = (y.floor() as usize, y.fract());
        let y1 = (y0 + 1).min(h - 1);
        for tx in 0..tw {
            let x = ((tx as f32 + 0.5) * sx - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, fx) = (x.floor() as usize, x.fract());
            let x1 = (x0 + 1).min(w - 1);
            let top = v[y0 * w + x0] * (1.0 - fx) + v[y0 * w + x1] * fx;
            let bottom = v[y1 * w + x0] * (1.0 - fx) + v[y1 * w + x1] * fx;
            out.push(top * (1.0 - fy) + bottom * fy);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_keeps_a_flat_picture_flat_and_an_edge_where_it_was() {
        let flat = vec![0.25; 6 * 4];
        assert!(resize(&flat, 6, 4, 13, 9).iter().all(|v| (v - 0.25).abs() < 1e-6));
        // Left half 0, right half 1, made twice as big: still split down the middle.
        let half: Vec<f32> = (0..4 * 8).map(|i| if i % 8 < 4 { 0.0 } else { 1.0 }).collect();
        let big = resize(&half, 8, 4, 16, 8);
        assert_eq!(big[0], 0.0);
        assert_eq!(big[15], 1.0);
        assert!(big[7] < 0.5 && big[8] > 0.5, "{:?}", &big[..16]);
    }

    /// The model itself, on a picture of a dark disc on white: its
    /// subject's the disc. (Needs the model: ZIGZAG_MATTE_MODEL=path.)
    #[test]
    #[ignore]
    fn the_model_finds_a_disc_on_white() {
        let path = std::env::var("ZIGZAG_MATTE_MODEL").expect("ZIGZAG_MATTE_MODEL");
        let png = vectorcraft_trace::Raster::from_fn(200, 160, |x, y| {
            let (fx, fy) = (x as f64 - 100.0, y as f64 - 80.0);
            if fx * fx + fy * fy < 50.0 * 50.0 { [40, 60, 160, 255] } else { [250, 250, 250, 255] }
        })
        .encode_png();
        let img = Image::decode(&png).unwrap();
        let m = Matte::load(Path::new(&path)).unwrap().mask(&img).unwrap();
        assert_eq!(m.len(), 200 * 160);
        assert!(m[80 * 200 + 100] > 200, "the disc's middle: {}", m[80 * 200 + 100]);
        assert!(m[5 * 200 + 5] < 50, "the corner: {}", m[5 * 200 + 5]);
    }
}
