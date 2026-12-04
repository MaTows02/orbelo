//! Régénère docs/EXTENSIONS.md :
//! `cargo run -p engines --example extensions > docs/EXTENSIONS.md`
fn main() {
    print!("{}", engines::registry::extensions_markdown());
}
