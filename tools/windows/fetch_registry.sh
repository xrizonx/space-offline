#!/usr/bin/env bash
# Fetch ONLY the admitted Ubuntu source packages into a private scratch tree.
# No Docker, sudo, host package installation or changes to host apt config.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
if [[ $# != 1 ]]; then
    echo "Usage: bash tools/windows/fetch_registry.sh DESTINATION" >&2
    exit 2
fi
dest="$(realpath -m "$1")"
if [[ -e "$dest" || -L "$dest" ]]; then
    echo "Registry destination already exists; verify it or choose another path" >&2
    exit 1
fi
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
key=/usr/share/keyrings/ubuntu-archive-keyring.gpg
test -r "$key"
mkdir -p "$scratch/lists/partial" "$scratch/cache/archives/partial" "$scratch/debs" "$scratch/raw" "$scratch/empty"
touch "$scratch/status"
printf 'deb [arch=amd64 signed-by=%s] https://archive.ubuntu.com/ubuntu resolute universe\n' "$key" > "$scratch/sources.list"
# APT_CONFIG is read before system configuration; point every relevant
# directory at scratch so the runner's installed packages and lists are untouched.
cat > "$scratch/apt.conf" <<EOF
Dir::Etc::Main "/dev/null";
Dir::Etc::Parts "$scratch/empty";
Dir::Etc::sourcelist "$scratch/sources.list";
Dir::Etc::sourceparts "$scratch/empty";
Dir::Etc::preferences "/dev/null";
Dir::Etc::preferencesparts "$scratch/empty";
Dir::State::status "$scratch/status";
Dir::State::lists "$scratch/lists";
Dir::Cache "$scratch/cache";
Dir::Cache::archives "$scratch/cache/archives";
APT::Architecture "amd64";
APT::Architectures { "amd64"; };
APT::Sandbox::User "$(id -un)";
APT::Get::AllowUnauthenticated "false";
Acquire::AllowInsecureRepositories "false";
Acquire::Check-Valid-Until "true";
Acquire::Languages "none";
Acquire::Retries "3";
EOF
export APT_CONFIG="$scratch/apt.conf"
apt-get update -o APT::Update::Error-Mode=any
(
    cd "$scratch/debs"
    apt-get download \
      librust-cfg-if-dev=1.0.4-1 \
      librust-getrandom-dev=0.2.15-4 \
      librust-libc-dev=0.2.178-2
)
# dpkg-deb only unpacks; it does not execute package maintainer scripts.
for package in "$scratch/debs/"*.deb; do
    dpkg-deb --show "$package"
    dpkg-deb --extract "$package" "$scratch/raw"
done
raw="$scratch/raw/usr/share/cargo/registry"
expected="$(awk -F '\t' '$1=="libc" && $2=="0.2.178" {print $3}' "$root/server/deps.digest")"
[[ "$expected" =~ ^[a-f0-9]{64}$ ]]
digest() {
    python3 -I - "$root" "$1" <<'PY'
import importlib.util
import pathlib
import sys
spec = importlib.util.spec_from_file_location("check_deps", pathlib.Path(sys.argv[1]) / "tools/check_deps.py")
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
print(mod.tree_digest(pathlib.Path(sys.argv[2])))
PY
}
actual="$(digest "$raw/libc-0.2.178")"
echo "libc amd64: $actual; expected $expected"
if [[ "$actual" != "$expected" ]]; then
    # Some distribution package builds contain architecture-dependent
    # metadata. Only the exact already-approved tree is eligible; foreign
    # packages are unpacked as data, never installed or executed.
    printf 'deb [arch=amd64v3,i386 signed-by=%s] https://archive.ubuntu.com/ubuntu resolute universe\n' "$key" >> "$scratch/sources.list"
    printf 'deb [arch=arm64,armhf,ppc64el,riscv64,s390x signed-by=%s] https://ports.ubuntu.com/ubuntu-ports resolute universe\n' "$key" >> "$scratch/sources.list"
    # Keep the architecture list explicit. Signed metadata validates every
    # download; the existing repository digest still decides acceptance.
    cat >> "$scratch/apt.conf" <<'EOF'
APT::Architectures { "amd64v3"; "i386"; "arm64"; "armhf"; "ppc64el"; "riscv64"; "s390x"; };
EOF
    apt-get update -o APT::Update::Error-Mode=any
    for arch in amd64v3 i386 arm64 armhf ppc64el riscv64 s390x; do
        candidate="$scratch/candidate-$arch"
        mkdir -p "$candidate"
        if ! (cd "$candidate" && apt-get download "librust-libc-dev:$arch=0.2.178-2"); then
            echo "No authenticated libc package available for $arch" >&2
            continue
        fi
        dpkg-deb --extract "$candidate/"*.deb "$candidate/raw"
        crate="$candidate/raw/usr/share/cargo/registry/libc-0.2.178"
        test -d "$crate" || continue
        actual="$(digest "$crate")"
        echo "libc $arch: $actual; expected $expected"
        if [[ "$actual" == "$expected" ]]; then
            # Move only within the disposable scratch tree.
            mv "$raw/libc-0.2.178" "$scratch/rejected-libc"
            mv "$crate" "$raw/libc-0.2.178"
            echo "Matched audited libc from signed Ubuntu $arch package"
            break
        fi
    done
fi
if [[ "$actual" != "$expected" ]]; then
    echo "No exact audited libc tree found; refusing to build. Obtain original registry or arrange owner-reviewed dependency provenance update." >&2
    exit 1
fi
python3 -I "$root/tools/windows/prepare_registry.py" \
    --source "$raw" --destination "$dest"
echo "Verified audited registry: $dest"
