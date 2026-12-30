#!/bin/sh
# Puts what "cargo build --release --workspace" made into packages, in the folder dist. Needs nfpm and python3.
set -eu
cd "$(dirname "$0")/../.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
export VERSION
mkdir -p dist
python3 packaging/licenses.py x86_64-unknown-linux-gnu target/LIBRARIES.txt
for kind in deb rpm archlinux; do nfpm package --config packaging/linux/nfpm.yaml --packager "$kind" --target dist; done

# For all other distributions: the same files with a script that installs them
name=padcuts-$VERSION-linux-x86_64
rm -rf "target/$name"
mkdir -p "target/$name"
cp target/release/padcuts target/release/padcuts-keys icon.svg LICENSE target/LIBRARIES.txt packaging/linux/padcuts.desktop \
    packaging/linux/70-padcuts.rules packaging/linux/install.sh packaging/linux/after-install.sh packaging/linux/before-remove.sh "target/$name"
tar -czf "dist/$name.tar.gz" --owner=0 --group=0 -C target "$name"
ls -l dist
