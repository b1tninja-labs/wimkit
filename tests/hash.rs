//! SHA-1 (wim.hash.sha1).
//!
//! Every expected digest below was computed with Python's `hashlib.sha1` (run with `python -I`), not copied from
//! memory and not from FIPS 180-4, which is unread. The generating script is not part of the repository; the inputs
//! are fully described here so it can be redone: the "pattern" message of length n has byte i equal to
//! `(i * 7 + 3) & 0xff`.

use wimkit::sha1::{Sha1, sha1};

fn hex(d: &[u8]) -> String {
    use std::fmt::Write;
    d.iter().fold(String::new(), |mut s, b| {
        write!(s, "{b:02x}").unwrap();
        s
    })
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| u8::try_from((i * 7 + 3) & 0xff).unwrap())
        .collect()
}

#[test]
fn sha1_published_vectors() {
    assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(
        hex(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hex(&sha1(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
    );
    let million = vec![b'a'; 1_000_000];
    assert_eq!(
        hex(&sha1(&million)),
        "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
    );
}

#[test]
fn sha1_padding_boundaries() {
    let cases: [(usize, &str); 12] = [
        (0, "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
        (1, "9842926af7ca0a8cca12604f945414f07b01e13d"),
        (54, "0617d0e2db51b03d5d09c217b3fe0643ed6d152f"),
        (55, "ddf57317ef34bfee3b6df83d359098930eb278bc"),
        (56, "a0d492bb0fc889d0eca3bc137066ab6f4f74f369"),
        (57, "11a02dcf95859677a62e75024067c22b165d890f"),
        (63, "c55856749bef509bdfe6bfebfc7bf4e793e82132"),
        (64, "bede92be29c3874e1b54ddc77988d606fc857a8e"),
        (65, "b05a80522b053d6dc7e0a517d0e70212c7dad11f"),
        (119, "504e27376a6e0f0dba8295b85cb25dc4dfa17d23"),
        (120, "82134b02fb3f702491be9bed581eeab59334acb2"),
        (128, "a09133e6730ffe899efb70204cb5646cd5dc24ee"),
    ];
    for (n, want) in cases {
        assert_eq!(hex(&sha1(&pattern(n))), want, "length {n}");
    }
}

#[test]
fn sha1_incremental_split_at_every_offset() {
    let msg = pattern(130);
    let want = "6e95f38fbdd38454ab4370ca87d628b526515950";
    assert_eq!(hex(&sha1(&msg)), want);
    for cut in 0..=msg.len() {
        let mut h = Sha1::new();
        h.update(&msg[..cut]);
        h.update(&msg[cut..]);
        assert_eq!(hex(&h.finalize()), want, "split at {cut}");
    }
    let mut h = Sha1::new();
    for b in &msg {
        h.update(core::slice::from_ref(b));
    }
    assert_eq!(hex(&h.finalize()), want, "byte at a time");
}
