//! Local preview codecs for a complete, already-owned Redis String snapshot.
use flate2::{bufread::MultiGzDecoder, Decompress, FlushDecompress, Status};
use std::io::Read;

const MAX_INPUT: usize = 256;
const MAX_OUTPUT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Framing {
    Gzip,
    Zlib,
    RawDeflate,
}

impl Framing {
    fn invalid(self) -> &'static str {
        match self {
            Self::Gzip => "Invalid or truncated GZip stream.",
            Self::Zlib => "Invalid or truncated Zlib stream.",
            Self::RawDeflate => "Invalid or truncated Raw Deflate stream.",
        }
    }

    pub(super) fn decode(self, stored: &[u8]) -> Result<Vec<u8>, &'static str> {
        if stored.is_empty() {
            return Err(self.invalid());
        }
        if stored.len() > MAX_INPUT {
            return Err("Decode requires at most 256 complete stored bytes.");
        }

        // A one-byte witness distinguishes exactly at the cap from overflow.
        // No path returns/retains the witness byte or a partial preview.
        let mut out = [0u8; MAX_OUTPUT + 1];
        let mut written = 0;
        if self == Self::Gzip {
            // Every member must validate its own header and CRC/length trailer.
            // Additional garbage is not silently discarded as a first-member prefix.
            let mut reader = MultiGzDecoder::new(stored);
            loop {
                let n = reader
                    .read(&mut out[written..])
                    .map_err(|_| self.invalid())?;
                if n == 0 {
                    break;
                }
                written += n;
                if written > MAX_OUTPUT {
                    return Err("Decoded output exceeds the 4096-byte preview limit.");
                }
            }
        } else {
            let mut inflate = Decompress::new(self == Self::Zlib);
            let mut consumed = 0;
            loop {
                let flush = if consumed == stored.len() {
                    FlushDecompress::Finish
                } else {
                    FlushDecompress::None
                };
                let status = inflate
                    .decompress(&stored[consumed..], &mut out[written..], flush)
                    .map_err(|_| self.invalid())?;
                let input_end = inflate.total_in() as usize;
                let output_end = inflate.total_out() as usize;
                if output_end > MAX_OUTPUT {
                    return Err("Decoded output exceeds the 4096-byte preview limit.");
                }
                if status == Status::StreamEnd {
                    // Includes the Adler-32 trailer for Zlib. Raw Deflate has
                    // no checksum, but must end at a final block without trailing data.
                    if input_end != stored.len() {
                        return Err(self.invalid());
                    }
                    written = output_end;
                    break;
                }
                if input_end == consumed && output_end == written {
                    return Err(self.invalid());
                }
                consumed = input_end;
                written = output_end;
            }
        }
        Ok(out[..written].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{
        write::{DeflateEncoder, GzEncoder, ZlibEncoder},
        Compression,
    };
    use std::io::Write;

    fn encode(framing: Framing, data: &[u8]) -> Vec<u8> {
        let level = Compression::best();
        match framing {
            Framing::Gzip => {
                let mut out = GzEncoder::new(Vec::new(), level);
                out.write_all(data).unwrap();
                out.finish().unwrap()
            }
            Framing::Zlib => {
                let mut out = ZlibEncoder::new(Vec::new(), level);
                out.write_all(data).unwrap();
                out.finish().unwrap()
            }
            Framing::RawDeflate => {
                let mut out = DeflateEncoder::new(Vec::new(), level);
                out.write_all(data).unwrap();
                out.finish().unwrap()
            }
        }
    }

    const FRAMINGS: [Framing; 3] = [Framing::Gzip, Framing::Zlib, Framing::RawDeflate];

    #[test]
    fn exact_framings_with_complete_stream_and_no_fallback() {
        let payload = b"{\"value\":3}\0\xff";
        for framing in FRAMINGS {
            let encoded = encode(framing, payload);
            assert_eq!(framing.decode(&encoded).unwrap(), payload);
            assert!(framing.decode(&encoded[..encoded.len() - 1]).is_err());
            let mut trailing = encoded.clone();
            trailing.push(0);
            assert!(framing.decode(&trailing).is_err());
            for other in FRAMINGS {
                if framing != other {
                    assert!(
                        other.decode(&encoded).is_err(),
                        "{other:?} accepted {framing:?}"
                    );
                }
            }
            assert_eq!(framing.decode(&encode(framing, b"")).unwrap(), b"");
        }
        for framing in [Framing::Gzip, Framing::Zlib] {
            let mut corrupt = encode(framing, payload);
            let last = corrupt.len() - 1;
            corrupt[last] ^= 1;
            assert!(framing.decode(&corrupt).is_err());
        }
    }

    #[test]
    fn exact_output_cap_and_no_over_budget_input() {
        for framing in FRAMINGS {
            let at_cap = vec![b'x'; MAX_OUTPUT];
            assert_eq!(framing.decode(&encode(framing, &at_cap)).unwrap(), at_cap);
            let over = encode(framing, &vec![b'x'; MAX_OUTPUT + 1]);
            assert!(over.len() <= MAX_INPUT);
            assert_eq!(
                framing.decode(&over),
                Err("Decoded output exceeds the 4096-byte preview limit.")
            );
            assert_eq!(
                framing.decode(&[0; MAX_INPUT + 1]),
                Err("Decode requires at most 256 complete stored bytes.")
            );
        }
    }
}
