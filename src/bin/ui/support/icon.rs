use cpui::Bitmap;

pub(crate) fn mic_icon(listening: bool) -> Bitmap {
    const GLYPH: &[u8] = include_bytes!("../assets/mic-icon.png");
    let source = Bitmap::from_png(GLYPH).expect("mic icon png");
    let (width, height) = source.size();
    let (red, green, blue) = if listening {
        (176, 24, 40)
    } else {
        (122, 14, 28)
    };
    let mut rgba = source.rgba().to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            pixel[0] = 0;
            pixel[1] = 0;
            pixel[2] = 0;
            continue;
        }
        pixel[0] = red;
        pixel[1] = green;
        pixel[2] = blue;
    }
    Bitmap::from_rgba(width, height, rgba).expect("mic icon rgba")
}
