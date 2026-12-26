#!/bin/bash
#==============================================================================
# 바깥 플랫폼 갈래의 컴파일과 의존 검사(cfg vanilla_external_platform)와, 엔진 밖의 크레이트가 그래픽 장치를 끼우는 확인.
# - 1. 바깥 cfg 로 윈도우 대상(x86_64-pc-windows-msvc)에 cargo check 가 오류 없이 끝나는지 본다.
#      윈도우 대상은 데스크탑 윈도우 코드가 딸려 오기 쉬운 자리라 표본으로 쓴다. tls 기능은 C 컴파일러와 대상의 헤더가 필요해 끈다.
# - 2. 바깥 cfg 로 cargo tree 를 돌려 데스크탑 의존(winit, glutin, gilrs, cpal, arboard, sys-locale, objc2, windows)이 없는지 본다.
#      대상 셋(맥, 윈도우, 리눅스)에서 본다. cfg 를 주지 않은 맥에는 그 의존이 있어야 하고(검사가 헛돌지 않는지 보려는 것), 있으면 통과한다.
# - 3, 4. 엔진의 작업 공간 밖에 있는 크레이트(tools/externalgraphicsdevice)가 공개된 이름만으로 그래픽 장치를 지어 끼우고 끝까지 도는지 본다. 장치는 부른 수를 세고 엔진의 빈 장치에 넘기는 것이라 GPU 를 쓰지 않는다.
#      데스크탑 길(install_graphics_device)은 다섯을 돌린다: 끼운 장치, 검사 장치를 겹친 것, 도중에 장치를 잃는 것, 짓지 못해 OpenGL 로 물러서는 것, 환경 변수가 끼운 것을 이기는 것. 창은 숨긴다. (화면 서버가 없는 리눅스에서는 건너뛴다)
#      바깥 플랫폼 길(PlatformGraphicSource::Device)은 창 없이 돈다.
#      의존은 엔진의 Cargo.lock 을 베껴 그대로 쓴다. 지은 것은 target/externalgraphicsdevice 에 둔다.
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

DEVICE_CRATE='tools/externalgraphicsdevice'
DEVICE_TARGET='target/externalgraphicsdevice'
DEVICE_PROGRAM="$DEVICE_TARGET/debug/externalgraphicsdevice"
cp Cargo.lock "$DEVICE_CRATE/Cargo.lock"

# 확인 크레이트를 짓는다. (cfg 를 고르는 설정을 받는다)
build_device_crate() {
	cargo build --manifest-path "$DEVICE_CRATE/Cargo.toml" --target-dir "$DEVICE_TARGET" --config "$1"
}

# 확인 크레이트를 한 번 돌린다. (이름, 인자, 앞에 줄 환경 변수들) 찍기 모드라 창이 숨고, 찍을 프레임은 끝난 뒤라 그림은 나오지 않는다.
run_device_crate() {
	local name="$1" mode="$2" output
	shift 2
	if output=$(env VANILLA_CAPTURE_PATH="$DEVICE_TARGET/unused.png" VANILLA_CAPTURE_FRAMES=100000 "$@" "$DEVICE_PROGRAM" $mode 2>&1) && echo "$output" | grep -q '^OK' && ! echo "$output" | grep -q '어긋남: '; then
		echo "$name: $(echo "$output" | grep '^OK')"
	else
		echo "FAIL: $name"
		echo "$output" | grep -v '찍기 진행' | tail -20
		FAILED=1
	fi
}

echo "== 3. 엔진 밖의 그래픽 장치 (install_graphics_device)"
if [ "$(uname)" = "Linux" ] && [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
	echo "건너뜀: 화면 서버가 없다"
elif build_device_crate "$NORMAL_CONFIG"; then
	run_device_crate "끼운 장치" install
	run_device_crate "검사 장치를 겹친 것" install VANILLA_GRAPHICS_DEVICE_CHECK=1
	run_device_crate "잃었다 되살아난 장치" install VANILLA_GRAPHICS_DEVICE_CHECK=1 VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=2
	run_device_crate "짓지 못한 장치" fail
	run_device_crate "환경 변수" ignore VANILLA_GRAPHICS_DEVICE=opengl
else
	echo "FAIL: 데스크탑의 확인 크레이트를 짓지 못했다"
	FAILED=1
fi

echo "== 4. 엔진 밖의 그래픽 장치 (PlatformGraphicSource::Device, cfg vanilla_external_platform)"
if build_device_crate "$EXTERNAL_CONFIG"; then
	run_device_crate "바깥 플랫폼의 장치" ""
	run_device_crate "검사 장치를 겹친 것" "" VANILLA_GRAPHICS_DEVICE_CHECK=1
	run_device_crate "잃었다 되살아난 장치" "" VANILLA_GRAPHICS_DEVICE_CHECK=1 VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=2
else
	echo "FAIL: 바깥 플랫폼의 확인 크레이트를 짓지 못했다"
	FAILED=1
fi

if [ "$FAILED" -ne 0 ]; then
	echo "바깥 플랫폼 검사 실패"
	exit 1
fi
echo "바깥 플랫폼 검사 통과"
