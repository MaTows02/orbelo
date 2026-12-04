//! Outil en ligne de commande pour essayer les moteurs sans l'interface :
//! `cargo run --release -p engines --example convert -- to.jpg fichier.pdf [...]`
use engines::registry::{by_id, ALL};
use engines::{run, Ctx, Output};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(id) = args.next() else {
        eprintln!(
            "usage : convert <action> <fichiers...>\nactions : {}",
            ALL.iter().map(|a| a.id).collect::<Vec<_>>().join(", ")
        );
        std::process::exit(2);
    };
    let action = by_id(&id).unwrap_or_else(|| panic!("action inconnue : {id}"));
    let files: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let cancel = AtomicBool::new(false);
    let t = Instant::now();
    let r = run(
        action,
        &files,
        &Ctx {
            cancel: &cancel,
            progress: &|_, _| {},
            out: &Output::default(),
        },
    );
    println!(
        "{} en {:.0} ms",
        action.id,
        t.elapsed().as_secs_f64() * 1000.0
    );
    for o in &r.outputs {
        println!("  créé : {}", o.display());
    }
    for (f, e) in &r.failures {
        println!("  ÉCHEC {} : {e}", f.display());
    }
    for (f, e) in &r.skipped {
        println!("  ignoré {} : {e}", f.display());
    }
    if let (true, Some(p)) = (action.id == "edit.compress", r.saved_percent()) {
        println!(
            "  {} → {} octets ({p:.1} % gagnés)",
            r.bytes_in, r.bytes_out
        );
    }
}
