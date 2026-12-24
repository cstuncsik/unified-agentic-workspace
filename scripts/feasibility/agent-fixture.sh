#!/bin/sh
# One local, offline UAW text task. Synthetic content only.
set -eu
[ -z "${OPENAI_API_KEY-}${ANTHROPIC_API_KEY-}${GITHUB_TOKEN-}${USER-}${HOME-}${NODE_OPTIONS-}" ] || exit 5
case "$1" in
  --uaw-capabilities)
    printf '%s\n' '{"protocol":"uaw-local-1","version":"1.0.0","identity":"Harbor · local fixture","tools":[],"requests":1,"discovery":false,"hooks":false}'
    ;;
  --uaw-once)
    [ "$#" -eq 1 ] || exit 3
    IFS= read -r input
    case "$input" in
      *'"prompt":'*) ;;
      *) exit 4 ;;
    esac
    printf '%s\n' '{"text":"The fixture verified the selected change.","input":21,"output":9,"cost":0}'
    exec /bin/sleep 2
    ;;
  *) exit 2 ;;
esac
