//! CLI helper for testing: cargo run -p gpx-core --example convert -- in.gpx outdir
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input = std::fs::read(&args[1]).expect("read input gpx");
    let outdir = Path::new(&args[2]);
    std::fs::create_dir_all(outdir).unwrap();
    let base = Path::new(&args[1])
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let data = gpx_core::parse_gpx(&input).expect("parse gpx");
    println!("summary: {:?}", data.summary());
    for fmt in ["kml", "kmz", "xlsx"] {
        let bytes = gpx_core::convert(&input, fmt, &base).expect("convert");
        let path = outdir.join(format!("{base}.{fmt}"));
        std::fs::write(&path, &bytes).unwrap();
        println!("wrote {} ({} bytes)", path.display(), bytes.len());
    }
}
