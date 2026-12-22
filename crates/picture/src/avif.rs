//! AVIF: AV1 pictures, decoded by alhazen.

use crate::{Error, Frame, Picture, Pixels, Result, broken};
use alhazen_core::{
    convert::frame_to_bgra,
    decode::{Av1Decoder, DecodedFrame, VideoDecoder, YuvFrame},
    demux::Packet,
};
use std::time::Duration;

fn av1(data: &[u8]) -> Result<YuvFrame> {
    let mut decoder = Av1Decoder::new(0, true).map_err(broken)?;
    let packet = Packet { stream: 0, pts: Duration::ZERO, keyframe: true, data: data.to_vec(), generation: 0 };
    decoder.send_packet(&packet).map_err(broken)?;
    decoder.send_eof();
    // It holds pictures back while more data may come: asked again, it gives them.
    for _ in 0..16 {
        if let Some(DecodedFrame::Yuv(frame)) = decoder.receive_frame().map_err(broken)? {
            return Ok(frame);
        }
    }
    Err(Error::new("there's no picture in the file"))
}

pub fn decode(data: &[u8]) -> Result<Picture> {
    let file = avif_parse::read_avif(&mut &data[..]).map_err(broken)?;
    let frame = av1(&file.primary_item)?;
    let (width, height) = (frame.width, frame.height);
    let mut bgra = Vec::new();
    frame_to_bgra(&frame, &mut bgra).map_err(broken)?;
    if let Some(alpha) = &file.alpha_item {
        let alpha = alhazen_core::convert::to_8bit(&av1(alpha)?);
        if (alpha.width, alpha.height) == (width, height)
            && let Some([plane, ..]) = alpha.u8_planes()
        {
            for (row, pixels) in bgra.chunks_exact_mut(width as usize * 4).enumerate() {
                let line = &plane[row * alpha.strides[0]..];
                for (pixel, a) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(line) {
                    pixel[3] = *a;
                }
            }
        }
    }
    Ok(Picture { frames: vec![Frame { pixels: Pixels { width, height, bgra }, delay: Duration::ZERO }], kind: "AVIF" })
}
