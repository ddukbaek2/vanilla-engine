#!/bin/bash
#==============================================================================
# 장치가 스스로 쓰는 셰이더(src/ownshaders.metal)를 미리 컴파일한다. (글을 고쳤을 때만 돌린다, 애플의 Metal 컴파일러가 있는 맥)
# - src/ownshaders.metallib 와, 그것을 지은 글의 SHA-256(src/ownshaders.sha256)을 쓴다. 시험이 글과 해시가 맞는지 본다.
# - 언어의 판과 가장 낮은 맥은 tools/shaderbaker 가 굽는 것과 같다. 셈은 빠르게 짓는다. (program.rs 의 build_own_library 와 같다)
#==============================================================================
set -euo pipefail
SOURCE_FOLDER="$(cd "$(dirname "${BASH_SOURCE[0]}")/src" && pwd)"
cd "$SOURCE_FOLDER"
xcrun --sdk macosx metal -std=macos-metal2.3 -mmacosx-version-min=11.0 -ffast-math -Wall -Werror -o ownshaders.metallib ownshaders.metal
printf '%s' "$(shasum -a 256 ownshaders.metal | cut -d ' ' -f 1)" > ownshaders.sha256
ls -l ownshaders.metallib
