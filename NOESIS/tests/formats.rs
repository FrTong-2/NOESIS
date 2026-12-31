//! Byte-level interoperability checks with the distributed Python-built corpus.
use noesis_nvm::formats::{pack, unpack, MAX_PACKAGE, MAX_SOURCE};
use noesis_nvm::Program;
use num_bigint::BigInt;
use std::fs;
use std::path::Path;

fn reseal(raw: &mut [u8]) {
    let mut crc = crc32fast::Hasher::new();
    crc.update(&raw[..16]);
    crc.update(&raw[20..]);
    raw[16..20].copy_from_slice(&crc.finalize().to_le_bytes());
}

#[test]
fn shipped_asm_and_bytecode_agree() {
    let mut checked = 0;
    for directory in ["examples", "benchmarks/corpus", "readable"] {
        for item in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(directory)).unwrap() {
            let path = item.unwrap().path();
            if path.extension().and_then(|s| s.to_str()) != Some("nsb") {
                continue;
            }
            let raw = fs::read(&path).unwrap();
            let p = Program::decode(&raw).unwrap();
            assert_eq!(p.encode().unwrap(), raw, "{path:?}");
            let asm = p.dump();
            assert_eq!(Program::assemble(&asm).unwrap().encode().unwrap(), raw);
            if directory != "readable" {
                let src = fs::read_to_string(path.with_extension("nsa")).unwrap();
                assert_eq!(Program::assemble(&src).unwrap().dump(), asm, "{path:?}");
            } else {
                let src = fs::read(path.with_extension("ns")).unwrap();
                let archive = fs::read(path.with_extension("nsp")).unwrap();
                let (source, stored) = unpack(&archive).unwrap();
                assert_eq!(source, src);
                assert_eq!(stored.encode().unwrap(), raw);
            }
            checked += 1;
        }
    }
    assert!(checked >= 44);
}

#[test]
fn sparse_ids_zigzag_and_utf8_round_trip() {
    let bound = (BigInt::from(1) << 4096usize) - 1u32;
    for n in [
        "0",
        "-1",
        "64",
        "-65",
        &bound.to_string(),
        &(-&bound).to_string(),
    ] {
        let src = format!("\u{feff}@ 4_294_967_295\r\n4294967295 ConSt +255 {n} 0 # test\r0 HaLt");
        let p = Program::assemble(&src).unwrap();
        let bytes = p.encode().unwrap();
        assert_eq!(
            Program::decode(&bytes).unwrap().dump(),
            format!("@ 4294967295\n0 halt\n4294967295 const 255 {n} 0\n")
        );
        let original = "\u{feff}# e\u{301} ≠ é   \r\n值 = 1\nout 值".as_bytes();
        let encoded = pack(original, &p).unwrap();
        assert!(encoded.len() <= 20 + bytes.len() + original.len());
        let (restored, stored) = unpack(&encoded).unwrap();
        assert_eq!(restored, original);
        assert_eq!(stored.encode().unwrap(), bytes);
    }
}

#[test]
fn invalid_assembly_is_rejected() {
    for text in [
        "",
        "0 halt",
        "@ 0",
        "@ 0 0\n0 halt",
        "@ 0\n@ 1\n0 halt",
        "@ 0\n0 halt\n0 halt",
        "@ 1\n0 halt",
        "@ 0\n0 jump 3",
        "@ 0\n0 output 1 0",
        "@ 0\n0 halt 1",
        "@ 0\n0 inc 0",
        "@ 0\n0 inc 256 0",
        "@ 0\n0 const 0 --1 0",
        "@ 0\n0 const 0 +_1 0",
        "@ 0\n0 const 0 1_ 0",
        "@ 0\n0 const 0 1__1 0",
        "@ 4294967296\n4294967296 halt",
        "@ -1\n-1 halt",
    ] {
        assert!(Program::assemble(text).is_err(), "{text:?}");
    }
    let too_big = BigInt::from(1) << 4096usize;
    for n in [too_big.clone(), -too_big] {
        assert!(Program::assemble(&format!("@ 0\n0 const 0 {n} 0")).is_err());
    }
    assert!(Program::assemble("@ 0\r\n# note\r\n0 bad")
        .unwrap_err()
        .contains("line 3"));
}

#[test]
fn nsp_rejects_header_corruption_and_malformed_inner_data() {
    let g = Program::assemble("@ 0\n0 halt").unwrap();
    let raw = pack(b"x", &g).unwrap();
    assert_eq!(raw[6], 0);
    assert!(pack(&[0xff], &g).is_err());
    assert!(pack(&vec![b'x'; MAX_SOURCE + 1], &g).is_err());
    assert!(unpack(&vec![0; MAX_PACKAGE + 1]).is_err());
    for i in 0..raw.len() {
        assert!(unpack(&raw[..i]).is_err());
        let mut bad = raw.clone();
        bad[i] ^= 1;
        assert!(unpack(&bad).is_err());
    }
    for i in [0, 4, 5, 6, 7, 10, 15, 20, raw.len() - 1] {
        let mut bad = raw.clone();
        bad[i] ^= 0xff;
        reseal(&mut bad);
        assert!(unpack(&bad).is_err());
    }
}

#[test]
fn nsp_compression_has_a_strict_single_stream_budget() {
    let g = Program::assemble("@ 0\n0 halt").unwrap();
    let original = vec![b'#'; MAX_SOURCE];
    let raw = pack(&original, &g).unwrap();
    assert_eq!(raw[6], 1);
    assert_eq!(unpack(&raw).unwrap().0, original);
    for length in [4096, MAX_SOURCE - 1] {
        let mut bad = raw.clone();
        bad[8..12].copy_from_slice(&(length as u32).to_le_bytes());
        reseal(&mut bad);
        assert!(unpack(&bad).is_err());
    }
    for suffix in [&b"\0"[..], &raw[20..]] {
        let mut bad = raw.clone();
        bad.extend_from_slice(suffix);
        reseal(&mut bad);
        assert!(unpack(&bad).is_err());
    }
    let mut bad = raw.clone();
    *bad.last_mut().unwrap() ^= 1;
    reseal(&mut bad);
    assert!(unpack(&bad).is_err());
    bad.pop();
    reseal(&mut bad);
    assert!(unpack(&bad).is_err());
}
