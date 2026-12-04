#!/bin/sh
# Vérifie, teste et produit les fichiers distribuables d'Orbelo depuis Linux
# (compilation croisée, chaîne GNU MinGW-w64, binaires autonomes).
#
# Prérequis développeur : rustup target add x86_64-pc-windows-gnu
#                         sudo apt install gcc-mingw-w64-x86-64
# Résultat dans dist/ : orbelo.exe, Orbelo-Setup-<version>.exe,
# Orbelo-<version>-portable.zip, SHA256SUMS.txt
set -eu
cd "$(dirname "$0")/.."
T=x86_64-pc-windows-gnu
cargo fmt --all -- --check
cargo clippy --release --all-targets -- -D warnings
cargo clippy --release --target $T -p orbelo -p setup -p install -- -D warnings
cargo test --release -p radial-core -p fileops -p engines -p settings -p install -p setup -p xtask
cargo xtask dist --target $T
ls -l dist
