pub(super) const LIMIT: usize = 65536;
pub(super) fn append(buf: &mut Vec<u8>, chunk: &[u8]) -> Result<(), ()> {
    if chunk.len() > LIMIT.saturating_sub(buf.len()) { return Err(()); }
    buf.extend_from_slice(chunk);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crossing_limit_rejects_without_retaining_partial_chunk() {
        let mut b = vec![0; LIMIT-1];
        assert!(append(&mut b,&[1,2]).is_err());
        assert_eq!(b.len(), LIMIT-1);
        assert!(append(&mut b,&[1]).is_ok());
        assert!(append(&mut b,&[]).is_ok());
        assert!(append(&mut b,&[2]).is_err());
    }
}
