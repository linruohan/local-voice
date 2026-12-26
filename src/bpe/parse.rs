use anyhow::{bail, Result};

pub(super) fn parse_pieces(data: &[u8]) -> Result<Vec<(String, f32)>> {
    let mut index = 0usize;
    let mut pieces = Vec::new();
    while index < data.len() {
        let key = read_varint(data, &mut index)?;
        let field = key >> 3;
        let wire = key & 7;
        if field == 1 && wire == 2 {
            let len = read_varint(data, &mut index)? as usize;
            let end = index.checked_add(len).filter(|end| *end <= data.len());
            let Some(end) = end else {
                bail!("truncated SentencePiece entry");
            };
            if let Some(piece) = parse_piece(&data[index..end])? {
                pieces.push(piece);
            }
            index = end;
        } else {
            skip_field(data, &mut index, wire)?;
        }
    }
    Ok(pieces)
}

fn parse_piece(data: &[u8]) -> Result<Option<(String, f32)>> {
    let mut index = 0usize;
    let mut piece = None;
    let mut score = 0.0f32;
    while index < data.len() {
        let key = read_varint(data, &mut index)?;
        let field = key >> 3;
        let wire = key & 7;
        match (field, wire) {
            (1, 2) => {
                let len = read_varint(data, &mut index)? as usize;
                let end = index.checked_add(len).filter(|end| *end <= data.len());
                let Some(end) = end else {
                    bail!("truncated BPE piece");
                };
                piece = Some(String::from_utf8_lossy(&data[index..end]).into_owned());
                index = end;
            }
            (2, 5) => {
                if index + 4 > data.len() {
                    bail!("truncated BPE score");
                }
                score = f32::from_le_bytes(data[index..index + 4].try_into().unwrap());
                index += 4;
            }
            _ => skip_field(data, &mut index, wire)?,
        }
    }
    Ok(piece.map(|piece| (piece, score)))
}

fn read_varint(data: &[u8], index: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        if *index >= data.len() {
            bail!("truncated varint");
        }
        let byte = data[*index];
        *index += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
        if shift > 63 {
            bail!("varint too long");
        }
    }
}

fn skip_field(data: &[u8], index: &mut usize, wire: u64) -> Result<()> {
    match wire {
        0 => {
            read_varint(data, index)?;
        }
        1 => {
            *index = index.saturating_add(8);
        }
        2 => {
            let len = read_varint(data, index)? as usize;
            *index = index.saturating_add(len);
        }
        5 => {
            *index = index.saturating_add(4);
        }
        _ => bail!("unsupported protobuf wire type {wire}"),
    }
    if *index > data.len() {
        bail!("truncated protobuf field");
    }
    Ok(())
}
