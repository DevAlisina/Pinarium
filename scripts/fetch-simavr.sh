#!/usr/bin/env bash
set -euo pipefail
destination="$(realpath -m "$1")"
revision=1d227277b3d0039f9faef9ea62880ca3051b14f8
if [[ ! -d "$destination/.git" ]]; then
    mkdir -p "$destination"
    git -C "$destination" init -q
    git -C "$destination" remote add origin https://github.com/buserror/simavr.git
fi
if ! git -C "$destination" cat-file -e "$revision^{commit}" 2>/dev/null; then
    git -C "$destination" fetch --depth=1 origin "$revision"
fi
git -C "$destination" checkout --detach "$revision"
