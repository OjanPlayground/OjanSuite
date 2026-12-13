//! Minimal reader for compiled asset catalogs (`Assets.car`) to get an iOS app icon.
//! The format is undocumented: a BOM store whose RENDITIONS tree maps attribute
//! keys to CSI blobs; icon bitmaps are BGRA premultiplied, LZFSE-compressed in
//! KCBC row chunks. Every read is bounds-checked; anything unexpected yields None.

use std::collections::HashMap;
use std::ffi::c_void;

const MAX_SIDE: usize = 2048;
const OUT_SIDE: usize = 128;
const ATTR_APPEARANCE: u32 = 16;
const ATTR_IDENTIFIER: u32 = 17;
const LZFSE: u32 = 0x801;

#[link(name = "compression")]
extern "C" {
    fn compression_decode_buffer(dst: *mut u8, dst_size: usize, src: *const u8, src_size: usize, scratch: *mut c_void, algorithm: u32) -> usize;
}

fn lzfse(src: &[u8], out_len: usize) -> Option<Vec<u8>> {
    let mut dst = vec![0u8; out_len];
    // SAFETY: both buffers are valid for the given lengths; the call writes at most dst_size bytes.
    let n = unsafe { compression_decode_buffer(dst.as_mut_ptr(), out_len, src.as_ptr(), src.len(), std::ptr::null_mut(), LZFSE) };
    (n == out_len).then_some(dst)
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?))
}
fn le32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}
fn le16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

struct Bom<'a> {
    d: &'a [u8],
    blocks: Vec<(usize, usize)>,
    vars: HashMap<String, u32>,
}

impl<'a> Bom<'a> {
    fn parse(d: &'a [u8]) -> Option<Self> {
        if d.get(..8)? != b"BOMStore" {
            return None;
        }
        let (idx, vars_off) = (be32(d, 16)? as usize, be32(d, 24)? as usize);
        let n = be32(d, idx)? as usize;
        let blocks = (0..n.min(1 << 20))
            .map(|i| Some((be32(d, idx + 4 + i * 8)? as usize, be32(d, idx + 8 + i * 8)? as usize)))
            .collect::<Option<Vec<_>>>()?;
        let mut vars = HashMap::new();
        let mut p = vars_off + 4;
        for _ in 0..be32(d, vars_off)?.min(256) {
            let bi = be32(d, p)?;
            let len = *d.get(p + 4)? as usize;
            vars.insert(String::from_utf8_lossy(d.get(p + 5..p + 5 + len)?).into_owned(), bi);
            p += 5 + len;
        }
        Some(Bom { d, blocks, vars })
    }

    fn block(&self, i: u32) -> Option<&'a [u8]> {
        let &(a, l) = self.blocks.get(i as usize)?;
        self.d.get(a..a.checked_add(l)?)
    }

    fn var(&self, name: &str) -> Option<&'a [u8]> {
        self.block(*self.vars.get(name)?)
    }

    /// All (value block, key block) pairs of a BOM tree, in leaf order.
    fn tree(&self, name: &str) -> Option<Vec<(u32, u32)>> {
        let t = self.var(name)?;
        if t.get(..4)? != b"tree" {
            return None;
        }
        let mut node = be32(t, 8)?;
        let mut out = Vec::new();
        // Bounded by the block count so a cyclic tree cannot loop forever.
        for _ in 0..self.blocks.len() {
            let b = self.block(node)?;
            let is_leaf = u16::from_be_bytes(b.get(..2)?.try_into().ok()?) != 0;
            let count = u16::from_be_bytes(b.get(2..4)?.try_into().ok()?) as usize;
            let items = (0..count).map(|k| Some((be32(b, 12 + k * 8)?, be32(b, 16 + k * 8)?))).collect::<Option<Vec<_>>>()?;
            if !is_leaf {
                node = items.first()?.0;
                continue;
            }
            out.extend(items);
            match be32(b, 4)? {
                0 => return Some(out),
                next => node = next,
            }
        }
        None
    }
}

struct Bitmap<'a> {
    w: usize,
    h: usize,
    chunks: &'a [u8],
    count: usize,
}

/// A CSI blob holding a BGRA bitmap compressed as LZFSE KCBC chunks.
fn bitmap(v: &[u8]) -> Option<Bitmap<'_>> {
    if v.get(..4)? != b"ISTC" || v.get(24..28)? != b"BGRA" {
        return None;
    }
    let (w, h) = (le32(v, 12)? as usize, le32(v, 16)? as usize);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    let start = 184 + le32(v, 168)? as usize;
    let r = v.get(start..start.checked_add(le32(v, 180)? as usize)?)?;
    if r.get(..4)? != b"MLEC" || le32(r, 8)? != 4 {
        return None; // shortcut: only LZFSE icons; other codecs (deepmap2, palette) are skipped.
    }
    Some(Bitmap { w, h, chunks: r.get(16..)?, count: le32(r, 12)? as usize })
}

fn decode(b: &Bitmap) -> Option<Vec<u8>> {
    let mut px = Vec::with_capacity(b.w * b.h * 4);
    let mut p = 0;
    for _ in 0..b.count.min(b.h) {
        let c = b.chunks;
        if c.get(p..p + 4)? != b"KCBC" {
            return None;
        }
        let (rows, len) = (le32(c, p + 12)? as usize, le32(c, p + 16)? as usize);
        px.extend(lzfse(c.get(p + 20..(p + 20).checked_add(len)?)?, rows.checked_mul(b.w * 4)?)?);
        p += 20 + len;
    }
    (px.len() == b.w * b.h * 4).then_some(px)
}

/// Box-downscales premultiplied BGRA to at most OUT_SIDE, then un-premultiplies to RGBA.
fn to_rgba(px: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let f = (w.max(h) / OUT_SIDE).max(1);
    let (ow, oh) = (w / f, h / f);
    let mut out = Vec::with_capacity(ow * oh * 4);
    for y in 0..oh {
        for x in 0..ow {
            let mut s = [0u32; 4];
            for dy in 0..f {
                for dx in 0..f {
                    let i = ((y * f + dy) * w + x * f + dx) * 4;
                    for (k, acc) in s.iter_mut().enumerate() {
                        *acc += px[i + k] as u32;
                    }
                }
            }
            let n = (f * f) as u32;
            let [b, g, r, a] = s.map(|v| v / n);
            let un = |c: u32| if a == 0 { 0 } else { (c * 255 / a).min(255) as u8 };
            out.extend([un(r), un(g), un(b), a as u8]);
        }
    }
    (out, ow, oh)
}

fn encode_png(rgba: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let mut e = png::Encoder::new(&mut buf, w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(buf)
}

/// Largest default-appearance bitmap of the named icon set, as a ≤128 px PNG.
pub fn app_icon_png(car: &[u8], icon_name: &str) -> Option<Vec<u8>> {
    let bom = Bom::parse(car)?;
    let kf = bom.var("KEYFORMAT")?;
    if kf.get(..4)? != b"tmfk" {
        return None;
    }
    let attrs: Vec<u32> = (0..le32(kf, 8)? as usize).map(|i| le32(kf, 12 + i * 4)).collect::<Option<_>>()?;
    let id_pos = attrs.iter().position(|&a| a == ATTR_IDENTIFIER)?;
    let appearance_pos = attrs.iter().position(|&a| a == ATTR_APPEARANCE);

    let (facet, _) = bom.tree("FACETKEYS")?.into_iter().find(|&(_, k)| bom.block(k) == Some(icon_name.as_bytes()))?;
    let f = bom.block(facet)?;
    let identifier = (0..le16(f, 4)? as usize)
        .find_map(|i| (le16(f, 6 + i * 4)? as u32 == ATTR_IDENTIFIER).then(|| le16(f, 8 + i * 4)).flatten())?;

    let best = bom
        .tree("RENDITIONS")?
        .into_iter()
        .filter(|&(_, k)| {
            let key = bom.block(k).unwrap_or_default();
            le16(key, id_pos * 2) == Some(identifier) && appearance_pos.is_none_or(|p| le16(key, p * 2) == Some(0))
        })
        .filter_map(|(v, _)| bitmap(bom.block(v)?))
        .max_by_key(|b| b.w * b.h)?;
    let px = decode(&best)?;
    let (rgba, w, h) = to_rgba(&px, best.w, best.h);
    encode_png(&rgba, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_rejected_without_panic() {
        assert!(app_icon_png(b"", "AppIcon").is_none());
        assert!(app_icon_png(b"BOMStore\0\0\0\x01", "AppIcon").is_none());
        let mut d = b"BOMStore".to_vec();
        d.extend([0xff; 64]);
        assert!(app_icon_png(&d, "AppIcon").is_none());
    }

    #[test]
    fn downscale_unpremultiplies() {
        // 2x2 premultiplied BGRA, half-transparent red → one pixel.
        let px = [0, 0, 128, 128].repeat(4);
        let (rgba, w, h) = to_rgba(&px, 2, 2);
        assert_eq!((w, h), (2, 2), "no downscale below OUT_SIDE");
        assert_eq!(&rgba[..4], &[255, 0, 0, 128]);
    }

    extern "C" {
        fn compression_encode_buffer(dst: *mut u8, dst_size: usize, src: *const u8, src_size: usize, scratch: *mut c_void, algorithm: u32) -> usize;
    }

    /// Builds a minimal BOM-based Assets.car with the given renditions (key tokens, side, BGRA pixel).
    fn fake_car(renditions: &[([u16; 2], u32, [u8; 4])]) -> Vec<u8> {
        let mut data = vec![0u8; 32];
        let mut blocks: Vec<(u32, u32)> = vec![(0, 0)];
        let mut add = |b: &[u8]| {
            blocks.push((data.len() as u32, b.len() as u32));
            data.extend_from_slice(b);
            (blocks.len() - 1) as u32
        };
        let tree = |add: &mut dyn FnMut(&[u8]) -> u32, items: &[(u32, u32)]| {
            let mut leaf = [1u16.to_be_bytes(), (items.len() as u16).to_be_bytes()].concat();
            leaf.extend([0u8; 8]);
            for (v, k) in items {
                leaf.extend(v.to_be_bytes());
                leaf.extend(k.to_be_bytes());
            }
            let leaf = add(&leaf);
            let mut t = b"tree".to_vec();
            for x in [1, leaf, 4096, items.len() as u32] {
                t.extend(x.to_be_bytes());
            }
            t.push(0);
            add(&t)
        };
        let le = |xs: &[u32]| xs.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let kf = add(&[b"tmfk".to_vec(), le(&[0, 2, ATTR_APPEARANCE, ATTR_IDENTIFIER])].concat());
        let fk = add(b"AppIcon");
        let fv = add(&[0u16, 0, 1, 17, 42].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>());
        let facets = tree(&mut add, &[(fv, fk)]);
        let mut items = Vec::new();
        for (key, side, px) in renditions {
            let raw = px.repeat((side * side) as usize);
            let mut z = vec![0u8; raw.len() + 1024];
            // SAFETY: buffers are valid for their lengths.
            let n = unsafe { compression_encode_buffer(z.as_mut_ptr(), z.len(), raw.as_ptr(), raw.len(), std::ptr::null_mut(), LZFSE) };
            z.truncate(n);
            let mut rend = [b"MLEC".to_vec(), le(&[3, 4, 1]), b"KCBC".to_vec(), le(&[0, 0, *side, n as u32])].concat();
            rend.extend(&z);
            let mut csi = [b"ISTC".to_vec(), le(&[1, 0, *side, *side, 100]), b"BGRA".to_vec()].concat();
            csi.resize(168, 0);
            csi.extend(le(&[0, 1, 0, rend.len() as u32]));
            csi.extend(rend);
            let v = add(&csi);
            let k = add(&key.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>());
            items.push((v, k));
        }
        let rends = tree(&mut add, &items);
        let vars = [("KEYFORMAT", kf), ("FACETKEYS", facets), ("RENDITIONS", rends)];
        let idx = data.len() as u32;
        data.extend((blocks.len() as u32).to_be_bytes());
        for (a, l) in &blocks {
            data.extend(a.to_be_bytes());
            data.extend(l.to_be_bytes());
        }
        let vars_off = data.len() as u32;
        data.extend((vars.len() as u32).to_be_bytes());
        for (name, bi) in vars {
            data.extend(bi.to_be_bytes());
            data.push(name.len() as u8);
            data.extend(name.as_bytes());
        }
        data[..8].copy_from_slice(b"BOMStore");
        for (i, x) in [1, blocks.len() as u32, idx, 0, vars_off, 0].iter().enumerate() {
            data[8 + i * 4..12 + i * 4].copy_from_slice(&x.to_be_bytes());
        }
        data
    }

    #[test]
    fn picks_default_appearance_of_named_icon() {
        let red = [0, 0, 255, 255]; // BGRA
        let car = fake_car(&[
            ([0, 42], 4, red),
            ([1792, 42], 8, [255, 0, 0, 255]), // bigger dark variant: ignored
            ([0, 7], 16, [0, 255, 0, 255]),    // bigger other asset: ignored
        ]);
        let png = app_icon_png(&car, "AppIcon").expect("icon");
        let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (4, 4));
        assert_eq!(&buf[..4], &[255, 0, 0, 255]);
        assert!(app_icon_png(&car, "OtherIcon").is_none());
    }

    /// Real-file check: `OJAN_CAR=/path/Assets.car cargo test car_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn car_real() {
        let d = std::fs::read(std::env::var("OJAN_CAR").unwrap()).unwrap();
        let png = app_icon_png(&d, "AppIcon").expect("icon");
        std::fs::write(std::env::var("OJAN_CAR_OUT").unwrap_or("/dev/null".into()), &png).unwrap();
        println!("png {} bytes", png.len());
    }
}
