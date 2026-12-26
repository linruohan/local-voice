pub(super) fn compress_sha256_block(state: &mut [u32; 8], block: &[u8; 64]) {
    use sha2::digest::generic_array::GenericArray;
    let packed = GenericArray::clone_from_slice(block);
    sha2::compress256(state, std::slice::from_ref(&packed));
}
