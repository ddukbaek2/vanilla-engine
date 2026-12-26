#!/bin/bash
#==============================================================================
# 엔진의 예제를 그래픽 백엔드로 짓고 돌린다. (예제 파일은 고치지 않는다)
# - 사용: backends/runexamples.sh <백엔드> [--release] [--target <표적>] [--capture <저장 폴더> <이름표>] [예제 이름...]
#   백엔드는 이 폴더 아래의 크레이트다. (맥의 metal, 윈도우의 directx12) 예제 이름이 없으면 모두다. 윈도우에서는 Git Bash 로 돌린다.
#   --release 는 출시 빌드로 짓는다. --target 은 다른 기계의 것으로 짓는다. (맥에서 directx12 를 x86_64-pc-windows-gnu 로 지어 보는 것) --capture 는 지은 뒤 .github/scripts/captureexamples.cjs 로 숨긴 창에서 돌려 찍는다. (디버그 빌드만)
# - 예제를 백엔드 크레이트의 examples 폴더로 베끼면서 fn main() 의 첫 줄에 그 백엔드의 install() 을 넣는다. 지은 뒤에는 베낀 것을 지운다. (git 은 그 폴더를 보지 않는다)
# - 실행 파일은 target/backends/<백엔드>/debug/examples 에 있다. (표적을 주었으면 <백엔드> 아래에 표적의 이름이 하나 더 있다) 애셋은 지금 폴더에서 읽으므로 엔진의 뿌리에서 돌린다.
#   셰이더는 구운 꾸러미(VANILLA_SHADER_PACK=<파일>)나 그 자리에서 굽는 도구(VANILLA_SHADER_BAKER=<shaderbaker 의 경로>)로 준다.
#   같은 실행 파일을 VANILLA_GRAPHICS_DEVICE=opengl 로 돌리면 OpenGL 이 그린다.
#==============================================================================
set -euo pipefail

# 윈도우의 Git Bash 는 /d/a 꼴의 길을 쓴다. cargo 와 node 가 아는 D:/a 꼴로 받는다. (다른 셸의 pwd 는 -W 를 모른다)
ENGINE_FOLDER="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && { pwd -W 2>/dev/null || pwd; })"
if [ $# -lt 1 ] || [ ! -f "$ENGINE_FOLDER/backends/$1/Cargo.toml" ]; then
	echo "사용: backends/runexamples.sh <백엔드> [--release] [--target <표적>] [--capture <저장 폴더> <이름표>] [예제 이름...]" >&2
	exit 2
fi
BACKEND_NAME="$1"
shift
BACKEND_FOLDER="$ENGINE_FOLDER/backends/$BACKEND_NAME"
EXAMPLE_FOLDER="$BACKEND_FOLDER/examples"
TARGET_FOLDER="$ENGINE_FOLDER/target/backends/$BACKEND_NAME"
PROFILE_OPTION=""
TARGET_OPTIONS=()
BUILD_FOLDER="$TARGET_FOLDER"
CAPTURE_FOLDER=""
CAPTURE_TAG=""
NAME_LIST=()
while [ $# -gt 0 ]; do
	case "$1" in
		--release)
			PROFILE_OPTION="--release"
			shift
			;;
		--target)
			if [ $# -lt 2 ]; then
				echo "--target 에는 표적의 이름이 있어야 한다" >&2
				exit 2
			fi
			TARGET_OPTIONS=(--target "$2")
			BUILD_FOLDER="$TARGET_FOLDER/$2"
			shift 2
			;;
		--capture)
			if [ $# -lt 3 ]; then
				echo "--capture 에는 저장 폴더와 이름표가 있어야 한다" >&2
				exit 2
			fi
			CAPTURE_FOLDER="$2"
			CAPTURE_TAG="$3"
			shift 3
			;;
		*)
			NAME_LIST+=("$1")
			shift
			;;
	esac
done
if [ -n "$CAPTURE_FOLDER" ] && [ -n "$PROFILE_OPTION" ]; then
	echo "찍기는 디버그 빌드로 한다. (--release 를 뺀다)" >&2
	exit 2
fi
if [ ${#NAME_LIST[@]} -eq 0 ]; then
	for SOURCE_PATH in "$ENGINE_FOLDER"/examples/*.rs; do
		NAME_LIST+=("$(basename "$SOURCE_PATH" .rs)")
	done
fi

# 크레이트와 라이브러리의 이름. (Cargo.toml 의 [package] 와 [lib])
PACKAGE_NAME="$(sed -n '/^\[package\]/,/^\[/s/^name = "\(.*\)"/\1/p' "$BACKEND_FOLDER/Cargo.toml")"
LIBRARY_NAME="$(sed -n '/^\[lib\]/,/^\[/s/^name = "\(.*\)"/\1/p' "$BACKEND_FOLDER/Cargo.toml")"

# 베낀 것만 지운다. (남아 있으면 이 크레이트의 cargo test 가 예제까지 짓는다)
remove_copies() {
	for NAME in "${NAME_LIST[@]}"; do
		rm -f "$EXAMPLE_FOLDER/$NAME.rs"
	done
	rmdir "$EXAMPLE_FOLDER" 2>/dev/null || true
}
trap remove_copies EXIT

mkdir -p "$EXAMPLE_FOLDER"
EXAMPLE_OPTIONS=()
for NAME in "${NAME_LIST[@]}"; do
	SOURCE_PATH="$ENGINE_FOLDER/examples/$NAME.rs"
	if ! grep -q '^fn main() {$' "$SOURCE_PATH"; then
		echo "examples/$NAME.rs 에 'fn main() {' 줄이 없다" >&2
		exit 1
	fi
	awk -v line="	$LIBRARY_NAME::install();" '{ print } /^fn main\(\) \{$/ { print line }' "$SOURCE_PATH" > "$EXAMPLE_FOLDER/$NAME.rs"
	EXAMPLE_OPTIONS+=(--example "$NAME")
done

cd "$ENGINE_FOLDER"
# (맥의 옛 bash 는 빈 목록을 모르는 이름으로 친다)
cargo build $PROFILE_OPTION ${TARGET_OPTIONS[@]+"${TARGET_OPTIONS[@]}"} --target-dir "$TARGET_FOLDER" -p "$PACKAGE_NAME" "${EXAMPLE_OPTIONS[@]}"
remove_copies
echo "예제 ${#NAME_LIST[@]} 개: $BUILD_FOLDER/$([ -n "$PROFILE_OPTION" ] && echo release || echo debug)/examples"

if [ -n "$CAPTURE_FOLDER" ]; then
	CARGO_TARGET_DIR="$BUILD_FOLDER" node "$ENGINE_FOLDER/.github/scripts/captureexamples.cjs" "$CAPTURE_FOLDER" "$CAPTURE_TAG" "$(IFS=,; echo "${NAME_LIST[*]}")"
fi
