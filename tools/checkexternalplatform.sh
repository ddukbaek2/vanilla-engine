#!/bin/bash
#==============================================================================
# 바깥 플랫폼 갈래의 컴파일과 의존 검사. (cfg vanilla_external_platform)
# - 1. 바깥 cfg 로 윈도우 대상(x86_64-pc-windows-msvc)에 cargo check 가 오류 없이 끝나는지 본다.
#      윈도우 대상은 데스크탑 윈도우 코드가 딸려 오기 쉬운 자리라 표본으로 쓴다. tls 기능은 C 컴파일러와 대상의 헤더가 필요해 끈다.
# - 2. 바깥 cfg 로 cargo tree 를 돌려 데스크탑 의존(winit, glutin, gilrs, cpal, arboard, sys-locale, objc2, windows)이 없는지 본다.
#      대상 셋(맥, 윈도우, 리눅스)에서 본다. cfg 를 주지 않은 맥에는 그 의존이 있어야 하고(검사가 헛돌지 않는지 보려는 것), 있으면 통과한다.
# - 쓰는 법: tools/checkexternalplatform.sh (저장소 어디서 불러도 된다. 하나라도 어긋나면 0 이 아닌 값으로 끝난다)
#==============================================================================
set -u
cd "$(dirname "$0")/.."

EXTERNAL_CONFIG='build.rustflags=["--cfg","vanilla_external_platform"]'
NORMAL_CONFIG='build.rustflags=[]'
DESKTOP_CRATES='winit|glutin|gilrs|cpal|arboard|sys-locale|objc2|windows'
WINDOWS_TARGET='x86_64-pc-windows-msvc'
FAILED=0

if ! rustup target list --installed | grep -qx "$WINDOWS_TARGET"; then
	rustup target add "$WINDOWS_TARGET" || exit 1
fi

echo "== 1. cargo check ($WINDOWS_TARGET, cfg vanilla_external_platform)"
if cargo check --target "$WINDOWS_TARGET" --no-default-features --config "$EXTERNAL_CONFIG"; then
	echo "OK"
else
	echo "FAIL: 바깥 cfg 의 윈도우 대상 컴파일이 실패했다"
	FAILED=1
fi

# 의존 목록에서 데스크탑 크레이트 이름만 뽑는다. (cargo tree 가 실패하면 빈 목록을 '의존 없음' 으로 잘못 읽지 않게 그 말을 돌려준다)
list_desktop_crates() {
	local tree
	if ! tree=$(cargo tree --target "$1" --no-default-features --config "$2" -p vanilla-engine --prefix none --format '{p}'); then
		echo "cargo-tree-failed"
		return
	fi
	echo "$tree" | awk '{print $1}' | grep -E "^($DESKTOP_CRATES)\$" | sort -u | tr '\n' ' '
}

echo "== 2. cargo tree (데스크탑 의존)"
for TARGET in aarch64-apple-darwin "$WINDOWS_TARGET" x86_64-unknown-linux-gnu; do
	LEAKED=$(list_desktop_crates "$TARGET" "$EXTERNAL_CONFIG")
	if [ -n "$LEAKED" ]; then
		echo "FAIL: $TARGET 바깥 cfg 에 데스크탑 의존이 남았다: $LEAKED"
		FAILED=1
	else
		echo "OK: $TARGET 바깥 cfg 에는 데스크탑 의존이 없다"
	fi
done
PRESENT=$(list_desktop_crates aarch64-apple-darwin "$NORMAL_CONFIG")
if [ -z "$PRESENT" ] || [ "$PRESENT" = "cargo-tree-failed" ]; then
	echo "FAIL: cfg 를 주지 않은 맥에서 데스크탑 의존이 하나도 안 보인다. 검사가 헛돈다"
	FAILED=1
else
	echo "OK: cfg 를 주지 않은 맥에는 있다 ($PRESENT)"
fi

if [ "$FAILED" -ne 0 ]; then
	echo "바깥 플랫폼 검사 실패"
	exit 1
fi
echo "바깥 플랫폼 검사 통과"
