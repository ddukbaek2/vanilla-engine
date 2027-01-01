#!/bin/bash
#==============================================================================
# 테크 데모 여덟의 셰이더 꾸러미를 데모마다 하나씩 굽는다. (판의 데모 묶음에 싣는 것, tools/packagedemos.sh 의 여섯째 인자)
# - 쓰는 법: tools/bakedemoshaders.sh <실행 파일 폴더> <엔진 저장소> <낼 폴더> <표적> [굽는 도구에 그대로 넘길 인자]...
#   예: tools/bakedemoshaders.sh target/release/examples . out/shaders metallib   (맥에 싣는 것, MSL 도 함께 든다)
#       tools/bakedemoshaders.sh target/release/examples . out/shaders-dxil dxil   (윈도우에 싣는 것, 맥에서 구워도 된다)
#       tools/bakedemoshaders.sh target/release/examples . out/shaders-spirv spirv (리눅스에 싣는 것, 맥에서 구워도 된다)
#       tools/bakedemoshaders.sh target/release/examples . out/shaders metallib --metal <metal 의 경로>   (xcrun 이 고르지 않은 Metal 컴파일러로, --dxc 같은 다른 인자도 같다)
# - 실행 파일은 이 기계의 것이다. 데모를 숨긴 창에서 OpenGL 로 돌려 셰이더와 파이프라인을 적고(VANILLA_SHADER_RECORD_PATH), 데모마다 <낼 폴더>/<데모>.shaderpack 으로 굽는다.
#   적은 글은 <낼 폴더>/record/<데모> 에 남는다. 표적을 바꿔 다시 부르면 그것을 쓰고 데모를 다시 돌리지 않는다. (지우거나 데모의 실행 파일이 바뀌면 다시 돌린다)
# - 데모가 화면마다 셰이더를 늦게 지으므로 화면을 모두 지나가게 돌린다. 아래 목록의 한 줄이 한 번의 실행이다: 데모, 돌릴 프레임, 환경 변수들.
#   데모에 화면이나 효과를 더하면 여기도 맞춘다. 품질과 창의 크기가 바뀔 때의 엔진 셰이더는 엔진이 함께 적는다. (src/core/reachableprogram.rs)
# - 굽는 도구는 이 저장소의 tools/shaderbaker 를 지어 쓴다. (glslang, spirv-cross, dxil 이면 dxc, metallib 면 애플의 Metal 컴파일러, tools/TOOLS.md 의 shaderbaker 절)
#==============================================================================
set -euo pipefail
if [ $# -lt 4 ]; then
	echo "쓰는 법: bakedemoshaders.sh <실행 파일 폴더> <엔진 저장소> <낼 폴더> <표적> [굽는 도구에 그대로 넘길 인자]..." >&2
	exit 1
fi
mkdir -p "$3"
executableDirectory="$(cd "$1" && pwd)"; enginePath="$(cd "$2" && pwd)"; outputPath="$(cd "$3" && pwd)"; target="$4"
shift 4 # 남은 것은 굽는 도구의 인자다.
runList="
toonshading 300
toonshading 90 TOONSHADING_SHOT=animation=Dance,expression=happy,hud=1
oldface 90
oldface 60 VANILLA_OLDFACE_OPEN=1 VANILLA_OLDFACE_SET=t0=0,t1=0,t2=0,t3=0,t4=0,t5=0,t6=0,t7=0,t8=0
oldface 60 VANILLA_OLDFACE_OPEN=1 VANILLA_OLDFACE_SET=t0=1,t1=1,t2=1,t3=1,t4=1,t5=1,t6=1,t7=1,t8=1
ancientmountain 300
neonhorizon 300
uishowcase 120
uishowcase 120 VANILLA_EXAMPLE_MODE=shop
uishowcase 120 VANILLA_EXAMPLE_MODE=settings
uishowcase 120 VANILLA_EXAMPLE_MODE=components
particleeffects 1200 VANILLA_EXAMPLE_TOUR=60
timelineshowcase 3000
spriteeffects 1800 VANILLA_EXAMPLE_TOUR=12
"
recordPath="$outputPath/record"
shotPath="$outputPath/shots"
hashTool="shasum -a 256"
if ! command -v shasum > /dev/null; then hashTool="sha256sum"; fi
while read -r demo frames environment; do
	if [ -z "$demo" ]; then continue; fi
	# 다른 실행 파일로 적은 것은 통째로 지운다. (옛 셰이더가 꾸러미에 섞이지 않게, 데모의 실행이 여럿이면 첫 실행에서 한 번 지워진다)
	executableHash="$($hashTool < "$executableDirectory/$demo" | cut -d ' ' -f 1)"
	hashMark="$recordPath/$demo/executable.sha256"
	if [ -d "$recordPath/$demo" ] && [ "$(cat "$hashMark" 2> /dev/null)" != "$executableHash" ]; then rm -rf "${recordPath:?}/$demo"; fi
	# 앞서 끝까지 적은 실행은 건너뛴다.
	doneMark="$recordPath/$demo/$(printf '%s' "$frames $environment" | tr -c 'A-Za-z0-9' '_').done"
	if [ -f "$doneMark" ]; then continue; fi
	mkdir -p "$recordPath/$demo" "$shotPath"
	printf '%s\n' "$executableHash" > "$hashMark"
	echo "적기: $demo $frames 프레임 $environment"
	# 환경 변수의 값에는 빈칸이 없다.
	if ! (cd "$enginePath" && env $environment VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH="$recordPath/$demo" VANILLA_CAPTURE_PATH="$shotPath/${demo}_{frame}.png" VANILLA_CAPTURE_FRAMES="$frames" VANILLA_CAPTURE_EXIT=1 "$executableDirectory/$demo" < /dev/null > "$outputPath/$demo.log" 2>&1); then
		echo "데모가 끝까지 돌지 않았다: $demo ($outputPath/$demo.log)" >&2
		exit 1
	fi
	touch "$doneMark"
done <<< "$runList"
cargo build --release --manifest-path "$enginePath/Cargo.toml" -p vanilla-engine-shaderbaker
baker="$(cargo metadata --format-version 1 --no-deps --manifest-path "$enginePath/Cargo.toml" | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')/release/shaderbaker"
for demo in $(awk 'NF { print $1 }' <<< "$runList" | uniq); do
	"$baker" "$recordPath/$demo" --output "$outputPath/$demo.shaderpack" --target "$target" --quiet "$@"
	echo "구움: $demo.shaderpack $(wc -c < "$outputPath/$demo.shaderpack" | tr -d ' ') 바이트"
done
