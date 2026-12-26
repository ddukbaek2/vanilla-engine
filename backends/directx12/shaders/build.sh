#!/bin/bash
#==============================================================================
# 장치가 스스로 그리는 네모의 셰이더(quads.hlsl)를 DXIL 로 짓는다. (함수마다 파일 하나, 셰이더 모델 6.0)
# - 쓰는 법: build.sh [dxc 의 경로]  (주지 않으면 PATH 의 dxc, 1.8.2505 부터의 판이어야 윈도우가 받는 해시가 든다)
# - 지은 것은 크레이트가 include_bytes 로 품는다. quads.sha256 은 지은 글의 해시이고, 크레이트의 시험이 글과 맞는지 본다.
#==============================================================================
set -e
place="$(cd "$(dirname "$0")" && pwd)"
compiler="${1:-dxc}"
build() {
	"$compiler" -nologo -T "$1" -E "$2" -O3 -Qstrip_debug -Qstrip_reflect -Fo "$place/$2.dxil" "$place/quads.hlsl"
}
build vs_6_0 quadVertex
for name in copyFloat copyVolume copyInteger copyDepth resolveDepth copyStencilBit resolveStencilBit clearFloat clearInteger; do
	build ps_6_0 "$name"
done
shasum -a 256 "$place/quads.hlsl" | cut -c1-64 | tr -d '\n' > "$place/quads.sha256"
ls -l "$place"
