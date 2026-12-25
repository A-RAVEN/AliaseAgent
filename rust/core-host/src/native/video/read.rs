use super::*;
use hmac::{Hmac, Mac};
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder, imageops};
use std::sync::OnceLock;

pub(super) fn range(idx: &Index, p: &Value, required: bool) -> Result<(i64, i64), RpcError> {
    let time = |k: &str, default: i64| match p.get(k) {
        None if !required => Ok(default),
        v => v
            .and_then(Value::as_f64)
            .filter(|t| t.is_finite() && *t >= 0.)
            .map(|t| (t * 1000.).round() as i64)
            .ok_or_else(|| bad("需要有效的起止毫秒")),
    };
    let (a, b) = (time("start_ms", 0)?, time("end_ms", idx.end)?);
    if a >= b || b > idx.end {
        return Err(bad("视频区间越界或为空"));
    }
    Ok((a, b))
}

fn rect(idx: &Index, p: &Value) -> Result<[u32; 4], RpcError> {
    let (w, h) = (idx.width, idx.height);
    let Some(c) = p.get("crop") else {
        return Ok([0, 0, w, h]);
    };
    let get = |k: &str| {
        c[k].as_f64()
            .filter(|x| (0.0..=1.0).contains(x))
            .ok_or_else(|| bad("需要 0 到 1 的裁剪坐标"))
    };
    let (x, y, dx, dy) = (get("x")?, get("y")?, get("width")?, get("height")?);
    if dx <= 0. || dy <= 0. || x + dx > 1. || y + dy > 1. {
        return Err(bad("裁剪区域为空或越界"));
    }
    let (l, t) = ((x * w as f64).floor() as u32, (y * h as f64).floor() as u32);
    let (r, b) = (
        ((x + dx) * w as f64).ceil() as u32,
        ((y + dy) * h as f64).ceil() as u32,
    );
    if r <= l || b <= t {
        return Err(bad("裁剪区域为空"));
    }
    Ok([l, t, r - l, b - t])
}

fn cursor(key: &str, pos: usize) -> String {
    static SECRET: OnceLock<[u8; 32]> = OnceLock::new();
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.get_or_init(rand::random)).unwrap();
    mac.update(format!("{pos}/{key}").as_bytes());
    format!("{pos}.{:x}", mac.finalize().into_bytes())
}
fn plan(
    idx: &Index,
    a: i64,
    b: i64,
    overview: bool,
    n: usize,
    fps: Option<f64>,
) -> Result<Vec<(Option<usize>, i64)>, RpcError> {
    if overview {
        return Ok((0..n)
            .map(|k| {
                let t = a + (b - a) * (2 * k + 1) as i64 / (2 * n) as i64;
                (idx.pts.partition_point(|&x| x <= t).checked_sub(1), t)
            })
            .collect());
    }
    let mut selected = Vec::new();
    let mut next = a;
    for (i, &t) in idx.pts.iter().enumerate() {
        if t < next || t >= b {
            continue;
        }
        selected.push((Some(i), next));
        if let Some(rate) = fps {
            let step = 1e6 / rate;
            next = (a + ((((t - a) as f64 / step).floor() + 1.) * step).round() as i64).max(t + 1);
        } else {
            next = t
        }
    }
    if selected.is_empty() {
        return Err(bad("区间内没有视频帧"));
    }
    Ok(selected)
}

fn jpeg(img: &RgbImage) -> Result<String, RpcError> {
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(img)
        .map_err(|_| bad("视频画面编码失败"))?;
    Ok(STANDARD.encode(out))
}
// Numeric bitmap labels keep contact sheets independent of installed fonts.
fn label(dst: &mut RgbImage, x: u32, y: u32, text: String) {
    const FONT: [u16; 10] = [
        0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717,
    ];
    for (i, c) in text.chars().enumerate() {
        let glyph = match c {
            '.' => 0o00002,
            ':' => 0o02020,
            _ => c.to_digit(10).map(|d| FONT[d as usize]).unwrap_or(0),
        };
        for row in 0..10 {
            for col in 0..6 {
                if glyph & (1 << (14 - row / 2 * 3 - col / 2)) != 0 {
                    dst.put_pixel(x + i as u32 * 8 + col, y + row, Rgb([240, 245, 255]));
                }
            }
        }
    }
}
fn sheet(pictures: &[(i64, RgbImage)]) -> Result<String, RpcError> {
    let cols = (pictures.len() as f64).sqrt().ceil() as u32;
    let mut out = RgbImage::from_pixel(
        cols * 320,
        (pictures.len() as u32).div_ceil(cols) * 222,
        Rgb([20, 26, 36]),
    );
    for (i, (pts, img)) in pictures.iter().enumerate() {
        let x = i as u32 % cols * 320;
        let y = i as u32 / cols * 222;
        imageops::replace(
            &mut out,
            img,
            (x + (320 - img.width()) / 2) as i64,
            (y + (200 - img.height()) / 2) as i64,
        );
        label(
            &mut out,
            x + 10,
            y + 204,
            format!(
                "{}  {:02}:{:02}.{:03}",
                i + 1,
                pts / 60000000,
                pts / 1000000 % 60,
                pts / 1000 % 1000
            ),
        )
    }
    jpeg(&out)
}

pub async fn page(
    core: &Core,
    v: &Video,
    p: &Value,
    overview: bool,
    caller: &str,
    frame_limit: usize,
    byte_limit: usize,
) -> RpcResult {
    let idx = &v.index;
    let (a, b) = range(idx, p, !overview)?;
    if overview
        && ["crop", "cursor", "fps"]
            .iter()
            .any(|k| p.get(*k).is_some())
        || !overview && p.get("dedupe").is_some()
    {
        return Err(bad("概览与精读参数不可混用"));
    }
    let fps = match p.get("fps") {
        Some(f) => Some(
            f.as_f64()
                .filter(|f| (0.001..=1000.).contains(f))
                .ok_or_else(|| bad("无效采样率"))?,
        ),
        None => None,
    };
    let dedupe = match p.get("dedupe") {
        Some(d) => d.as_bool().ok_or_else(|| bad("无效去重参数"))?,
        None => false,
    };
    let requested = match p.get("max_frames") {
        Some(m) => m
            .as_u64()
            .filter(|m| *m > 0)
            .ok_or_else(|| bad("无效帧数"))? as usize,
        None => {
            if overview {
                12
            } else {
                8
            }
        }
    };
    let [x, y, w, h] = rect(idx, p)?;
    let raw = (idx.width * idx.height * 3) as usize;
    let mut n = requested
        .min(frame_limit)
        .min(16)
        .min(96 * 1024 * 1024 / raw);
    let mut spent = 0;
    loop {
        if n == 0 || byte_limit == 0 {
            return Err(bad("当前视频读取预算不足"));
        }
        let binding = json!([caller, v.id, v.sha, a, b, fps, p["crop"]]).to_string();
        let pos = if let Some(c) = p.get("cursor") {
            let s = c.as_str().unwrap_or_default();
            s.split_once('.')
                .and_then(|(i, _)| i.parse::<usize>().ok())
                .filter(|i| cursor(&binding, *i) == s)
                .ok_or_else(|| bad("续读游标已失效或参数不同"))?
        } else {
            0
        };
        let plan = plan(idx, a, b, overview, n, fps)?;
        if pos >= plan.len() {
            return Err(bad("游标越界"));
        }
        let samples = &plan[pos..plan.len().min(pos + n)];
        let mut ids = samples.iter().filter_map(|s| s.0).collect::<Vec<_>>();
        ids.dedup();
        let (data,_permit)=if ids.is_empty(){(Vec::new(),None)}else{
            let (data,permit)=decoder::frames(core,&v.bytes,idx,&ids).await?;
            (data,Some(permit))
        };
        let mut missing=vec![];
        let (mut mapping, mut images, mut thumbs) = (vec![], Vec::<String>::new(), vec![]);
        let mut used = 0usize;
        let mut last = None;
        for &(id, t) in samples {
            let Some(id)=id else {
                let entry=json!({"sampleMs":t as f64/1000.,"frame":null,"cell":null,"reason":"首帧之前，没有画面"});
                missing.push(entry.clone());
                mapping.push(entry);
                continue;
            };
            let j = ids.binary_search(&id).unwrap();
            let rgb = &data[raw * j..raw * (j + 1)];
            let duplicate = overview
                && last.is_some_and(|prev: usize| {
                    prev == j || dedupe && rgb == &data[raw * prev..raw * (prev + 1)]
                });
            if !duplicate {
                let img = RgbImage::from_raw(idx.width, idx.height, rgb.to_vec()).unwrap();
                if overview {
                    let ratio = (316. / idx.width as f64).min(196. / idx.height as f64);
                    thumbs.push((
                        idx.pts[id],
                        imageops::thumbnail(
                            &img,
                            ((idx.width as f64 * ratio) as u32).max(1),
                            ((idx.height as f64 * ratio) as u32).max(1),
                        ),
                    ));
                } else {
                    let img = imageops::crop_imm(&img, x, y, w, h).to_image();
                    // Cropping precedes resizing. The same cursor may be resumed in
                    // a request with 15 or more pictures, where each side is capped.
                    let side = w.max(h);
                    let img = if side > 4096 {
                        imageops::thumbnail(
                            &img,
                            (w * 4096 / side).max(1),
                            (h * 4096 / side).max(1),
                        )
                    } else {
                        img
                    };
                    let encoded = jpeg(&img)?;
                    if used + encoded.len() > byte_limit {
                        break;
                    }
                    used += encoded.len();
                    images.push(encoded);
                }
            }
            last = Some(j);
            mapping.push(json!({"frame":id,"timeMs":idx.pts[id] as f64/1000.,"untilMs":idx.pts.get(id+1).copied().unwrap_or(idx.end) as f64/1000.,
            "sampleMs":if overview||fps.is_some(){Some(t as f64/1000.)}else{None},"cell":if overview{thumbs.len()}else{images.len()},"merged":duplicate}));
        }
        if overview && !thumbs.is_empty() {
            let encoded = sheet(&thumbs)?;
            used = encoded.len();
            if used > byte_limit && n > 1 {
                spent += ids.len();
                n /= 2;
                continue;
            }
            if used <= byte_limit {
                images.push(encoded)
            }
        }
        if images.is_empty() && !ids.is_empty() {
            return Err(bad("图片预算不足，无法交付一张画面"));
        }
        let next = pos + mapping.len();
        return Ok(
            json!({"videoId":v.id,"mode":if overview{"overview"}else if fps.is_some(){"sample"}else{"continuous"},
        "startMs":a as f64/1000.,"endMs":b as f64/1000.,"fps":fps,"width":idx.width,"height":idx.height,"pixelRect":[x,y,w,h],
        "samples":mapping,"missing":missing,"imageCount":images.len(),"imageBytesBase64":used,"decodedSelections":ids.len()+spent,
        "reduced":if n<requested || next<plan.len(){Some("帧数、像素或图片预算限制")}else{None},
        "cursor":(next<plan.len()).then(||cursor(&binding,next)),"hasAudio":idx.audio,"audio":"not_read","transcript":"not_provided",
        "images":images}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_vfr_and_repeated_pts() {
        let i = Index {
            filename:None,
            width: 80,
            height: 60,
            end: 400000,
            pts: vec![0, 80000, 80000, 131000, 260000, 360000],
            audio: false,
        };
        assert_eq!(
            plan(&i, 80000, 260000, false, 4, None)
                .unwrap()
                .iter()
                .map(|v| v.0)
                .collect::<Vec<_>>(),
            [Some(1),Some(2),Some(3)]
        );
        assert_eq!(
            plan(&i, 0, i.end, false, 4, Some(5.)).unwrap(),
            [(Some(0), 0), (Some(4), 200000)]
        );
        let delayed=Index{pts:vec![150000,300000],..i.clone()};
        assert_eq!(plan(&delayed,0,300000,true,3,None).unwrap(),[(None,50000),(Some(0),150000),(Some(0),250000)]);
        assert!(rect(&i, &json!({"crop":{"x":0.9,"width":0.5,"height":1,"y":0}})).is_err());
        assert!(range(&i, &json!({"start_ms":4,"end_ms":4}), true).is_err());
    }
}
