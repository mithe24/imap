/// Append the index pairs for an already-normalized polyline or ring.
pub fn append(indices: &mut Vec<u32>, base: u32, count: u32, closed: bool) {
    if count < 2 {
        return;
    }

    let mut i = 1;
    while i < count {
        indices.push(base + (i - 1));
        indices.push(base + i);
        i += 1;
    }
    if closed && count >= 3 {
        indices.push(base + (count - 1));
        indices.push(base);
    }
}

#[cfg(kani)]
mod proofs {
    use super::append;

    #[kani::proof]
    #[kani::unwind(5)]
    fn line_indices_preserve_prefix_and_append_expected_pairs() {
        const MAX_VERTICES: u8 = 4;
        let prefix: [u32; 2] = kani::any();
        let base: u32 = kani::any();
        let count: u8 = kani::any();
        kani::assume(count <= MAX_VERTICES);
        let count = u32::from(count);
        let closed: bool = kani::any();
        kani::assume(base <= u32::MAX - count);

        let prefix_len = prefix.len();
        let mut indices =
            Vec::with_capacity(prefix_len + 2 * usize::from(MAX_VERTICES));
        indices.push(prefix[0]);
        indices.push(prefix[1]);
        append(&mut indices, base, count, closed);

        let segments = count.saturating_sub(1) as usize;
        let closes = closed && count >= 3;
        assert!(
            indices.len() == prefix_len + 2 * (segments + usize::from(closes))
        );
        assert!(indices[0] == prefix[0]);
        assert!(indices[1] == prefix[1]);
        for i in 0..segments {
            let offset = prefix_len + 2 * i;
            assert!(u64::from(indices[offset]) == u64::from(base) + i as u64);
            assert!(
                u64::from(indices[offset + 1])
                    == u64::from(base) + i as u64 + 1
            );
        }
        if closes {
            let offset = prefix_len + 2 * segments;
            assert!(indices[offset] == base + (count - 1));
            assert!(indices[offset + 1] == base);
        }
    }
}
