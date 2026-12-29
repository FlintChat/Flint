#!/usr/bin/env bash
set -euo pipefail

# Remote, unprivileged source sync, backend image build, and guarded API
# activation for technolutions. The activation uses the running Compose file,
# keeps a copy for rollback, and restores the previous image if health fails.

repo_root=/home/scr/flint
repo_url=https://github.com/FlintChat/Flint.git
ref=main
sha=
build_backend=0
activate_api=0

usage() {
    cat >&2 <<'EOF'
Usage: flint-server-update.sh --sha <40-hex-commit> [options]

Options:
  --repo-root <absolute-path>  Checkout location, default /home/scr/flint
  --repo-url <https-url>       Public repository URL
  --ref <branch>               Branch to fetch, default main
  --build-backend              Build orbitchat-api:<sha> with Docker
  --activate-api               Replace the running API after a healthy build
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
        --activate-api) activate_api=1; shift ;;
        -h|--help) usage ;;
        *) echo "Unknown option: $1" >&2; usage ;;
    esac
done

[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "--sha must be a full lowercase commit SHA" >&2; exit 2; }
[[ "$repo_root" == /home/scr/flint || "$repo_root" == /home/scr/flint-* ]] || {
    echo "repo root must stay under /home/scr/flint" >&2
    exit 2
}
[[ "$repo_url" == https://github.com/FlintChat/Flint.git ]] || {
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
if ((build_backend || activate_api)); then
    image="orbitchat-api:$sha"
    docker build --pull=false --label "org.opencontainers.image.revision=$sha" \
        --file "$repo_root/server/Dockerfile" --tag "$image" "$repo_root/server"
    docker image inspect "$image" >/dev/null
fi

activated=0
old_image=
active_compose=
if ((activate_api)); then
    [[ -n "$image" ]] || { echo "API activation requires a backend image" >&2; exit 2; }
    active_compose=$(docker inspect orbitchat-production-api-1 \
        --format '{{index .Config.Labels "com.docker.compose.project.config_files"}}')
    [[ "$active_compose" == /home/scr/* && -f "$active_compose" ]] || {
        echo "Could not identify a safe active Compose file" >&2
        exit 1
    }
    old_image=$(docker inspect orbitchat-production-api-1 --format '{{.Config.Image}}')
    deployment_root="$state_root/deploy-$sha"
    mkdir -p "$deployment_root"
    candidate="$deployment_root/active.compose.json"
    cp -p "$active_compose" "$deployment_root/previous.compose.json"
    python3 - "$active_compose" "$candidate" "$image" <<'PY'
import json
import pathlib
import sys

source, target, image = sys.argv[1:]
compose = json.loads(pathlib.Path(source).read_text(encoding="utf-8"))
compose["services"]["api"]["image"] = image
compose["services"]["migrate"]["image"] = image
pathlib.Path(target).write_text(json.dumps(compose, sort_keys=True) + "\n", encoding="utf-8")
PY
    docker compose -p orbitchat-production -f "$candidate" config --quiet
    docker compose -p orbitchat-production -f "$candidate" run --rm --no-deps migrate
    rollback=0
    if ! docker compose -p orbitchat-production -f "$candidate" up -d --no-deps api; then
        rollback=1
    else
        for _ in {1..60}; do
            state=$(docker inspect orbitchat-production-api-1 --format '{{.State.Status}}' 2>/dev/null || true)
            health=$(docker inspect orbitchat-production-api-1 \
                --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' 2>/dev/null || true)
            if [[ "$state" == running && "$health" == healthy ]]; then
                break
            fi
            sleep 2
        done
        state=$(docker inspect orbitchat-production-api-1 --format '{{.State.Status}}' 2>/dev/null || true)
        health=$(docker inspect orbitchat-production-api-1 \
            --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' 2>/dev/null || true)
        [[ "$state" == running && "$health" == healthy ]] || rollback=1
    fi
    if ((rollback)); then
        docker compose -p orbitchat-production -f "$active_compose" up -d --no-deps api || true
        echo "API activation failed and rollback was requested" >&2
        exit 1
    fi
    activated=1
fi

receipt="$state_root/$sha.json"
python3 - "$receipt" "$repo_root" "$sha" "$image" "$activated" "$old_image" "$active_compose" <<'PY'
import json
import pathlib
import sys

receipt, root, sha, image, activated, old_image, active_compose = sys.argv[1:]
pathlib.Path(receipt).write_text(
    json.dumps(
        {
            "sha": sha,
            "repo_root": root,
            "backend_image": image or None,
            "api_activated": activated == "1",
            "previous_api_image": old_image or None,
            "active_compose": active_compose or None,
        },
        sort_keys=True,
    )
    + "\n",
    encoding="utf-8",
)
PY
printf 'server checkout ready: %s\n' "$sha"
[[ -z "$image" ]] || printf 'backend image ready: %s\n' "$image"
