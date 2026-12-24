fn transparent_ring_rgb(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 4).max(0) as u32;
    let ry0 = (y0 as i32 - 4).max(0) as u32;
    let rx1 = (x1 as i32 + 4).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 4).min(h as i32) as u32;
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a >= 32 {
                continue;
            }
            sum[0] += r as u64;
            sum[1] += g as u64;
            sum[2] += b as u64;
            n += 1;
        }
    }
    if n == 0 {
        [255, 255, 255]
    } else {
        [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
    }
}

