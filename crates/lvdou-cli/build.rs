use std::env;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let model = manifest.join("../../models/lvdou-89kb.lvd");
    let g2p = manifest.join("../../models/g2p.zg2u");
    println!("cargo:rerun-if-changed={}", model.display());
    println!("cargo:rerun-if-changed={}", g2p.display());
    assert!(
        model.exists(),
        "missing embedded model: {}",
        model.display()
    );
    assert!(
        g2p.exists(),
        "missing embedded G2P model: {}",
        g2p.display()
    );
}
