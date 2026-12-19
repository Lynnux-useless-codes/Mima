fn main() {
    let src = "/tmp/opencode/pics/taitoru3_backup.png";
    let mut img = image::open(src).unwrap().to_rgba8();
    let (w, h) = img.dimensions(); let wi = w as usize;
    let boxes: [(u32,u32,u32,u32);2] = [(447,181,709,305),(313,282,860,412)];
    let base = img.clone();
    for &(x0,y0,x1,y1) in &boxes {
        for y in y0..y1 {
            let l = if x0>0 {base.get_pixel(x0-1,y).0} else {[96,96,96,255]};
            let r = if x1<w {base.get_pixel(x1,y).0} else {l};
            for x in x0..x1 {
                let t=(x-x0) as f32/(x1-x0) as f32;
                let mix=|a:u8,b:u8| (a as f32+(b as f32-a as f32)*t) as u8;
                img.put_pixel(x,y,image::Rgba([mix(l[0],r[0]),mix(l[1],r[1]),mix(l[2],r[2]),255]));
            }
        }
    }
    let mut pix: Vec<[f32;3]> = img.pixels().map(|p| [p.0[0] as f32,p.0[1] as f32,p.0[2] as f32]).collect();
    for _ in 0..1200 {
        for parity in 0..2u32 {
            for &(x0,y0,x1,y1) in &boxes {
                for y in y0..y1 {
                    for x in x0..x1 {
                        if ((x+y)&1)!=parity || x==0 || y==0 || x+1>=w || y+1>=h {continue;}
                        let i=y as usize*wi+x as usize;
                        let l=pix[i-1]; let r=pix[i+1]; let u=pix[i-wi]; let d=pix[i+wi];
                        for k in 0..3 { pix[i][k]=(l[k]+r[k]+u[k]+d[k])/4.0; }
                    }
                }
            }
        }
    }
    for i in 0..pix.len() {
        let p=img.get_pixel_mut((i%wi) as u32,(i/wi) as u32);
        *p=image::Rgba([pix[i][0] as u8,pix[i][1] as u8,pix[i][2] as u8,255]);
    }
    img.save("/tmp/opencode/pics/diff_title2.png").unwrap();
}
