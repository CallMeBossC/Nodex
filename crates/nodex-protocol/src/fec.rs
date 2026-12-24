/// Generates a single XOR parity shard over `shards`, padding shorter shards with zeros.
/// Returns `(parity_len_xor, parity_payload)`.
pub fn generate_parity_shard(shards: &[(u16, &[u8])]) -> (u16, Vec<u8>) {
    let max_len = shards.iter().map(|(_, s)| s.len()).max().unwrap_or(0);
    let mut parity = vec![0u8; max_len];
    let mut len_xor: u16 = 0;
    for &(orig_len, data) in shards {
        len_xor ^= orig_len;
        for (dst, &src) in parity.iter_mut().zip(data.iter()) {
            *dst ^= src;
        }
    }
    (len_xor, parity)
}

/// Recovers a single missing data shard using the group's parity shard and all remaining data shards.
/// Returns the exact trimmed data slice reconstructed from the XORed length header.
pub fn decode_missing_shard(
    parity_len_xor: u16,
    parity_data: &[u8],
    present_shards: &[(u16, &[u8])],
) -> Vec<u8> {
    let max_len = parity_data
        .len()
        .max(present_shards.iter().map(|(_, s)| s.len()).max().unwrap_or(0));
    let mut recovered = vec![0u8; max_len];
    for (dst, &src) in recovered.iter_mut().zip(parity_data.iter()) {
        *dst ^= src;
    }
    let mut missing_len = parity_len_xor;
    for &(orig_len, data) in present_shards {
        missing_len ^= orig_len;
        for (dst, &src) in recovered.iter_mut().zip(data.iter()) {
            *dst ^= src;
        }
    }
    let target_len = (missing_len as usize).min(recovered.len());
    recovered.truncate(target_len);
    recovered
}
