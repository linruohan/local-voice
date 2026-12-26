use super::sha256::compress_sha256_block;

/// Incremental SHA-256 that can be checkpointed next to a `.part` file, so a
/// resumed download does not re-read hundreds of megabytes just to rebuild
/// the hasher.
#[derive(Clone)]
pub(super) struct Sha256State {
    pub(super) state: [u32; 8],
    pub(super) block: [u8; 64],
    pub(super) filled: usize,
    pub(super) bytes: u64,
}

const SHA256_INIT: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

impl Sha256State {
    pub(super) fn new() -> Self {
        Self {
            state: SHA256_INIT,
            block: [0; 64],
            filled: 0,
            bytes: 0,
        }
    }

    pub(super) fn update(&mut self, mut data: &[u8]) {
        self.bytes += data.len() as u64;
        if self.filled > 0 {
            let take = (64 - self.filled).min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == 64 {
                compress_sha256_block(&mut self.state, &self.block);
                self.filled = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            compress_sha256_block(&mut self.state, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.filled = data.len();
        }
    }

    pub(super) fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.bytes.wrapping_mul(8);
        self.block[self.filled] = 0x80;
        self.filled += 1;
        if self.filled > 56 {
            self.block[self.filled..].fill(0);
            compress_sha256_block(&mut self.state, &self.block);
            self.block = [0; 64];
            self.filled = 0;
        }
        self.block[self.filled..56].fill(0);
        self.block[56..].copy_from_slice(&bit_len.to_be_bytes());
        compress_sha256_block(&mut self.state, &self.block);

        let mut out = [0u8; 32];
        for (index, word) in self.state.iter().enumerate() {
            out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}
