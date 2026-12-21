//! QA B13b: the gRPC method cache on disk: broken or huge files, the
//! descriptors alone (no metadata or tokens), keys per URL / proto.
use super::cache;
use super::wire::Method;

fn methods(dir: &std::path::Path) -> Vec<Method> {
    std::fs::write(
        dir.join("svc.proto"),
        "syntax = \"proto3\";\npackage qa;\nmessage Req { string token = 1; }\nservice Svc { rpc Call(Req) returns (Req); }\n",
    )
    .unwrap();
    let pool = protox::Compiler::new([dir])
        .unwrap()
        .open_files(["svc.proto"])
        .unwrap()
        .descriptor_pool();
    pool.services()
        .flat_map(|s| s.methods().map(Method::new).collect::<Vec<_>>())
        .collect()
}

#[test]
fn cache_files_hold_descriptors_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let url = "grpcs://user:Sup3rSecret@api.example.com:443?token=abc";
    let key = cache::key(true, url, "", None).unwrap();
    cache::save(&store, &key, &methods(dir.path())).unwrap();
    let files: Vec<_> = std::fs::read_dir(&store)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        !name.contains("Secret") && !name.contains("example"),
        "{name}"
    );
    let bytes = std::fs::read(&files[0]).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(!text.contains("Sup3rSecret") && !text.contains("token=abc"));
    assert!(text.contains("qa.Svc") || text.contains("Svc"));
    // Different URLs and protos do not share a file.
    let other = cache::key(true, "grpc://other:1", "", None).unwrap();
    assert!(cache::load(&store, &other).is_none());
    let a = cache::key(false, "", "svc.proto", Some(std::path::Path::new("/a"))).unwrap();
    let b = cache::key(false, "", "svc.proto", Some(std::path::Path::new("/b"))).unwrap();
    assert_ne!(a, b);
    // Saving no methods writes nothing.
    cache::save(&store, &other, &[]).unwrap();
    assert!(cache::load(&store, &other).is_none());
}

#[test]
fn broken_files_never_panic_and_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let key = cache::key(true, "grpc://h:1", "", None).unwrap();
    cache::save(&store, &key, &methods(dir.path())).unwrap();
    let file = std::fs::read_dir(&store)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let good = std::fs::read(&file).unwrap();
    let mut seed: u32 = 12345;
    // An empty file decodes as a pool without methods.
    let mut variants: Vec<Vec<u8>> = vec![
        Vec::new(),
        good[..good.len() / 2].to_vec(),
        good[..good.len() - 1].to_vec(),
        vec![0xff; 64],
        b"not protobuf at all".to_vec(),
    ];
    for _ in 0..200 {
        let mut v = good.clone();
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let i = (seed as usize) % v.len();
            v[i] = (seed >> 16) as u8;
        }
        variants.push(v);
    }
    for bytes in variants {
        std::fs::write(&file, &bytes).unwrap();
        let result = std::panic::catch_unwind(|| cache::load(&store, &key));
        assert!(result.is_ok(), "panic on {} bytes", bytes.len());
    }
    // Garbage that does not decode is removed.
    std::fs::write(&file, [0xffu8; 64]).unwrap();
    assert!(cache::load(&store, &key).is_none());
    assert!(!file.exists());
    // Over the size cap: not read (sparse file).
    let f = std::fs::File::create(&file).unwrap();
    f.set_len(32 * 1024 * 1024 + 1).unwrap();
    drop(f);
    assert!(cache::load(&store, &key).is_none());
}
