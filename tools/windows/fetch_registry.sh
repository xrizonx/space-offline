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
# Log the observed digests before validation; never regenerate the pins.
python3 -I "$root/tools/check_deps.py" --registry "$scratch/raw/usr/share/cargo/registry" --print-digest
python3 -I "$root/tools/windows/prepare_registry.py" \
    --source "$scratch/raw/usr/share/cargo/registry" --destination "$dest"
echo "Verified audited registry: $dest"
