//! Legacy MD5 for the client's existing content provenance records only.
//! Never used for credentials, signatures or trust of downloaded files.
use std::io::{self, Read};

const S: [u32;64] = [
    7,12,17,22,7,12,17,22,7,12,17,22,7,12,17,22,
    5,9,14,20,5,9,14,20,5,9,14,20,5,9,14,20,
    4,11,16,23,4,11,16,23,4,11,16,23,4,11,16,23,
    6,10,15,21,6,10,15,21,6,10,15,21,6,10,15,21,
];
const K: [u32;64] = [
    0xd76aa478,0xe8c7b756,0x242070db,0xc1bdceee,0xf57c0faf,0x4787c62a,0xa8304613,0xfd469501,
    0x698098d8,0x8b44f7af,0xffff5bb1,0x895cd7be,0x6b901122,0xfd987193,0xa679438e,0x49b40821,
    0xf61e2562,0xc040b340,0x265e5a51,0xe9b6c7aa,0xd62f105d,0x02441453,0xd8a1e681,0xe7d3fbc8,
    0x21e1cde6,0xc33707d6,0xf4d50d87,0x455a14ed,0xa9e3e905,0xfcefa3f8,0x676f02d9,0x8d2a4c8a,
    0xfffa3942,0x8771f681,0x6d9d6122,0xfde5380c,0xa4beea44,0x4bdecfa9,0xf6bb4b60,0xbebfbc70,
    0x289b7ec6,0xeaa127fa,0xd4ef3085,0x04881d05,0xd9d4d039,0xe6db99e5,0x1fa27cf8,0xc4ac5665,
    0xf4292244,0x432aff97,0xab9423a7,0xfc93a039,0x655b59c3,0x8f0ccc92,0xffeff47d,0x85845dd1,
    0x6fa87e4f,0xfe2ce6e0,0xa3014314,0x4e0811a1,0xf7537e82,0xbd3af235,0x2ad7d2bb,0xeb86d391,
];
struct Md5 { state: [u32;4], buffer: [u8;64], used: usize, bytes: u64 }
impl Md5 {
    fn new() -> Self {
        Self { state:[0x67452301,0xefcdab89,0x98badcfe,0x10325476], buffer:[0;64], used:0, bytes:0 }
    }
    fn block(&mut self, block: &[u8;64]) {
        let mut words=[0_u32;16];
        for (i,chunk) in block.chunks_exact(4).enumerate() {
            words[i]=u32::from_le_bytes(chunk.try_into().unwrap());
        }
        let [mut a,mut b,mut c,mut d]=self.state;
        for i in 0..64 {
            let (f,g)=match i {
                0..=15=>((b&c)|(!b&d),i),
                16..=31=>((d&b)|(!d&c),(5*i+1)%16),
                32..=47=>(b^c^d,(3*i+5)%16),
                _=>(c^(b|!d),(7*i)%16),
            };
            let next=b.wrapping_add(a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(words[g]).rotate_left(S[i]));
            a=d; d=c; c=b; b=next;
        }
        for (slot,val) in self.state.iter_mut().zip([a,b,c,d]) { *slot=slot.wrapping_add(val); }
    }
    fn update(&mut self, mut data: &[u8]) {
        self.bytes=self.bytes.wrapping_add(data.len() as u64);
        if self.used!=0 {
            let n=(64-self.used).min(data.len());
            self.buffer[self.used..self.used+n].copy_from_slice(&data[..n]);
            self.used+=n; data=&data[n..];
            if self.used<64 { return; }
            let block=self.buffer; self.block(&block); self.used=0;
        }
        while data.len()>=64 {
            self.block(data[..64].try_into().unwrap()); data=&data[64..];
        }
        self.buffer[..data.len()].copy_from_slice(data); self.used=data.len();
    }
    fn finish(mut self)->String {
        let bits=self.bytes.wrapping_mul(8);
        let mut pad=[0_u8;128]; pad[0]=0x80;
        let n=if self.used<56 {56-self.used} else {120-self.used};
        pad[n..n+8].copy_from_slice(&bits.to_le_bytes());
        self.update(&pad[..n+8]);
        let mut hex=String::with_capacity(32);
        use std::fmt::Write;
        for word in self.state { for byte in word.to_le_bytes() { write!(&mut hex,"{byte:02x}").unwrap(); } }
        hex
    }
}
pub(super) fn digest(mut reader: impl Read)->io::Result<String> {
    let mut h=Md5::new();
    let mut buf=[0_u8;65536];
    loop {
        let n=reader.read(&mut buf)?;
        if n==0 { return Ok(h.finish()); }
        h.update(&buf[..n]);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_vectors_and_boundaries() {
        for (data,expected) in [
            (&b""[..],"d41d8cd98f00b204e9800998ecf8427e"),
            (&b"abc"[..],"900150983cd24fb0d6963f7d28e17f72"),
            (&b"abcdefghijklmnopqrstuvwxyz"[..],"c3fcd3d76192e4007dfb496cca67e13b"),
            (&b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"[..],"57edf4a22be3c955ac49da2e2107b67a"),
        ] {
            let mut h=Md5::new();
            for chunk in data.chunks(3) { h.update(chunk); }
            assert_eq!(h.finish(),expected);
            assert_eq!(digest(data).unwrap(),expected);
        }
        let mut h=Md5::new();
        for _ in 0..1000 { h.update(&[b'a';1000]); }
        assert_eq!(h.finish(),"7707d6ae4e027c70eea2a935c2296f21");
    }
}
