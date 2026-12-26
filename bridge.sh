#!/usr/bin/env bash
set -eu
CDPATH='' cd -- "$(dirname "$0")"

bridges=(./target/release/bridge ./result/bin/codr-bridge)

# A separate Codex process can't inherit the environment from nix run.
# Only accept a packaged Codr bridge from the workspace hint, never a command.
hint=.codr/bridge-path
if [[ ! -L .codr && -f $hint && ! -L $hint ]] &&
    IFS= read -r path < "$hint" &&
    [[ $path =~ ^/nix/store/[0-9a-z]{32}-codr-[a-zA-Z0-9.+_-]+/bin/codr-bridge$ ]]; then
    bridges=("$path" "${bridges[@]}")
fi

for bridge in "${bridges[@]}"; do
    if [[ -f $bridge && -x $bridge ]]; then
        exec "$bridge" "$@"
    fi
done

# Unrelated prompts should be silent even before the first build.
if [[ ${1-} == hook ]]; then
    exit 0
fi
echo 'Codr bridge unavailable. Start the workspace with nix run . or build it with Cargo.' >&2
exit 1
