# 도구

## projecttemplate
새 게임 프로젝트의 틀. (Cargo.toml, src/main.rs, assets/, 엔진 워크스페이스에서는 exclude 로 뺀 독립 패키지)
```bash
cp -R tools/projecttemplate ../mygame   # 복사한 뒤 Cargo.toml 의 name 을 게임 이름으로 바꾼다
cargo run --manifest-path ../mygame/Cargo.toml
```
- 빈 씬 하나에 엔진 이름과 사이트 링크만 그린다. 게임 콘텐츠는 없다.
- main.rs 는 `vanilla_nativegraphics::install()` 로 시작한다. 맥은 Metal, 윈도우는 DirectX 12, 리눅스는 Vulkan 으로 그린다. 그것으로 개발하려면 굽는 도구를 한 번 깐다. (shaderbaker 절, 없으면 OpenGL 로 돈다)
- Cargo.toml 은 엔진을 git 으로 받는다. (판을 묶으려면 tag, 엔진 저장소를 옆에 두고 고치려면 path 로 바꾼다)
- main.rs 에 `quality_level: Some(QualityLevel::High)` 한 줄이 드러나 있다. vanilla-engine 트랙 기본 셋업은 보통에서 높음이고, 낮음, 보통, 최고도 고를 수 있다. 처음 값이 이 게임의 처음 화면이다.
- 원본 vanilla.js 의 `node tools/project.cjs create` 에 해당한다.

## apidoc
엔진 API 문서 자료(JSON)를 뽑는 도구. (워크스페이스 크레이트 vanilla-engine-apidoc, syn 과 serde_json 만 씀, vanilla.js 의 tools/apidoc.cjs 와 같은 자료 꼴)
```bash
cargo run -p vanilla-engine-apidoc -- <판> [--date YYYY-MM-DD] [--counterpart <vanilla.js 의 docs/api/<판>.json>]
cargo run -p vanilla-engine-apidoc -- <판> --check
cargo run -p vanilla-engine-apidoc -- <판> --missing [--only <경로 앞>] [--exclude <경로 앞>]
cargo run -p vanilla-engine-apidoc -- <판> --gaps [--only <경로 앞>] [--exclude <경로 앞>]
```
- 첫 줄: src/lib.rs 에서 pub mod 와 pub use 로 밖에서 닿는 공개 API(구조체, 트레이트, 꼴 별칭, 열거, 함수, 상수, 내보낸 매크로, 다시 내보낸 반사 매크로)를 읽어 docs/api/<판>.json 을 쓴다. pub(crate) 와 닿지 않는 모듈의 것은 뺀다. (닿지 않는 모듈의 것도 pub use 로 내보냈으면 넣는다) pub mod 사슬로 닿는 묶음 모듈(아래 모듈을 둔 모듈, vanilla::ui, vanilla::graphics3d::toon 같은)은 아이템이 없어도 모듈 설명이나 예제가 있으면 모듈로 둔다. (크레이트 뿌리는 두지 않는다)
- 초안 모듈(이름이 experimental 이거나 experimental/ 로 시작하는 것, vanilla::experimental 아래)은 자료와 짝 표에 넣지 않는다. 밖에서 닿지 않는 모듈의 아이템을 초안 모듈에서만 다시 내보냈으면(platform/audio/pannermath 를 experimental::spatialaudio 로만 내보낸 것 같은) 그 아이템도 초안이다. 초안을 가리키는 counterpart 와 짝 표 항목도 뺀다. 코드 품질은 그대로 본다: --check 는 자료 파일과 따로 초안 모듈을 메모리에서 지어 꼴과 빈 칸을 보고("초안 모듈(자료에 넣지 않음)" 줄), --gaps, --missing, doctest 는 초안도 본다. 초안 예제에는 그림 표시를 달지 않는다. (달면 --check 가 자료에 없는 그림으로 알린다)
- 자료 꼴은 vanilla.js 와 같다. { engine, version, date, modules: [ { name, summary, examples, classes, functions, enums } ] } 이고 설명 칸은 모두 { ko, en } 이다. 러스트 판에서 더한 것:
  - 클래스 자리에 struct, trait, 꼴 별칭(type)을 두고 kind 칸으로 가른다. 꼴 별칭은 signature 칸에 정의를 둔다. traits 는 구현한 트레이트(derive 포함, 트레이트는 상위 트레이트)다. extends 는 없다.
  - 멤버 kind: self 를 받는 함수는 method, 받지 않는 연관 함수는 static, 그 가운데 new 는 constructor, 연관 상수는 static, 공개 필드는 field. 모듈 함수는 원본처럼 method, 모듈 상수와 static 은 field.
  - 열거에 impl 블록의 공개 함수가 있으면 members 칸에 둔다. 값의 value 는 적은 판별 값이나 품은 꼴(Number(f32) 같은)이고 없으면 칸이 없다.
  - counterpart 는 클래스, 열거, 멤버, 함수에 붙는다. { engine: "vanilla.js", module, class, name } (없는 칸은 뺀다)
  - source 는 클래스와 열거에도 붙는다.
- 설명은 rustdoc 문서 주석에서 읽는다. 첫 절이 설명, `# 인자` 의 `` - `이름`: 설명 `` 이 인자 설명, `# 돌려줌` 이 돌려줌 설명, `# 예제` 의 코드 칸이 예제(바로 앞 한 줄 글이 제목, rustdoc 이 숨기는 `# ` 줄은 뺀다)다. 코드 칸 바로 뒤 줄의 `<!-- image: <파일 이름> -->` 은 그 예제의 그림이다. (아래 '예제와 가이드 그림') 문서 주석이 없으면 `//====` 머리 주석 글을 설명으로 쓴다. 꼴은 ARCHITECTURE.md 8장 '코드 꼴'의 문서 주석.
- ko 는 문서 주석 원문(긴 줄표와 가운뎃점만 쉼표로 바꿈)이고 마크다운 그대로다. en 은 docs/api/translation.en.json(ko 원문 → en) 표에서 가져온다. 표에 없는 ko 는 en 을 빈 글로 두고 몇 개인지 알린다. 한글이 없는 글은 그대로 en 이 된다.
- since 는 v0.3.2 태그(러스트 판 첫 release)의 소스에서 같은 타입에 같은 이름의 멤버(모듈 함수는 같은 이름)가 있으면 "0.3.2", 없으면 그 판이다. 이름은 밑줄과 대소문자를 빼고 비교한다. (0.3.2 의 이름은 camelCase 였다)
- date 는 --date, UPDATE.md 의 "# <판> (YYYY-MM-DD)", 이미 있는 자료의 날짜, 오늘(한국 시각) 차례로 정한다.
- counterpart 는 docs/api/counterpart.<판>.json 의 짝이다. --counterpart 에 vanilla.js 의 자료를 주면 이름으로 짝을 찾아 그 표를 다시 쓴다. (클래스와 열거는 같은 이름, 이름 끝 Base 를 뗀 이름의 멤버도 본다. 멤버는 snake_case 를 camelCase 로, 밑줄과 대소문자를 뺀 이름, get_ / set_ / is_ / has_ 를 뗀 속성과 필드, new 와 constructor. 모듈 함수는 같은 마지막 경로 조각의 모듈을 먼저 고른다) 표는 { engine, counterpartEngine, version, items: [ { "vanilla-engine": { module, class, name }, "vanilla.js": { module, class, name } } ] } 이고, vanilla.js 쪽 자료가 러스트 짝을 채울 때도 쓴다.
- --missing: 표에 없는 ko 글 목록을 JSON 배열로 낸다. 옮긴 것을 translation.en.json 에 더하고 첫 줄을 다시 돌려 en 빈 칸을 0 으로 만든다.
- 첫 줄은 가이드 doctest 장 목록 tools/apidoc/src/guide.rs 도 다시 쓴다.
- --check: docs/api/<판>.json 의 꼴(설명 칸이 { ko, en } 인지, kind, since, 예제 칸, 예제 코드에 한글, 예제 그림)을 검사하고 모듈, 클래스(종류별), 멤버(종류별), 인자, 함수, 열거 수와 짝 수, ko 빈 칸(갈래별), en 빈 칸, 예제 수, since 분포를 찍는다. 필드와 상수의 returns 는 꼴만 담는 칸이라 설명이 비어도 세지 않는다. 가이드는 ko 와 en 의 파일 이름과 코드 칸이 같은지, rust 코드 칸과 en 본문에 한글이 없는지, 업데이트 문서가 있는지, 가이드 doctest 장 목록이 장 파일과 맞는지, 자료와 문서에 긴 줄표나 가운뎃점이 없는지 본다. 그림은 아래 '예제와 가이드 그림'. 오류가 있으면 끝 코드가 1 이다.
- --gaps: 소스에서 문서가 빈 곳을 파일마다 찍는다. 공개 API 의 빈 설명(모듈 요약, 클래스 요약, 멤버, 인자, 돌려줌, 열거와 그 값), 없는 인자를 적은 곳, 예제 없는 구조체와 트레이트, 제 예제도 클래스 예제도 없는 모듈(아이템이 없는 묶음 모듈은 빼고), src 의 모든 함수 가운데 문서 주석도 머리 주석도 없는 것. 줄 번호는 이름:줄 로 찍는다.
- --only, --exclude: --missing, --gaps 가 볼 소스를 저장소 기준 경로의 앞부분으로 거른다. (src/ui/, src/base/rect.rs 처럼, 여러 번 줄 수 있다)

### 예제와 가이드 그림
- 그림은 docs/guide/<판>/images/<파일 이름> 에 둔다. 가이드 ko, en 과 API 예제가 같이 쓴다. 파일 이름은 영문 소문자, 숫자, 점, 밑줄, 하이픈에 .webp, .png, .jpg, .gif 다. (blend-modes.webp 같은) 가로 1600px 이하, 한 장 500KB 안쪽, 되도록 webp. (vanilla.js 와 같은 꼴, 웹 도구 그림은 두 저장소가 같은 파일을 쓴다)
- API 예제: `# 예제` 의 코드 칸을 닫는 줄 바로 뒤에 `<!-- image: <파일 이름> -->` 한 줄을 둔다. HTML 주석이라 rustdoc 페이지에 보이지 않고 경고도 없다. 자료의 그 예제에 `"image": "<파일 이름>"`(파일 이름만) 칸이 붙는다. 대체 글은 사이트가 예제 제목(en)을 쓴다.
  ```text
  /// # 예제
  /// 더하기 섞기로 빛 겹치기
  /// ```rust,no_run
  /// ...
  /// ```
  /// <!-- image: blend-modes.webp -->
  ```
- 가이드: 본문에 `![설명](../images/<파일 이름>)`. md 파일 옆 폴더 기준 경로라 GitHub 에서도 보인다. ko 와 en 은 같은 그림을 같은 차례로 쓴다.
- 자료를 쓸 때 코드 칸 바로 뒤가 아닌 그림 표시(예제 절 밖, 제목 글 뒤, 한 예제에 둘)는 그림을 붙이지 못해 이름을 알리고 끝 코드가 1 이다.
- --check 는 예제 그림과 가이드 그림의 파일 이름 꼴과 파일이 있는지, src 와 macros/src 의 그림 표시가 모두 자료에 들었는지, 가이드 ko 와 en 의 그림이 같은지 보고, 그림 수와 아무도 쓰지 않는 그림 파일 수를 찍는다.

### 예제 검사
- API 예제는 문서 주석의 코드 칸이라 `cargo test --doc` 이 엔진에 대고 컴파일하고 돌린다. 창이나 GL 이 있어야 하면 `rust,no_run` 으로 컴파일만 한다.
- 가이드(docs/guide/<판>/ko/*.md)의 rust 코드 칸은 이 크레이트의 라이브러리 자리(tools/apidoc/src/lib.rs)가 doctest 로 검사한다. 장 목록 tools/apidoc/src/guide.rs 는 첫 줄(자료 쓰기)이 장 파일마다 include_str 문서 속성으로 다시 쓰고 --check 가 맞는지 본다. (빌드 스크립트로 짓지 않는 것은 여러 작업 사본이 빌드 폴더를 같이 쓰면 빌드 스크립트 결과가 다른 사본의 것으로 덮여서다) `cargo test --doc -p vanilla-engine-apidoc` (장 하나는 `-- Guide08Drawing` 처럼 파일 이름을 이은 이름으로 거른다) en 가이드의 코드 칸은 ko 와 같아야 한다. (--check)
- 가이드(docs/guide/<판>/ko, en)와 업데이트(docs/update/<판>.ko.md, .en.md)는 손으로 옮긴다. 업데이트 ko 는 UPDATE.md 의 그 판 절이다.

## CI (플랫폼 확인)
GitHub Actions 의 `.github/workflows/platforms.yml` 은 손으로만 돈다(workflow_dispatch). 고친 것은 먼저 로컬(맥 본디, 로제타 x86_64, 도커 리눅스, 윈도우는 교차 컴파일 검사)에서 확인하고, 문제가 없을 때 윈도우, 리눅스 마지막 확인으로 한 번 돌린다. CI 로 문제를 찾거나 고치며 되풀이해 돌리지 않는다. 맥은 로컬 기계로 확인하므로 맥 러너는 쓰지 않는다.
- 데스크탑 둘: 윈도우 서버(windows-latest), 우분투(ubuntu-latest, X11 은 Xvfb, 웨이랜드는 weston headless). 원본 vanilla.js 의 같은 이름 갈래(없으면 dev)를 옆에 받는다. (예제 애셋과 견줄 페이지)
  - `cargo test --workspace`, `cargo build --examples`, 데스크탑 플랫폼 시험(`cargo test --test desktopplatform -- --ignored`, 같은 기계의 크롬이 찍은 `tests/assets/systemfont/chromemeasure.cjs` 값과 견준다)
  - 예제 찍기: GPU 가 없어 메사 llvmpipe 소프트웨어 GL 로 그린다. (리눅스는 Xvfb 의 GLX 와 웨이랜드 EGL, 윈도우는 llvmpipe 만 든 메사 opengl32.dll 을 예제 실행 파일 옆에 둔다)
  - 소리: 가상 장치(LABSN/sound-ci-helpers: 리눅스 PulseAudio, 윈도우 VB-CABLE)로 audiotone 을 돌리고, `tests/assets/*/chrome*.cjs` 로 그 기계의 크롬 기대값을 다시 찍어 `cargo test --lib matches_chrome` 으로 견준다.
  - 원본 예제 견주기: 원본 예제 페이지를 헤드리스 크롬(WebGL 은 SwiftShader)으로 찍어 러스트 예제 그림과 화소 차이를 낸다.
  - 리눅스 라이브러리 시험이 신호로 죽으면 gdb 로 다시 돌려 죽은 스레드(시험 이름)와 백트레이스를 남긴다.
  - 결과(그림, 로그, 크롬 값)는 `platforms-<이름표>` 아티팩트로 올린다.
- 웹: `cargo build --target wasm32-unknown-unknown --examples`
- `.github/scripts/captureexamples.cjs <저장 폴더> <이름표> [예제,...]`: 빌드한 `target/debug/examples` 를 찍기 모드(VANILLA_CAPTURE_PATH, VANILLA_CAPTURE_FRAMES, VANILLA_CAPTURE_EXIT)로 돌려 그림과 로그, `<이름표>_capture.json` 을 남긴다. 원본과 같은 장면의 예제는 원본 쿼리와 같은 값의 환경 변수를 준다. (PHYSICS2D_PRESTEP 같은) VANILLA_CI_CAPTURE_TIMEOUT 은 예제마다의 제한 시간 상한(초)이다.
- `.github/scripts/chromecompare.cjs <vanilla.js 폴더> <그림 폴더> <이름표>`: 원본 예제 다섯(toonstyle, toonmaterial, skeleton2d, physics2d, tilemapshowcase)을 같은 크기와 기기 배율로 찍어 RGB 평균 절대 차이(0 ~ 1), 가장 큰 차이, 2 와 16 을 넘는 화소 몫, 차이 그림(4 배)을 남긴다. puppeteer-core 와 pngjs 를 NODE_PATH 로 준다.

## licenses
제3자 라이선스 고지 모음 THIRD_PARTY_LICENSES.md 를 짓는 도구. (워크스페이스 크레이트 vanilla-engine-licenses, serde_json 만 씀, cargo-about 같은 바깥 도구 없이 cargo metadata 와 각 크레이트의 라이선스 파일을 읽는다)
```bash
cargo run -p vanilla-engine-licenses                                   # 이 저장소의 THIRD_PARTY_LICENSES.md 쓰기
cargo run -p vanilla-engine-licenses -- --check                        # 파일이 지금 의존과 같은지 (다르면 끝 코드 1)
cargo run -p vanilla-engine-licenses -- --manifest-path <Cargo.toml> --out <파일> [--all-features]   # 그 패키지(게임)의 의존을 모은 파일
```
- 대상: x86_64-pc-windows-msvc, aarch64-pc-windows-msvc, x86_64-apple-darwin, aarch64-apple-darwin, x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu, wasm32-unknown-unknown 마다 `cargo metadata --filter-platform` 을 읽어 합친다. 뿌리 패키지(가상 워크스페이스면 기본 멤버)에서 일반 의존과 빌드 의존으로 닿는 크레이트를 모으고, 개발 의존과 뿌리 워크스페이스의 멤버는 뺀다.
- 라이선스 파일: 크레이트 폴더 뿌리의 LICENSE, LICENCE, COPYING, COPYRIGHT, NOTICE, UNLICENSE 가 든 이름의 파일, LICENSES 폴더, Cargo.toml 의 license-file. 갈래는 파일 이름(LICENSE-MIT, LICENSE-APACHE 같은)으로, 이름에 없으면 글의 표준 문구로 읽는다.
- 라이선스 식: SPDX 식을 읽어 OR 는 하나를 고른다. 크레이트에 그 전문 파일이 있는 것을 먼저, 그 가운데 표기 의무가 가벼운 차례(CC0-1.0, Unlicense, 0BSD, MIT-0, MIT, ISC, BSD-2-Clause, BSD-3-Clause, Zlib, BSL-1.0, Apache-2.0, Unicode, CDLA-Permissive-2.0, MPL-2.0, 그 밖, GPL 계열)로 고른다. AND 는 모두, WITH 는 예외 이름을 함께 적는다. 옛 꼴의 `MIT/Apache-2.0` 은 OR 다.
- 싣는 것: 고른 라이선스의 전문 파일, NOTICE 와 COPYRIGHT 파일(늘). 갈래를 읽지 못한 파일은 OR 가 없는 식이거나 고른 라이선스의 전문을 못 찾았을 때 싣는다. 같은 글은 한 번만 싣고 크레이트마다 T 번호로 가리킨다. 저작권 줄은 실은 파일에서 읽고, 없으면 Cargo.toml 의 authors 를 적는다.
- 크레이트에 고른 라이선스의 파일이 없으면 SPDX 표준 전문(tools/licenses/texts 의 MIT, Apache-2.0, BSL-1.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib)을 싣고, 틀이 있는 라이선스는 authors 로 지은 저작권 줄을 붙이고 그렇게 했다고 적는다. 표준 전문도 없으면 알림을 찍는다.
- MPL-2.0, GPL 계열처럼 실행 파일로 내도 소스를 받을 곳을 알려야 하는 라이선스는 crates.io 판 주소와 저장소를 적는다. (MPL-2.0 3.2 절 (a))
- 표기 의무가 없는 라이선스(CC0-1.0, Unlicense, 0BSD, MIT-0)로 쓰는 크레이트는 끝 절에 한 줄씩만 둔다.
- 실린 자료 절: 크레이트가 아닌 제3자 자료(소스에 옮겨 온 셈, 자료 파일)는 THIRD_PARTY_LICENSES.md 의 두 표시 줄(`<!-- vanilla-engine-licenses: bundled materials begin -->`, `end -->`) 사이에 손으로 쓴다. 다시 지을 때 그 사이는 그대로 남는다. (짓는 파일이 .md 면 그 파일에서, 아니면 워크스페이스 뿌리의 THIRD_PARTY_LICENSES.md 에서 읽는다) 의존 크레이트 폴더의 THIRD_PARTY_LICENSES.md 에 그 절이 있으면(게임이 쓰는 vanilla-engine 같은) "Materials bundled in <크레이트> <판>" 아래 싣는다.
- 개인 경로(~/.cargo 같은)와 시각은 쓰지 않는다. 의존이 같으면 같은 파일이 나와 --check 로 견줄 수 있다.

## checkexternalplatform.sh
바깥 플랫폼 갈래(cfg vanilla_external_platform)의 컴파일과 의존 검사와, 엔진 밖의 크레이트가 그래픽 장치를 끼우는 확인.
```bash
tools/checkexternalplatform.sh
```
- 바깥 cfg 로 윈도우 대상(x86_64-pc-windows-msvc)에 `cargo check --no-default-features` 가 오류 없이 끝나는지, 바깥 cfg 의 `cargo tree` 에 데스크탑 의존(winit, glutin, gilrs, cpal, arboard, sys-locale, objc2, windows)이 맥, 윈도우, 리눅스 세 대상 모두에서 없는지 본다. cfg 를 주지 않은 맥에는 그 의존이 보여야 검사가 헛돌지 않은 것이므로 그것도 본다. 하나라도 어긋나면 0 이 아닌 값으로 끝난다.
- 윈도우 대상이 안 깔려 있으면 rustup 으로 깐다. 쓰고 나서 교차 대상 폴더는 tools/engine/rust/cleantarget.sh 가 치운다.
- 엔진의 작업 공간 밖에 있는 크레이트 tools/externalgraphicsdevice 를 데스크탑과 바깥 cfg 로 지어 돌린다. 공개된 이름만으로 `GraphicsDevice` 를 구현한 가장 작은 장치(부른 수를 세고 빈 장치에 넘긴다)를 `install_graphics_device` 와 `PlatformGraphicSource::Device` 로 끼워 다섯 프레임을 그리고, 프레임과 패스의 차례와 화면의 크기를 본다. 장치를 짓지 못해 OpenGL 로 물러서는 것과 환경 변수가 끼운 것을 이기는 것도 본다. 창은 숨긴다. 의존은 엔진의 Cargo.lock 을 베껴 쓰고, 지은 것은 target/externalgraphicsdevice 에 둔다.
- 바깥 크레이트가 플랫폼을 붙이는 법은 docs/platform/external-platform.md, 그래픽 장치를 끼우는 법은 docs/platform/external-graphics-device.md.

## backends/runexamples.sh
엔진의 예제를 고른 그래픽 백엔드로 짓고 돌린다. 예제 파일은 고치지 않는다. 그 운영체제가 처음부터 고르는 백엔드(맥의 metal, 윈도우의 directx12, 리눅스의 vulkan)면 `cargo run --example` 로 된다.
```bash
backends/runexamples.sh <백엔드> [--release] [--capture <저장 폴더> <이름표>] [예제 이름...]
```
- 백엔드는 backends 아래의 크레이트다. (metal, directx12, vulkan) 예제를 그 크레이트의 examples 폴더로 베끼면서 `vanilla_nativegraphics::install()` 을 그 백엔드의 `install()` 로 바꿔 짓고, 지은 뒤 베낀 것을 지운다. 예제 이름이 없으면 모두다.
- 실행 파일은 target/backends/<백엔드>/debug(--release 면 release)/examples 에 있다. 애셋을 지금 폴더에서 읽으므로 엔진의 뿌리에서 돌린다. 셰이더는 VANILLA_SHADER_BAKER 나 VANILLA_SHADER_PACK 으로 준다. (shaderbaker 절)
- `--capture` 를 주면 .github/scripts/captureexamples.cjs 가 숨긴 창에서 돌려 찍는다. 같은 실행 파일을 `VANILLA_GRAPHICS_DEVICE=opengl` 로 돌린 것이 기준이고, `VANILLA_GRAPHICS_DEVICE_CHECK=1` 이면 검사 장치가 약속을 본다.

## gdkpackage
게임 폴더를 엑스박스 PC 꾸러미(MSIXVC2)로 묶는 도구. (워크스페이스 크레이트 vanilla-engine-gdkpackage)
```bash
cargo run -p vanilla-engine-gdkpackage -- <gdk.json> --content <게임 폴더> --gdk <GDK 폴더> [--gdk <GDK 폴더>] --out <낼 폴더> [--msixvc1 [--key <key.lekb>]]
```
- 게임 폴더에 출시 빌드 실행 파일, 자산, 로고 PNG 를 먼저 둔다. 도구는 거기에 MicrosoftGame.config 를 쓰고 GDK 의 DLL 을 옮긴 뒤 makepkg 로 묶는다. 윈도우가 아니면 설정 파일까지만 하고 명령을 찍는다.
- GDK 는 이 저장소에 없다. 마이크로소프트에서 받아 약관에 동의한 뒤, 설치한 폴더나 NuGet 꾸러미(Microsoft.GDK.Windows, Microsoft.GDK.Core)를 푼 폴더를 --gdk 로 준다.
- gdk.json (파트너 센터의 제품 설정에서 옮겨 적는다. 로고 경로는 게임 폴더 기준, 번호 셋은 엑스박스 서비스를 쓸 때)
```json
{
	"identityName": "Company.Game", "publisher": "CN=...", "version": "1.0.0.0", "executable": "game.exe",
	"displayName": "Game", "publisherDisplayName": "Company", "description": "Game", "backgroundColor": "#000000",
	"storeLogo": "logo/store.png", "square150x150Logo": "logo/150.png", "square44x44Logo": "logo/44.png", "square480x480Logo": "logo/480.png", "splashScreenImage": "logo/splash.png",
	"usesXboxServices": true, "titleId": "0123ABCD", "msaAppId": "0000000000000000", "storeId": "9NXXXXXXXXXX"
}
```
- titleId 와 msaAppId 를 주면 사용자 모형을 '로그인한 사용자가 도는 동안 바뀌지 않음'(AdvancedUserModel false)으로 적는다. 시작할 때 운영체제가 로그인을 맡고, 로그아웃하면 게임을 끝낸다. 그래서 게임 안에 계정을 고르는 화면이 없어도 된다.
- 로고 크기: 스토어 100x100, 150x150, 44x44, 480x480, 시작 화면 1920x1080.
- 낼 폴더에 꾸러미(.msixvc)와 제출 검사 기록(Validator_*.xml)이 나온다. 개발 기계에는 `wdapp install <꾸러미>` 로 깐다.
- --msixvc1 은 앞 꼴인 MSIXVC 다. 2027 년 10 월에 없어질 꼴이라고 makepkg 가 알린다. 스토어에 낼 것은 `makepkg genkey` 로 지은 열쇠를 --key 로 준다. (MSIXVC2 는 스토어가 암호화를 맡아 열쇠가 없다)
- 게임 코드는 GdkPlatformService 를 Engine::set_platform_service 에 끼운다. (src/platform/service/gdk.rs)

## 씬 에디터
3D 씬 파일(`.scene3d.json`) 를 배치해 저장하는 3D 편집기(웹 도구). 두 엔진이 같이 쓴다. (원본 vanilla.js 저장소의 tools/sceneviewer, 여는 곳: https://vanillapunch.com/tools/editor/sceneviewer/ )
- 내려받은 씬 파일은 `Scene3D::load_from_url` 이나 `Scene3D::create_from_files` 로 읽는다. 같은 씬 파일과 모델 파일이면 도구와 같은 화면이다.
- 주소 꼬리(scene, model, clip, time, capture)와 씬 템플릿 여섯(empty, studio, outdoor, toon, realistic, example)은 원본 tools/TOOLS.md 의 '씬 에디터' 절, 씬 파일의 꼴은 ARCHITECTURE.md 6 장의 '3D 씬 파일'.

## lightbaker
라이트맵과 라이트 프로브를 굽는 도구. (워크스페이스 크레이트 vanilla-engine-lightbaker, CPU 경로 추적, 엔진과 serde_json 과 png 와 libm 만 씀, 엔진 라이브러리는 이 도구를 모른다)
```bash
cargo run --release -p vanilla-engine-lightbaker -- <장면.json> --out <낼 폴더> [--threads <수>] [--samples <수>] [--bounces <수>] [--points <자리.json>] [--quiet]
```
- 장면 자료는 두 엔진의 LightBakeScene 이 쓴다. (정적 물체의 모형 배열이나 .glb 파일, 재질의 바탕색과 빛남, 빛, 하늘, 라이트 프로브 격자, 설정) 결과 폴더는 두 엔진의 LightmapBake 가 읽는다.
- 나오는 파일: lightmap.json(물체마다의 자리와 펼친 UV), lightmap<번호>.ktx2(RGBA16F), lightmap<번호>.png(RGBM, 낮은 품질 단계용), lightmap<번호>_direction.png(방향), lightprobes.json(LightProbeGroup 의 자료), <모형>.lightmap.glb(두 번째 UV 가 없던 .glb 에 TEXCOORD_1 을 넣은 것)
- 설정(처음 값): texelsPerUnit 월드 1 마다의 텍셀 수(16), maximumSize 아틀라스 한 변의 상한(1024), padding 조각 사이의 텍셀(4), sampleCount 텍셀마다의 표본(256), bounceCount 튕기는 수(4), seed 씨앗(1), isDenoised 잡음 거르기(참), isDirectional 방향 라이트맵(참), probeSampleCount 프로브마다의 표본(4096).
- --samples 와 --bounces 는 자료의 설정 대신 쓴다. (빠르게 미리 볼 때) --threads 는 스레드 수이고 몇으로 해도 결과가 바이트까지 같다. --points 는 확인용으로, 자리 목록마다 라이트맵을 거치지 않은 답을 points.json 에 쓴다.
- 벽을 사이에 두고 밝기가 크게 다른 두 방을 한 바닥이 가로지르면 벽 두께가 텍셀 둘보다 두꺼워야 빛이 새지 않는다. (얇으면 texelsPerUnit 을 올리거나 방마다 바닥을 나눈다)
- 이음매 맞추기: 매끈하게 이어진 면(자리와 노멀이 같은 모서리)을 UV 조각 둘이 나눠 가지면, 두 쪽의 쌍선형 읽기가 같아지게 모서리의 텍셀과 여백을 최소 제곱으로 푼다. 색과 방향 라이트맵을 함께 맞춘다. (유니티의 Stitch Seams) 물체마다 LightBakeScene 의 stitchesLightmapSeams(러스트 stitches_lightmap_seams)로 켜고 끄고 처음은 켬이다. 각진 모서리, 물체와 물체 사이, 벽 속에 묻힌 모서리, 한쪽이 둘로 갈린 모서리(T 꼴)는 맞추지 않는다. 굽는 동안 맞추기 앞과 뒤의 차이를 알린다.
- 면은 감기의 앞면만 빛을 튕긴다. 뒷면은 검은 면이고, 양면으로 구우려면 재질의 면 버리기를 끈다. 알파 시험으로 뚫린 자리도 막힌 것으로 본다.
- .glb 는 뼈대와 모프가 없는 노드를 모두 합쳐 물체 하나로 굽는다. 파일에 TEXCOORD_1 이 있으면 그것을 쓰니, 파일 안의 모든 모형이 0 ~ 1 의 자리를 나눠 가져야 한다. (겹치면 알린다) 빛나는 작은 면이나 해가 또렷한 .hdr 하늘은 표본 수를 올린다.
- 원본 vanilla.js 의 `node tools/lightbaker.mjs` 가 이 도구를 부른다. 원본의 씬 에디터는 이 라이브러리를 wasm 으로 지은 것(src/web.rs)을 웹 워커에서 돌린다. 삼각 함수와 지수는 libm 으로 셈해 운영체제와 웹에서 결과가 바이트까지 같다. 굽는 셈을 고쳤으면 원본의 `node tools/sceneviewer/buildlightbaker.mjs` 로 wasm 을 다시 짓는다.
- 시험: `cargo test -p vanilla-engine-lightbaker` (답을 손으로 아는 장면: 하늘, 흰 화로, 점광의 식, 형태 계수, 벽 너머, 스레드 수, 나눠 거르기, 이음매)

## shaderbaker
셰이더를 굽는 도구. (워크스페이스 크레이트 vanilla-engine-shaderbaker, 엔진만 의존하고 엔진 라이브러리는 이 도구를 모른다) GLSL ES 3.00 의 정점과 조각 글을 Metal 의 MSL 2.3, DirectX 12 의 DXIL(셰이더 모델 6.0), Vulkan 의 SPIR-V 1.3 과 되비추기 자료(유니폼, 샘플러, 속성의 이름과 타입과 자리)로 옮겨 꾸러미(.shaderpack) 하나를 쓴다. OpenGL 과 웹은 글을 그대로 짓기 때문에 쓰지 않는다. OpenGL 이 아닌 그래픽 장치가 두 글의 SHA-256 으로 이 꾸러미에서 찾는다.
```bash
# 1. 게임을 데스크탑에서 OpenGL 로 돌려 짓는 셰이더와 그리는 파이프라인을 모두 적는다. (여러 번 돌려도 겹치지 않는다)
VANILLA_SHADER_RECORD_PATH=<글 폴더> <게임>
# 2. 굽는다.
cargo run --release -p vanilla-engine-shaderbaker -- <글 폴더>... --output <파일.shaderpack> [--target msl,metallib,dxil,spirv] [--merge <앞서 구운 꾸러미>] [--integer-attribute <이름>]... [--hlsl-folder <폴더>] [--glslang <경로>] [--spirv-cross <경로>] [--dxc <경로>] [--metal <경로>] [--threads <수>] [--quiet]
# 3. 들여다본다. (이름이나 해시의 앞자리를 주면 되비추기 자료와 파이프라인과 옮긴 글, DXIL 은 드나드는 값)
cargo run --release -p vanilla-engine-shaderbaker -- inspect <꾸러미> [이름이나 해시의 앞자리]
```
- 글 폴더에는 짝마다 <이름>.vert 와 <이름>.frag 가 있다. 엔진이 적은 것에는 지을 때의 이름을 담은 <이름>.label 도 있다. 엔진이 스스로 짓는 프로그램과 미리 짓기(ShaderWarmer, prewarm), 게임의 ShaderProgram, ShaderSprite, FullscreenPass 와 재질 조각까지 적힌다. 게임이 GL 함수(create_shader)로 직접 지은 프로그램은 적히지 않는다.
  - 품질 설정의 단계와 항목, 창의 크기와 비, 렌더 배율, 화면의 멀티샘플, 기계의 한도가 바뀌면 엔진이 지을 셰이더는 그 실행에 나오지 않아도 함께 적힌다. 어느 품질로 적어도 된다. 렌더러의 것은 그 렌더러를 쓴 게임에서만, 그 실행이 그린 재질과 빛에서 나올 수 있는 것이 적힌다. 그런 짝에는 빈 파일 <이름>.unbuilt 가 붙고, 꾸러미에 실리지만 게임이 켜질 때 미리 짓지 않는다. 품질과 창을 바꾸지 않는 게임은 `VANILLA_SHADER_RECORD_UNBUILT=0` 으로 끄고 적어 꾸러미를 줄인다.
  - 게임의 내용(재질, 켠 효과, 빛의 꼴)은 그 실행에서 쓴 것만 적힌다. 적지 않은 셰이더는 꾸러미에 없어 그 기능이 그려지지 않으므로, 게임의 화면과 효과를 골고루 지나가며 적는다. 툰의 기능을 더는 품질 항목 ToonFeatureMask 는 네 단계의 값과 지금 값만 적히니, 게임이 다른 값을 고르게 하면 그 값으로도 적는다.
- 글을 옮기는 glslang 과 spirv-cross 는 프로그램으로 부른다. 맥은 `brew install glslang spirv-cross`, 윈도우는 `winget install KhronosGroup.VulkanSDK`, 리눅스는 `sudo apt install glslang-tools spirv-cross`. spirv-val(맥은 `brew install spirv-tools`)이 있으면 SPIR-V 를 검사한다. 확인한 판은 glslang 16.7.0 과 2026-12-02 의 spirv-cross 다.
- 적은 폴더에는 짝마다의 글 말고도 그 셰이더로 그린 파이프라인의 꼴이 파일 하나씩(*.pipeline) 있다. 꾸러미에 함께 실려, OpenGL 이 아닌 그래픽 장치가 게임이 켜질 때 뒤에서 미리 짓는다. 처음 그리는 순간에 서지 않게 하는 것이다. 파이프라인은 그 실행에서 그린 것만 적히므로, 게임의 화면과 효과와 품질 단계를 골고루 지나가며 적을수록 빠지는 것이 준다. 빠진 것은 그리는 순간에 짓는다. (자세한 것은 docs/platform/external-graphics-device.md 의 9.1 절)
  - 데스크탑에서 적기를 켜면 OpenGL 을 바로 부르지 않고 엔진의 OpenGL 장치를 끼운 길(VANILLA_GRAPHICS_DEVICE=opengl-explicit)로 돈다. OpenGL 을 바로 부르는 길은 파이프라인을 모르기 때문이고, 그림은 바이트까지 같다. 안드로이드와 iOS 에서 적으면 글만 적힌다.
  - 여러 번 돌린 폴더, 다른 기계에서 적은 폴더를 한꺼번에 주거나 파일을 합쳐도 된다. 새 파이프라인만 늘었으면 `--merge` 가 셰이더를 다시 굽지 않는다.
- metallib 는 애플의 Metal 컴파일러(xcrun metal)로 MSL 을 미리 컴파일한 것이다. 맥의 게임이 설치하고 처음 켤 때 MSL 을 컴파일하는 시간이 없어진다. `--target` 을 주지 않으면 그 컴파일러가 있는 기계에서만 저절로 굽고, 고르면 있어야 한다. 까는 법은 Xcode 와 `xcodebuild -downloadComponent MetalToolchain` 이다. MSL 도 늘 함께 실려, 읽지 못하는 맥에서는 글로 짓는다. 맥 11 부터 읽게 짓는다. 컴파일러는 저장소에도 꾸러미에도 넣지 않는다. 확인한 판은 32023.922 다.
- DXIL 은 마이크로소프트의 DirectX Shader Compiler(dxc)가 짓는다. 그래서 `--target` 에 dxil 이 있을 때만(주지 않으면 있다) dxc 가 PATH 에 있어야 한다. 윈도우는 `winget install Microsoft.DirectX.ShaderCompiler`, 맥은 LunarG 의 Vulkan SDK(https://vulkan.lunarg.com/sdk/home), 리눅스는 그 SDK 나 https://github.com/microsoft/DirectXShaderCompiler/releases 의 linux_dxc 묶음이다. 확인한 판은 맥의 1.10.0.5607 이다. 1.8.2505 부터의 판은 스스로 검증하고 해시를 넣는다. 해시가 없는 DXIL 은 윈도우가 받지 않으므로, 그런 것을 내는 dxc 면 까닭을 말하고 굽지 않는다.
- 이 프로그램들은 엔진과 게임에 실리지 않는다. 라이선스: dxc 는 LLVM 의 University of Illinois/NCSA 다. glslang 은 부분마다 BSD(3 절, 2 절), MIT, Apache 2.0, Bison 예외가 붙은 GPL 3 이고 전처리기에는 NVIDIA 의 조건이 더 있다. SPIRV-Cross 와 SPIRV-Tools 는 Apache 2.0 이다. 도구가 낸 MSL 에는 SPIRV-Cross 가 넣는 짧은 도움 함수(spvUnsafeArray 같은 것)가 들 수 있다.
- 같은 글이면 몇 번을, 몇 스레드로 구워도 바이트까지 같은 꾸러미가 나온다. (시각과 경로를 넣지 않는다) --merge 는 앞 꾸러미의 짝과 표적을 합치고, 도구와 glslang 의 판이 같은 짝은 다시 굽지 않는다. (DXIL 을 청했으면 dxc 의, metallib 를 청했으면 metal 의 판도 본다) spirv-cross 는 제 판을 말하지 않으므로, 그것만 올렸을 때는 --merge 없이 처음부터 굽는다. 도구의 판이 다른 꾸러미를 합치면 글 폴더에 있는 짝만 다시 구워지고 나머지는 옛 판으로 구운 채 남는다. 꾸러미에는 지금 판 하나만 적히므로, 그런 짝이 있으면 몇 개인지 표준 오류에 알린다. 그때는 글 폴더를 모두 주고 --merge 없이 새로 굽는다.
- DirectX 12 에 없는 것 둘은 짝에 덧붙인 셰이더(변형)로 푼다. 그래픽 장치가 정점 꼴과 도형을 보고 고른다.
  - 16 비트 정수를 실수로 읽는 정점 속성: `vertexJoints` 라는 이름의 실수 속성(엔진의 스킨 메시가 관절 번호를 넣는 이름)을 읽는 정점 셰이더마다 그 속성을 정수로 받는 것을 하나 더 짓는다. 게임이 다른 이름의 속성도 그렇게 넣으면 `--integer-attribute <이름>` 으로 더한다.
  - 점: gl_PointSize 를 쓰는 셰이더마다 점을 사각형으로 펼치는 것을 하나 더 짓는다. 크기와 자르기와 gl_PointCoord 는 OpenGL ES 3.0 과 같다.
- `--hlsl-folder <폴더>` 를 주면 DXIL 로 짓기 앞의 HLSL 글(셰이더 모델 5.1 의 글)을 `<정점 해시 16 글자>-<조각 해시 16 글자>.vert.hlsl` 과 `.frag.hlsl` 로 쓴다. 변형은 해시 뒤에 `.integer` 나 `.point` 가 붙는다. 저마다의 컴파일러로 짓는 그래픽 장치와 디버그에 쓰고, 표적과 상관없이 나오며 dxc 가 없어도 된다.
- 하나가 틀려도 나머지를 끝까지 굽고, 틀린 짝마다 원래 글의 줄 번호와 그 줄을 적고 끝 코드 1 이다.
- 개발 중에는 꾸러미에 없는 짝을 그 자리에서 굽는다. `cargo install --path tools/shaderbaker` 로 한 번 깔아 두면 디버그 빌드의 게임이 PATH 에서 찾아 쓴다. (glslang 과 spirv-cross, DXIL 이면 dxc 까지 PATH 에 있을 때만) 출시 빌드나 다른 자리의 도구는 `VANILLA_SHADER_BAKER=<shaderbaker 의 경로>` 로 준다. 구운 것은 `VANILLA_SHADER_CACHE=<폴더>`(없으면 임시 폴더의 vanilla-shader-cache)에 남는다. 짝 하나에 DXIL 이 약 0.1 초다. (맥 M2 Pro, 릴리스 빌드) ShaderPackLibrary 를 쓰는 장치가 그렇게 찾는다. (backends/metal) 출시하는 게임은 꾸러미를 `shaders.shaderpack` 이라는 이름으로 실행 파일 옆이나 맥 앱 묶음의 Resources 에 둔다. 프로그램 여럿이 한 폴더에 있으면 `<실행 파일의 이름>.shaderpack` 으로 저마다 둔다. (ShaderPackLibrary::find_installed, 다른 자리면 VANILLA_SHADER_PACK=<파일>)
- 게임의 셰이더도 반복문 안에서는 밉이 없는 텍스처(그림자 지도, 깊이 판, 화면 판)를 `textureLod(..., 0.0)` 으로 읽는다. `texture()` 로 읽으면 윈도우의 셰이더 컴파일러가 반복문을 펼치느라 오래 걸리거나 짓지 못할 수 있다. 줄일 때와 늘릴 때의 거르기가 같은 텍스처면 그림도 같다.
- 받지 못하는 것: 단계 하나에 샘플러 16 개 넘게, 유니폼 블록의 배열. HLSL 은 유니폼 구조체의 칸을 빈틈없이 채우므로, 구조체 안에서 vec2 가 8 바이트에 저절로 맞지 않으면 까닭을 말하고 굽지 않는다. (구조체 밖의 유니폼은 상관없다)
- 꾸러미의 꼴, 묶는 자리의 번호, 축과 깊이에서 그래픽 장치가 맞출 것은 src/core/graphicsdevice/shaderpack.rs 의 머리말에 있다.
- 시험: `cargo test -p vanilla-engine-shaderbaker`. glslang 과 spirv-cross 와 dxc 와 (맥에서는) metal 이 없으면 그것이 드는 시험은 건너뛰었다고 적는다. (`VANILLA_REQUIRE_SHADER_TOOLS=1` 이면 건너뛰지 않고 실패한다) 맥에서는 엔진의 셰이더 모두를 떠내 굽고, 되비추기 자료를 진짜 GL 의 답과 견주고, MSL 을 Metal 로 파이프라인까지 짓고, 장면 열하나를 GL 과 Metal 로 그려 견준다. DXIL 은 엔진의 셰이더 모두를 지어 해시와 두 단계의 이음과 묶는 자원이 되비추기 자료에 있는지 본다. GitHub Actions 의 'DirectX 12 확인' 에서 work 를 '셰이더' 로 고르면 윈도우의 dxc 로도 굽는다.

## 테크 데모 묶음
판(릴리스)에 붙이는 데모 여덟의 실행 파일과 자산과 실행 스크립트를 압축 파일 하나로 만든다.
```bash
cargo build --release --example toonshading --example oldface --example ancientmountain --example neonhorizon --example uishowcase --example particleeffects --example timelineshowcase --example spriteeffects
tools/bakedemoshaders.sh target/release/examples . out/shaders metallib                          # 맥: 데모마다 셰이더 꾸러미 하나
tools/packagedemos.sh <판> macos-universal <실행 파일 폴더> . out out/shaders
```
- 맥의 데모는 Metal, 윈도우의 데모는 DirectX 12, 리눅스의 데모는 Vulkan 으로 그리므로 꾸러미가 꼭 든다. bakedemoshaders.sh 가 데모를 숨긴 창에서 OpenGL 로 돌리며 화면을 모두 지나가고, 그때 적힌 셰이더와 파이프라인을 `<데모>.shaderpack` 으로 굽는다. 적은 것은 남겨 두어 표적을 바꿔 다시 구울 때(`dxil`, `spirv`) 데모를 다시 돌리지 않는다. 데모의 실행 파일이 바뀌면 그 데모의 적은 것을 지우고 다시 돌린다. 표적 뒤의 인자(`--metal`, `--dxc` 같은 것)는 shaderbaker 에 그대로 넘긴다.
- 데모에 화면이나 효과를 더하면 bakedemoshaders.sh 의 목록도 맞춘다. 두 데모(spriteeffects, particleeffects)는 환경 변수 `VANILLA_EXAMPLE_TOUR=<프레임>` 으로 모드를 저절로 넘긴다.
- 맥의 유니버설 묶음은 arm64 와 x86_64 로 지은 것을 lipo 로 합친다. 꾸러미는 하나를 같이 쓴다. 윈도우와 리눅스의 실행 파일은 워크플로 '데모 바이너리' 가 짓는다. 두 곳의 꾸러미는 맥에서 표적 `dxil` 과 `spirv` 로 구워 `dxil/` 과 `spirv/` 폴더로 나눈 tar.gz 하나로 묶고, 그 주소와 해시를 워크플로에 준다. (러너에는 GPU 가 없다)

## GPU 압축 텍스처(KTX2)
엔진은 압축 파일을 만들지 않는다. 크로노스의 ktx 도구(KTX-Software, https://github.com/KhronosGroup/KTX-Software/releases )로 만들어 게임 애셋에 넣는다. 아래 명령은 4.4.2 로 만들어 엔진이 읽는 것을 확인했다.
```bash
# 3D 재질의 색. (PC 는 BC7, 모바일은 ASTC 와 ETC2, 밉맵까지)
ktx create --format R8G8B8A8_SRGB --generate-mipmap --encode uastc rock.png rock.uastc.ktx2
ktx transcode --target bc7 --zlib 9 rock.uastc.ktx2 rock.bc7.ktx2
ktx transcode --target etc-rgba --zlib 9 rock.uastc.ktx2 rock.etc2Rgba8.ktx2
ktx transcode --target bc1 --zlib 9 rock.uastc.ktx2 rock.bc1Rgb.ktx2
ktx create --format ASTC_6x6_SRGB_BLOCK --generate-mipmap --zlib 9 rock.png rock.astc6x6.ktx2
# 노멀 맵. (두 채널 BC5, 색이 아니라 자료)
ktx create --format R8G8B8_UNORM --assign-tf linear --normal-mode --generate-mipmap --encode uastc normal.png normal.uastc.ktx2
ktx transcode --target bc5 --zlib 9 normal.uastc.ktx2 normal.bc5.ktx2
# 2D 그림. (panel.premultiplied.png 는 알파를 미리 곱한 그림)
ktx create --format R8G8B8A8_SRGB --encode uastc panel.premultiplied.png panel.uastc.ktx2
ktx transcode --target bc7 --zlib 9 panel.uastc.ktx2 panel.bc7.ktx2
ktx create --format ASTC_4x4_SRGB_BLOCK --zlib 9 panel.premultiplied.png panel.astc4x4.ktx2
```
- 파일 이름에 CompressedTextureFormat::get_name 의 글을 쓰면 CompressedTexture::select_format 이 고른 꼴로 바로 주소를 짓는다. 하나도 받지 않는 기기를 위해 PNG 도 둔다.
- 크로노스의 문서 페이지는 배포판보다 앞선 판의 옵션을 적는다. 4.4.2 의 --encode 는 basis-lz 와 uastc 뿐이다. 쓰는 판의 `ktx create --help` 를 본다.
- 초압축은 --zlib 만 쓴다. --zstd 와 transcode 하지 않은 uastc, basis-lz 파일은 엔진이 까닭을 알리며 거절한다. 게임을 배포할 때 전송 압축(gzip, brotli)이 걸리면 --zlib 을 빼도 된다.
- BC 꼴은 너비와 높이가 4 의 배수여야 한다. 밉맵을 쓸 것은 만들 때 --generate-mipmap 을 준다. (GPU 가 압축 꼴의 밉맵을 짓지 못한다)
- 2D 그림은 알파를 미리 곱한 것이어야 한다. 화소마다 저장된 바이트에 그대로 색 x 알파 / 255 를 한다. (엔진의 2D 는 화면 색 그대로 합성한다) 4.4.2 는 곱하는 옵션도 표시도 없으니 곱한 PNG 를 준비하고, 게임에서 CompressedTexture::set_alpha_premultiplied(true) 를 부른 뒤 get_image 로 그림을 받는다. 불투명한 그림은 곱할 것이 없고 부르기만 한다.
- 아래 줄부터 둔 텍스처가 필요하면(Material 의 flip_y) ktx create 에 --convert-texcoord-origin bottom-left 를 준다.
- 아틀라스와 글자가 든 그림은 4x4 블록의 경계에서 색이 번질 수 있다. BC7 이나 ASTC 4x4 를 쓰고 조각 사이를 4 화소 넘게 띄운다.
