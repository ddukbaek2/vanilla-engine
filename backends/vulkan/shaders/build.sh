#!/bin/bash
#==============================================================================
# 장치가 스스로 그리는 네모의 셰이더(quads.vert, quads.frag)를 SPIR-V 로 짓는다. (갈래마다 파일 하나, SPIR-V 1.3)
# - 쓰는 법: build.sh [glslangValidator 의 경로]  (주지 않으면 PATH 의 것, spirv-opt 와 spirv-val 도 PATH 에 있어야 한다)
# - 지은 것은 크레이트가 include_bytes 로 품는다. quads.sha256 은 지은 글의 해시이고, 크레이트의 시험이 글과 맞는지 본다.
#==============================================================================
set -e
place="$(cd "$(dirname "$0")" && pwd)"
compiler="${1:-glslangValidator}"
build() {
	"$compiler" --quiet -V --target-env vulkan1.1 "-DKIND=$3" -o "$place/$2.spv" "$place/$1"
	spirv-opt -O --strip-debug "$place/$2.spv" -o "$place/$2.spv"
	spirv-val --target-env vulkan1.1 "$place/$2.spv"
}
build quads.vert quadVertex 0
kind=1
for name in copyFloat copyVolume copyInteger copyDepth resolveDepth copyStencilBit resolveStencilBit clearFloat clearInteger; do
	build quads.frag "$name" "$kind"
	kind=$((kind + 1))
done
cat "$place/quads.vert" "$place/quads.frag" | shasum -a 256 | cut -c1-64 | tr -d '\n' > "$place/quads.sha256"
ls -l "$place"
