#!/usr/bin/env bash
set -euo pipefail

# Remote, unprivileged source sync and backend image build for technolutions.
# This script deliberately does not restart production services. A separate,
# reviewed activation step can consume the immutable image tag it reports.

repo_root=/home/scr/flint
repo_url=https://github.com/socir9/Flint.git
ref=main
sha=
build_backend=0

usage() {
    cat >&2 <<'EOF'
Usage: flint-server-update.sh --sha <40-hex-commit> [options]

Options:
  --repo-root <absolute-path>  Checkout location, default /home/scr/flint
  --repo-url <https-url>       Public repository URL
  --ref <branch>               Branch to fetch, default main
  --build-backend              Build orbitchat-api:<sha> with Docker
EOF
    exit 2
}

while (($#)); do
    case "$1" in
        --sha) sha=${2-}; shift 2 ;;
        --repo-root) repo_root=${2-}; shift 2 ;;
        --repo-url) repo_url=${2-}; shift 2 ;;
        --ref) ref=${2-}; shift 2 ;;
        --build-backend) build_backend=1; shift ;;
        -h|--help) usage ;;
        *) echo "Unknown option: $1" >&2; usage ;;
    esac
done

[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "--sha must be a full lowercase commit SHA" >&2; exit 2; }
[[ "$repo_root" == /home/scr/flint || "$repo_root" == /home/scr/flint-* ]] || {
    echo "repo root must stay under /home/scr/flint" >&2
    exit 2
}
[[ "$repo_url" == https://github.com/socir9/Flint.git ]] || {
    echo "unexpected repository URL" >&2
    exit 2
}
[[ "$ref" =~ ^[A-Za-z0-9._/-]+$ && "$ref" != *..* ]] || {
    echo "invalid ref" >&2
    exit 2
}

state_root=/home/scr/flint-update-state
mkdir -p "$state_root"
exec 9>"$state_root/update.lock"
flock -n 9 || { echo "another server update is already running" >&2; exit 75; }

if [[ ! -d "$repo_root/.git" ]]; then
    [[ ! -e "$repo_root" ]] || { echo "refusing to replace non-repository path $repo_root" >&2; exit 1; }
    git clone --filter=blob:none --no-checkout "$repo_url" "$repo_root"
fi

git -C "$repo_root" remote set-url origin "$repo_url"
[[ -z "$(git -C "$repo_root" status --porcelain --untracked-files=all)" ]] || {
    echo "remote checkout is dirty, refusing to overwrite it" >&2
    exit 1
}
git -C "$repo_root" fetch --prune --no-tags origin "$ref"
git -C "$repo_root" cat-file -e "$sha^{commit}" 2>/dev/null || git -C "$repo_root" fetch --no-tags origin "$sha"
git -C "$repo_root" cat-file -e "$sha^{commit}"
git -C "$repo_root" checkout --detach --force "$sha"
git -C "$repo_root" diff --check

image=
if ((build_backend)); then
    image="orbitchat-api:$sha"
    docker build --pull=false --label "org.opencontainers.image.revision=$sha" \
        --file "$repo_root/server/Dockerfile" --tag "$image" "$repo_root/server"
    docker image inspect "$image" >/dev/null
fi

receipt="$state_root/$sha.json"
python3 - "$receipt" "$repo_root" "$sha" "$image" <<'PY'
import json
import pathlib
import sys

receipt, root, sha, image = sys.argv[1:]
pathlib.Path(receipt).write_text(
    json.dumps(
        {"sha": sha, "repo_root": root, "backend_image": image or None},
        sort_keys=True,
    )
    + "\n",
    encoding="utf-8",
)
PY
printf 'server checkout ready: %s\n' "$sha"
[[ -z "$image" ]] || printf 'backend image ready: %s\n' "$image"
