//==============================================================================
//! 구운 셰이더 꾸러미. (.shaderpack, 네이티브만)
//! - 엔진과 게임의 셰이더 글은 늘 GLSL ES 3.00 이다. OpenGL 과 웹은 그 글을 그대로 짓고, 다른 백엔드는 두 글의 SHA-256 을 열쇠로 이 꾸러미에서 옮긴 것(MSL, metallib, DXIL, SPIR-V)을 찾는다.
//!   꾸러미는 tools/shaderbaker 가 굽는다. 찾기와 그 자리에서 굽기는 shaderpack/library.rs, 무엇을 구울지 적기는 shaderpack/record.rs 다.
//!   꾸러미에 없는 셰이더의 기능은 그려지지 않는다. 그래서 적기는 적는 실행에서 지은 것만이 아니라, 품질 설정과 창의 크기와 기계의 한도가 바뀌면 엔진이 지을 것도 함께 적는다. (core/reachableprogram.rs)
//! - 짝마다 개발할 때 그 셰이더로 그린 파이프라인의 꼴(ShaderPipeline, shaderpack/pipeline.rs)도 싣는다. 백엔드가 그리기 전에 뒤에서 미리 지어, 처음 그리는 순간에 서지 않는다. 적은 것이 없는 짝은 그리는 순간에 짓는다.
//! - 백엔드는 vanilla::graphicsdevice::shaderpack 으로 쓴다. 꾸러미를 쓰는 함수와 지은 셰이더를 적는 함수는 도구만 부르는 것이라 문서에 나오지 않는다.
//!
//! 파일의 꼴 (수는 모두 리틀 엔디언)
//! ```text
//! 0   표시 8 바이트 (SHADER_PACK_MARK)
//! 8   꼴의 판 u32 (SHADER_PACK_VERSION)
//! 12  파일 전체의 바이트 u64
//! 20  목록의 푼 크기 u32, 줄인 크기 u32
//! 28  목록 (zlib)
//! ..  덩어리들 (저마다 zlib, 내용이 같은 것은 하나만 둔다)
//! ```
//! - 목록: 도구의 판, 덩어리마다의 자리와 크기, 짝마다의 두 해시와 이름과 덩어리 번호(되비추기 자료, 파이프라인의 꼴들, 표적마다 두 단계와 변형들). 짝은 해시의 차례다.
//! - 열 때 머리와 목록만 읽고, 짝을 물을 때 그 덩어리만 푼다. 시각과 경로를 넣지 않아 같은 입력이면 바이트까지 같은 파일이 나온다.
//!
//! 묶는 자리 (표적이 달라도 같은 번호다)
//! - 느슨한 유니폼을 모은 블록은 단계마다 0 번이고, 이름 있는 유니폼 블록은 1 번부터다. 배치는 셋 모두 std140 이라 바이트 자리가 같다.
//! - 샘플러는 단계마다 0 번부터이고 텍스처와 샘플러가 같은 번호를 쓴다. (배열은 원소 수만큼 이어 쓴다, 16 까지)
//! - 정점 속성은 ShaderAttribute::location 이다. 게임이 지을 때 고른 자리(ProgramDescriptor 의 attribute_locations)는 글에 없어 꾸러미가 모른다. 백엔드가 이름으로 이어, 정점 묶음의 자리를 구운 자리로 바꿔 건다.
//!
//! | | 함수 이름 | 유니폼 블록 | 텍스처와 샘플러 | 정점 속성 | 단계 사이 |
//! |---|---|---|---|---|---|
//! | MSL 2.3 | main0 | buffer(번호) | texture(번호), sampler(번호) | attribute(자리), 정점 버퍼는 30 번에서 내려가며 건다 | user(locn 자리) |
//! | DXIL (셰이더 모델 6.0) | main | b 번호, 정점 space1, 조각 space3 | t 번호와 s 번호, 정점 space0, 조각 space2 | TEXCOORD 의 번호가 자리 (행렬은 의미의 이름이 `TEXCOORD자리_` 이고 번호가 열) | TEXCOORD 의 번호가 자리 |
//! | SPIR-V 1.3 | main | binding 번호, 정점 set 1, 조각 set 3 | binding 번호, 정점 set 0, 조각 set 2 | location 자리 | location 자리 |
//!
//! 미리 컴파일한 Metal 셰이더 (metallib, 표적 ShaderTarget::Metallib)
//! - 같은 짝의 MSL 을 애플의 컴파일러로 지은 것이다. 묶는 자리와 함수의 이름이 MSL 과 같다. 맥 11 부터 읽는다. 읽지 못하면 같이 든 MSL 로 짓는다. (metallib 가 들면 MSL 도 늘 든다)
//! - 컴파일하는 선택은 글에서 정해진다. (read_msl_build_options) 도구와 백엔드가 같은 것을 써서 어느 쪽으로 지어도 같은 그림이 나온다.
//!
//! 화면에 바로 그리는 Metal 의 조각 셰이더
//! - 화면의 첫 행은 위라, 렌더 판과 달리 y 의 방향이 반대다. 조각 셰이더가 y 의 방향을 읽는 것(gl_FragCoord, dFdy, gl_PointCoord)은 도구가 MSL 에 함수 상수 vanillaIsScreen(MSL_SCREEN_CONSTANT_INDEX 번, bool)을 더해 둔다. 거짓이면 판에 그릴 때, 참이면 화면에 그릴 때의 셈이다.
//! - 그런 셰이더는 상수의 값을 정해 함수를 꺼내야 한다. (read_msl_screen_axis 가 글에 상수가 있는지와, 참일 때 화면의 높이를 버퍼 MSL_SCREEN_HEIGHT_BINDING 번에서 읽는지를 답한다)
//!
//! 나눠 쓰는 모서리와 Metal 의 조각 셰이더
//! - 애플 GPU 는 색인으로 그려 꼭짓점을 나눠 쓰는 이웃한 삼각형의 모서리를 삼각형마다 따로 칠하지 않는다. 그래서 그 화소들에서 기울기(dFdx, dFdy, fwidth, 밉 단계 고르기)가 틀리고, 멀티샘플이면 보간한 값도 이웃 삼각형의 것이 된다. 조각 셰이더의 결과가 무게중심 자리에 기대면 바르다. (크롬의 ANGLE 도 이렇게 막는다) 색을 내는 셰이더에는 도구가 함수 상수 vanillaReadsBarycentric(MSL_EDGE_CONSTANT_INDEX 번, bool)과 그 자리를 더해 둔다. 색의 값은 바뀌지 않는다.
//! - 백엔드는 애플 GPU 면 참, 무게중심 자리를 주지 않는 GPU 면 거짓으로 정해 함수를 꺼낸다. (read_msl_edge_guard 가 글에 상수가 있는지를 답한다) 다른 GPU 의 백엔드는 할 일이 없다. (ANGLE 도 애플 GPU 에서만 막는다)
//!
//! DirectX 12 의 뿌리 서명 (꾸러미에 없다, 백엔드가 되비추기 자료로 프로그램마다 짓는다)
//! - 유니폼 블록: 단계마다 loose_blocks 의 binding 과 blocks 의 bindings 가 b 번호다. (정점 space1, 조각 space3)
//! - 텍스처와 샘플러: samplers 의 하나마다, 쓰는 단계(slots 가 있는 단계)에 SRV 범위 하나와 샘플러 범위 하나다. 범위는 slots 의 번호에서 count 개이고 space 는 정점 0, 조각 2 다. 배열(is_array)은 범위 하나가 통째로 덮어야 한다. (원소마다 나누면 셰이더가 번호로 고를 때 다른 범위로 넘어간다)
//! - 점의 변형으로 그리면 32 비트 상수 넷이 더 있다. (정점의 b0, space4, write_point_constants)
//! - 셰이더가 쓰는 자원은 되비추기 자료에 모두 있다. 거꾸로 자료에 있는 것을 셰이더가 쓰지 않을 수는 있다. (컴파일러가 더 줄인다)
//!
//! DirectX 12 와 Vulkan 의 변형 (ShaderVariant, DXIL 에는 둘 다, SPIR-V 에는 IntegerAttributes 만 있다)
//! - DirectX 12 에 없는 것 둘을 덧붙인 셰이더로 푼다. 백엔드가 파이프라인을 지을 때 ShaderCode::find_stages 로 고른다.
//!
//! | 변형 | 언제 고르나 | 있는 짝 | 달라지는 것 |
//! |---|---|---|---|
//! | IntegerAttributes | 셰이더의 실수 속성에 VertexFormat::Uscaled16x4 가 묶였다 (정수를 실수로 읽는 꼴이 DXGI 에 없다) | vertexJoints 라는 이름의 실수 속성을 읽는 정점. 다른 이름은 도구의 --integer-attribute 로 더한다 | 그 속성의 입력이 uint 다. R16G16B16A16_UINT 로 건다. 값은 셰이더가 실수로 바꾼다 (7 은 7.0). 조각은 본래 것 |
//! | PointQuads | 점을 그린다 (DirectX 12 의 점은 늘 한 화소다) | gl_PointSize 를 쓰는 정점 | 점 하나가 인스턴스 하나이고 정점 넷의 이어진 삼각형이다. 조각은 gl_PointCoord 를 읽을 때만 다르다 |
//!
//! - 둘을 함께 쓰는 셰이더는 굽지 않는다. find_stages 가 까닭을 준다.
//! - Vulkan 은 점을 크기대로 그리고 정수를 실수로 읽는 꼴(USCALED)도 있지만, 그 꼴은 받지 않는 GPU 가 많다. 백엔드가 물어보고, 받지 않으면 정수로 받는 꼴(UINT)로 걸며 IntegerAttributes 를 고른다.
//! - 점을 그리는 법: 삼각형 파이프라인(TRIANGLESTRIP)으로 `DrawInstanced(4, 점의 수, 0, first)` 를 부른다. 정점마다의 속성은 모두 인스턴스마다(PER_INSTANCE_DATA, 걸음 1)로 건다. 면 버리기는 끄고 FrontCounterClockwise 는 거짓으로 둔다. (gl_FrontFacing 이 GL 의 점처럼 참이다)
//!   - 상수 넷은 뷰포트의 폭과 높이(f32), first, 인스턴스 번호(i32)다. SV_InstanceID 와 SV_VertexID 는 first 를 더하지 않아 gl_VertexID 를 셰이더가 first 로 맞추고, gl_InstanceID 는 상수를 그대로 읽는다.
//!   - 점을 인스턴스로 여러 번 그리면 인스턴스마다 한 번씩 부르며 상수와 인스턴스마다의 속성 자리를 바꾼다. 색인으로 그리는 점은 색인의 차례대로 정점을 옮겨 담아야 한다. (인스턴스에는 색인이 없다)
//! - 점의 꼴은 OpenGL ES 3.0 의 2.18 과 3.4.1 그대로다. 가운데에서 크기만큼의 네모이고, 화소의 가운데가 그 안이면 그린다. 가운데가 화면 밖이어도 걸친 만큼 그리고(뷰포트에서 잘린다), 가까운 면과 먼 면 밖이면 통째로 버린다.
//!   - 1 보다 작은 크기는 1 이다. 큰 쪽 한도는 두지 않는다. (GL 은 드라이버마다 다르다, 맥의 크롬은 511, 맥의 데스크탑 GL 은 64)
//!   - 크롬의 WebGL2 와 화소까지 같다. 맥의 데스크탑 GL 은 크기를 정수로 반올림해, 크기가 정수일 때 같다.
//!
//! 축과 깊이의 약속
//! - 구운 정점 셰이더는 깊이를 0 ~ 1 로 옮기고, 판의 첫 행에 GL 그림의 아래가 오게 한다. (MSL 과 DXIL 은 끝에서 y 를 뒤집고, Vulkan 은 y 의 방향이 이미 그렇다)
//!   그래서 텍스처의 줄 차례, 뷰포트와 가위의 아래에서 잰 자리, 읽기와 옮기기의 y 가 GL 과 같다.
//! - MSL 은 같은 글을 GL 과 Metal 로 그려 그림을 견줘 확인했다. (tools/shaderbaker/tests/metal.rs) DXIL 은 짓고 두 단계가 이어지는 것까지(tests/dxil.rs), SPIR-V 는 spirv-val 까지만 본다.
//!
//! | 무엇 | 누가 맞추나 | 백엔드가 할 일 |
//! |---|---|---|
//! | 깊이의 범위 | 도구 | 뷰포트의 깊이를 0 ~ 1 로 둔다 |
//! | gl_FragCoord | 저절로 같다 | 없다 (Metal 로 화면에 바로 그릴 때만 위의 함수 상수) |
//! | dFdx, dFdy, fwidth | 저절로 같다 (첫 행이 아래라 부호가 뒤집히지 않는다) | 없다 (Metal 은 위의 함수 상수 둘) |
//! | gl_PointCoord, gl_PointSize | 도구 (y 를 1 에서 뺀다) | 없다. DXIL 은 본래 것이면 점이 한 화소이고 자리가 늘 (0.5, 0.5) 라, 점은 PointQuads 변형으로 그린다 |
//! | 면의 감는 방향 | 백엔드 | 앞면의 방향을 RenderState 와 반대로 건다. (시계 반대 방향이 앞이면 Metal 은 MTLWindingClockwise) gl_FrontFacing 과 면 버리기가 같이 맞는다 |
//! | 화면에 내기 | 백엔드 | 화면의 첫 행은 위라, 화면 판을 넘길 때 한 번 위아래를 돌린다 |
//! | gl_FragDepth | 저절로 같다 | Metal 은 깊이 판이 없는 파이프라인을 짓지 않는다. (GL 은 버린다) ShaderFeatures::writes_fragment_depth 면 깊이 판을 붙인다 |
//! | 조각 출력의 성분 | 도구 (MSL 은 늘 네 성분으로 낸다) | 없다. (Metal 은 출력의 성분이 판의 형식보다 적으면 짓지 않는다) |
//! | gl_VertexID | DXIL 만 백엔드 | SV_VertexID 는 0 부터 세어, 색인 없이 first 가 0 이 아니게 그리면 GL 과 다르다. (엔진이 정점 번호로 그리는 것은 모두 0 부터다, 점의 변형은 상수로 맞춘다) |
//==============================================================================
use crate::core::graphicsdevice::{ProgramSampler, TextureShape, UniformValue};
use pipeline::{read_pipeline_list, write_pipeline_list};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) mod library;
mod pipeline;
#[doc(hidden)]
pub mod record;
#[cfg(test)]
mod tests;

pub use library::ShaderPackLibrary;
pub use pipeline::ShaderPipeline;

/// 꾸러미 파일의 표시. (글 파일로 다루다 줄바꿈이 바뀐 것도 여기서 드러난다)
#[doc(hidden)]
pub const SHADER_PACK_MARK: [u8; 8] = *b"VSPACK\r\n";
/// 꾸러미 꼴의 판. (꼴이 바뀌면 올린다, 다른 판의 꾸러미는 다시 굽는다)
#[doc(hidden)]
pub const SHADER_PACK_VERSION: u32 = 3;
/// 머리의 바이트. (표시, 판, 파일의 크기, 목록의 두 크기)
const HEADER_BYTE_COUNT: usize = 28;
/// 목록과 덩어리 하나의 푼 크기 한도. (깨진 수로 메모리를 잡지 않게)
const MAXIMUM_BLOCK_BYTE_COUNT: u32 = 256 * 1024 * 1024;
/// 한 단계가 읽는 샘플러의 한도. (Metal 과 DirectX 12 가 16 이다)
pub const MAXIMUM_STAGE_SAMPLER_COUNT: u32 = 16;
/// 단계마다의 칸에서 정점의 자리.
pub const VERTEX_STAGE: usize = 0;
/// 단계마다의 칸에서 조각의 자리.
pub const FRAGMENT_STAGE: usize = 1;
/// 점의 변형이 받는 상수의 b 번호. (정점 단계)
pub const POINT_CONSTANT_BINDING: u32 = 0;
/// 점의 변형이 받는 상수의 space. (유니폼 블록과 겹치지 않게 따로 둔다)
pub const POINT_CONSTANT_SPACE: u32 = 4;
/// 화면에 그리는지를 담는 MSL 의 함수 상수의 번호. (이름은 vanillaIsScreen, bool, 머리말의 '화면에 바로 그리는 Metal 의 조각 셰이더')
pub const MSL_SCREEN_CONSTANT_INDEX: u32 = 0;
/// 화면의 높이(화소, float 하나)를 거는 조각 단계의 버퍼 번호. (유니폼 블록은 0 부터 올라온다)
pub const MSL_SCREEN_HEIGHT_BINDING: u32 = 30;
/// MSL 의 함수 상수의 이름.
const MSL_SCREEN_CONSTANT_NAME: &str = "vanillaIsScreen";
/// MSL 에서 화면의 높이의 이름.
const MSL_SCREEN_HEIGHT_NAME: &str = "vanillaScreenHeight";
/// 조각 셰이더가 무게중심 자리를 읽을지를 담는 MSL 의 함수 상수의 번호. (이름은 vanillaReadsBarycentric, bool, 머리말의 '나눠 쓰는 모서리와 Metal 의 조각 셰이더')
pub const MSL_EDGE_CONSTANT_INDEX: u32 = 1;
/// 그 함수 상수의 이름.
const MSL_EDGE_CONSTANT_NAME: &str = "vanillaReadsBarycentric";

/// SHA-256 의 값.
pub type SourceHash = [u8; 32];

//==============================================================================
/// SHA-256. (FIPS 180-4)
///
/// # 인자
/// - `bytes`: 셈할 바이트.
///
/// # 돌려줌
/// 32 바이트의 값. (글로는 write_hash_text)
//==============================================================================
pub fn read_sha256(bytes: &[u8]) -> SourceHash {
	const ROUND_CONSTANTS: [u32; 64] = [
		0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
		0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
		0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
		0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
	];
	let mut state: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
	let mut mix_block = |block: &[u8]| {
		let mut words = [0u32; 64];
		for (word, chunk) in words.iter_mut().zip(block.chunks_exact(4)) {
			*word = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
		}
		for index in 16..64 {
			let small_sigma0 = words[index - 15].rotate_right(7) ^ words[index - 15].rotate_right(18) ^ (words[index - 15] >> 3);
			let small_sigma1 = words[index - 2].rotate_right(17) ^ words[index - 2].rotate_right(19) ^ (words[index - 2] >> 10);
			words[index] = words[index - 16].wrapping_add(small_sigma0).wrapping_add(words[index - 7]).wrapping_add(small_sigma1);
		}
		let mut working = state;
		for index in 0..64 {
			let big_sigma1 = working[4].rotate_right(6) ^ working[4].rotate_right(11) ^ working[4].rotate_right(25);
			let choice = (working[4] & working[5]) ^ (!working[4] & working[6]);
			let first = working[7].wrapping_add(big_sigma1).wrapping_add(choice).wrapping_add(ROUND_CONSTANTS[index]).wrapping_add(words[index]);
			let big_sigma0 = working[0].rotate_right(2) ^ working[0].rotate_right(13) ^ working[0].rotate_right(22);
			let majority = (working[0] & working[1]) ^ (working[0] & working[2]) ^ (working[1] & working[2]);
			let second = big_sigma0.wrapping_add(majority);
			working.copy_within(0..7, 1);
			working[4] = working[4].wrapping_add(first);
			working[0] = first.wrapping_add(second);
		}
		for (value, added_value) in state.iter_mut().zip(working) {
			*value = value.wrapping_add(added_value);
		}
	};
	let mut block_list = bytes.chunks_exact(64);
	for block in &mut block_list {
		mix_block(block);
	}
	// 남은 바이트 뒤에 1 비트와 0 들, 비트 길이를 붙인다. (56 바이트를 넘으면 두 블록)
	let remainder = block_list.remainder();
	let mut tail = [0u8; 128];
	tail[..remainder.len()].copy_from_slice(remainder);
	tail[remainder.len()] = 0x80;
	let tail_byte_count = if remainder.len() < 56 { 64 } else { 128 };
	tail[tail_byte_count - 8..tail_byte_count].copy_from_slice(&((bytes.len() as u64) * 8).to_be_bytes());
	for block in tail[..tail_byte_count].chunks_exact(64) {
		mix_block(block);
	}
	let mut hash = [0u8; 32];
	for (chunk, word) in hash.chunks_exact_mut(4).zip(state) {
		chunk.copy_from_slice(&word.to_be_bytes());
	}
	hash
}

//==============================================================================
/// 해시를 16 진 소문자로. (프로그램 글 해시 표와 같은 꼴)
///
/// # 인자
/// - `hash`: 해시.
///
/// # 돌려줌
/// 글자 64 개.
//==============================================================================
pub fn write_hash_text(hash: &SourceHash) -> String {
	hash.iter().map(|byte| format!("{:02x}", byte)).collect()
}

//==============================================================================
/// 두 글의 해시로 지은 파일 이름. (확장자 앞의 몸, 해시마다 앞 16 글자)
///
/// # 인자
/// - `vertex_hash`: 정점 글의 해시.
/// - `fragment_hash`: 조각 글의 해시.
///
/// # 돌려줌
/// 파일 이름의 몸.
//==============================================================================
#[doc(hidden)]
pub fn write_pair_file_name(vertex_hash: &SourceHash, fragment_hash: &SourceHash) -> String {
	format!("{}-{}", &write_hash_text(vertex_hash)[..16], &write_hash_text(fragment_hash)[..16])
}

//==============================================================================
/// 파일을 다른 이름으로 다 쓴 뒤 제 이름으로 바꾸기. (쓰다 멈추거나 둘이 같이 써도 반쪽 파일이 남지 않는다)
///
/// # 인자
/// - `path`: 쓸 파일.
/// - `bytes`: 내용.
///
/// # 돌려줌
/// 쓰지 못했으면 경로를 담은 까닭.
//==============================================================================
#[doc(hidden)]
pub fn write_whole_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
	static WRITE_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
	let write_index = WRITE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
	let mut temporary_name = path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
	temporary_name.push(format!(".{}.{}.tmp", std::process::id(), write_index));
	let temporary_path = path.with_file_name(temporary_name);
	let result = std::fs::File::create(&temporary_path).and_then(|mut file| file.write_all(bytes)).and_then(|_| std::fs::rename(&temporary_path, path));
	result.map_err(|error| {
		let _ = std::fs::remove_file(&temporary_path);
		format!("{} 을 쓰지 못했다. ({})", path.display(), error)
	})
}

//==============================================================================
/// 바깥 프로그램을 시간 한도 안에서 부르기. (Command::output 과 같고, 한도를 넘으면 끝낸다, 셰이더를 굽는 길에서만 쓴다)
///
/// # 인자
/// - `command`: 부를 것. (표준 입력은 비운다)
/// - `time_limit`: 한도.
///
/// # 돌려줌
/// 끝 코드와 두 출력. 부르지 못했으면 까닭, 한도를 넘었으면 프로그램과 한도를 담은 TimedOut.
//==============================================================================
#[doc(hidden)]
pub fn run_with_time_limit(command: &mut Command, time_limit: Duration) -> std::io::Result<Output> {
	let deadline = Instant::now() + time_limit;
	let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
	// 두 출력을 함께 읽어야 한쪽이 차서 서지 않는다. 프로그램이 띄운 다른 프로그램이 출력을 쥐고 있을 수 있어, 읽는 스레드는 한도를 넘으면 기다리지 않고 둔다.
	let standard_output = read_in_background(child.stdout.take());
	let standard_error = read_in_background(child.stderr.take());
	let receive = |receiver: &Receiver<std::io::Result<Vec<u8>>>| receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok();
	if let (Some(stdout), Some(stderr)) = (receive(&standard_output), receive(&standard_error)) {
		loop {
			if let Some(status) = child.try_wait()? {
				return Ok(Output { status, stdout: stdout?, stderr: stderr? });
			}
			if Instant::now() >= deadline {
				break;
			}
			std::thread::sleep(Duration::from_millis(1));
		}
	}
	let _ = child.kill();
	let _ = child.wait();
	Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("{} 이 {} 초 안에 끝나지 않아 멈췄다", command.get_program().to_string_lossy(), time_limit.as_secs_f32())))
}

//==============================================================================
/// 출력 하나를 끝까지 읽는 스레드.
//==============================================================================
fn read_in_background(source: Option<impl Read + Send + 'static>) -> Receiver<std::io::Result<Vec<u8>>> {
	let (sender, receiver) = std::sync::mpsc::channel();
	std::thread::spawn(move || {
		let mut bytes = Vec::new();
		let result = source.map_or(Ok(0), |mut source| source.read_to_end(&mut bytes));
		let _ = sender.send(result.map(|_| bytes));
	});
	receiver
}

//==============================================================================
/// MSL 을 컴파일하는 선택. (read_msl_build_options 의 답, 글로 짓는 백엔드와 metallib 를 짓는 도구가 같은 것을 쓴다)
///
/// # 예제
/// 정점 셰이더는 셈의 차례를 지킨다
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{read_msl_build_options, FRAGMENT_STAGE, VERTEX_STAGE};
///
/// assert!(read_msl_build_options(VERTEX_STAGE, "").is_math_strict);
/// assert!(!read_msl_build_options(FRAGMENT_STAGE, "").is_math_strict);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MslBuildOptions {
	/// 셈의 차례를 지키는지. (아니면 빠른 셈이다)
	pub is_math_strict: bool,
	/// `invariant` 로 적은 자리를 셰이더가 달라도 같은 값으로 내는지.
	pub preserves_invariance: bool,
}

//==============================================================================
/// 구운 MSL 을 컴파일하는 선택 읽기. (언어의 판은 MSL 2.3)
/// - 정점 셰이더는 셈의 차례를 지키며 짓는다. 빠른 셈은 곱하기와 더하기를 합쳐 자리의 끝자리가 달라지고, 화소의 가운데에 걸린 모서리가 GL 과 다른 화소를 덮는다. (맥의 GL 도 정점은 차례를 지키고 조각은 빠르게 짓는다. 2D 장면 172 장에서 1 을 넘게 다른 화소가 한 개에서 0 이 됐다)
///
/// # 인자
/// - `stage`: 단계. (VERTEX_STAGE, FRAGMENT_STAGE)
/// - `source`: 구운 MSL.
///
/// # 돌려줌
/// 선택.
//==============================================================================
pub fn read_msl_build_options(stage: usize, source: &str) -> MslBuildOptions {
	MslBuildOptions { is_math_strict: stage == VERTEX_STAGE, preserves_invariance: source.contains("invariant") }
}

//==============================================================================
/// 구운 MSL 이 화면의 축을 따로 보는지. (머리말의 '화면에 바로 그리는 Metal 의 조각 셰이더')
///
/// # 인자
/// - `source`: 구운 MSL.
///
/// # 돌려줌
/// 함수 상수가 있으면, 화면에 그릴 때 화면의 높이까지 읽는지. 없으면 None. (판과 화면이 같은 함수를 쓴다)
///
/// # 예제
/// 화소의 자리를 읽는 셰이더
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::read_msl_screen_axis;
///
/// let source = "constant bool vanillaIsScreen [[function_constant(0)]];\nfragment float4 main0(constant float& vanillaScreenHeight [[buffer(30), function_constant(vanillaIsScreen)]])";
/// assert_eq!(read_msl_screen_axis(source), Some(true));
/// assert_eq!(read_msl_screen_axis("fragment float4 main0()"), None);
/// ```
//==============================================================================
pub fn read_msl_screen_axis(source: &str) -> Option<bool> {
	source.contains(MSL_SCREEN_CONSTANT_NAME).then(|| source.contains(MSL_SCREEN_HEIGHT_NAME))
}

//==============================================================================
/// 구운 MSL 이 나눠 쓰는 모서리를 바르게 칠하는 글인지. (머리말의 '나눠 쓰는 모서리와 Metal 의 조각 셰이더')
///
/// # 인자
/// - `source`: 구운 MSL.
///
/// # 돌려줌
/// 함수 상수(MSL_EDGE_CONSTANT_INDEX)가 있으면 참. 그 상수의 값을 정해 함수를 꺼내야 한다.
///
/// # 예제
/// 색을 내는 셰이더
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::read_msl_edge_guard;
///
/// assert!(read_msl_edge_guard("constant bool vanillaReadsBarycentric [[function_constant(1)]];"));
/// assert!(!read_msl_edge_guard("fragment float4 main0()"));
/// ```
//==============================================================================
pub fn read_msl_edge_guard(source: &str) -> bool {
	source.contains(MSL_EDGE_CONSTANT_NAME)
}

//==============================================================================
/// 옮긴 셰이더의 표적.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaderTarget {
	/// Metal 의 글. (MSL 2.3)
	Msl,
	/// DirectX 12 의 바이트. (셰이더 모델 6.0 의 DXIL, 검증기의 해시가 들어 윈도우가 그대로 받는다)
	Dxil,
	/// Vulkan 의 바이트. (SPIR-V 1.3)
	Spirv,
	/// 미리 컴파일한 Metal 의 라이브러리. (MSL 과 함께 든다, 머리말의 '미리 컴파일한 Metal 셰이더')
	Metallib,
}

impl ShaderTarget {
	/// 표적 모두.
	pub const ALL: [ShaderTarget; 4] = [ShaderTarget::Msl, ShaderTarget::Dxil, ShaderTarget::Spirv, ShaderTarget::Metallib];

	//==============================================================================
	/// 이름. (도구의 --target 이 받는 것)
	///
	/// # 돌려줌
	/// "msl", "dxil", "spirv", "metallib" 가운데 하나.
	//==============================================================================
	pub fn get_name(self) -> &'static str {
		match self {
			ShaderTarget::Msl => "msl",
			ShaderTarget::Dxil => "dxil",
			ShaderTarget::Spirv => "spirv",
			ShaderTarget::Metallib => "metallib",
		}
	}

	//==============================================================================
	/// 이름으로 찾기.
	///
	/// # 인자
	/// - `name`: get_name 이 주는 이름.
	///
	/// # 돌려줌
	/// 표적. 모르는 이름이면 None.
	//==============================================================================
	pub fn find(name: &str) -> Option<ShaderTarget> {
		ShaderTarget::ALL.into_iter().find(|target| target.get_name() == name)
	}

	//==============================================================================
	/// 셰이더의 함수 이름. (정점과 조각이 같다)
	///
	/// # 돌려줌
	/// MSL 과 metallib 는 "main0", 나머지는 "main".
	//==============================================================================
	pub fn get_entry_name(self) -> &'static str {
		if matches!(self, ShaderTarget::Msl | ShaderTarget::Metallib) { "main0" } else { "main" }
	}

	//==============================================================================
	/// 파일에 적는 번호.
	//==============================================================================
	fn to_byte(self) -> u8 {
		self as u8
	}

	//==============================================================================
	/// 파일의 번호로 찾기.
	//==============================================================================
	fn from_byte(byte: u8) -> Result<ShaderTarget, String> {
		ShaderTarget::ALL.get(usize::from(byte)).copied().ok_or_else(|| format!("셰이더 꾸러미가 깨졌다. (모르는 표적 {})", byte))
	}
}

//==============================================================================
/// 셰이더 값의 성분.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderComponent {
	/// 실수.
	Float,
	/// 부호 있는 정수.
	Int,
	/// 부호 없는 정수.
	Uint,
	/// 참과 거짓. (블록 안에서는 32 비트이고 0 이 아니면 참이다)
	Bool,
}

impl ShaderComponent {
	//==============================================================================
	/// 파일의 번호로 찾기.
	//==============================================================================
	fn from_byte(byte: u8) -> Result<ShaderComponent, String> {
		[ShaderComponent::Float, ShaderComponent::Int, ShaderComponent::Uint, ShaderComponent::Bool].get(usize::from(byte)).copied().ok_or_else(|| format!("셰이더 꾸러미가 깨졌다. (모르는 성분 {})", byte))
	}
}

//==============================================================================
/// 셰이더 값의 타입. (낱값, 벡터, 행렬)
///
/// # 예제
/// vec3 와 mat4
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderValueType};
///
/// let vector = ShaderValueType { component: ShaderComponent::Float, column_count: 1, row_count: 3 };
/// let matrix = ShaderValueType { component: ShaderComponent::Float, column_count: 4, row_count: 4 };
/// assert_ne!(vector, matrix);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShaderValueType {
	/// 성분.
	pub component: ShaderComponent,
	/// 열의 수. (낱값과 벡터는 1)
	pub column_count: u8,
	/// 열 하나의 성분 수. (낱값은 1)
	pub row_count: u8,
}

//==============================================================================
/// 느슨한 유니폼을 모은 블록. (단계마다 하나, 내용은 백엔드가 프로그램마다의 그림자 블록으로 든다)
///
/// # 예제
/// 단계의 그림자 블록 잡기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::ShaderLooseBlock;
///
/// let block = ShaderLooseBlock { byte_count: 80, binding: 0 };
/// let shadow_bytes = vec![0u8; block.byte_count as usize];
/// assert_eq!(shadow_bytes.len(), 80);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderLooseBlock {
	/// 바이트. (16 의 배수)
	pub byte_count: u32,
	/// 유니폼 블록의 자리. (MSL 의 buffer, DXIL 의 b, SPIR-V 의 binding)
	pub binding: u32,
}

//==============================================================================
/// 느슨한 유니폼 하나가 한 단계의 블록에 놓인 자리.
///
/// # 예제
/// 배열의 둘째 원소가 시작하는 자리
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::ShaderUniformPlace;
///
/// let place = ShaderUniformPlace { byte_offset: 32, array_stride: 16, matrix_stride: 0 };
/// assert_eq!(place.byte_offset + place.array_stride, 48);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderUniformPlace {
	/// 블록 안의 시작 바이트. (배열이면 첫 원소)
	pub byte_offset: u32,
	/// 배열의 원소 사이. (배열이 아니면 0)
	pub array_stride: u32,
	/// 행렬의 열 사이. (행렬이 아니면 0)
	pub matrix_stride: u32,
}

//==============================================================================
/// 느슨한 유니폼 하나. (샘플러는 ShaderSampler 다)
///
/// # 예제
/// 정점 단계만 읽는 행렬
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderUniform, ShaderUniformPlace, ShaderValueType, FRAGMENT_STAGE};
///
/// let uniform = ShaderUniform {
/// 	name: String::from("projectionMatrix"),
/// 	value_type: ShaderValueType { component: ShaderComponent::Float, column_count: 4, row_count: 4 },
/// 	count: 1,
/// 	is_array: false,
/// 	places: [Some(ShaderUniformPlace { byte_offset: 0, array_stride: 64, matrix_stride: 16 }), None],
/// };
/// assert!(uniform.places[FRAGMENT_STAGE].is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderUniform {
	/// 이름. (GL 의 이름 꼴 `이름[0].칸`, 값의 배열이면 끝의 대괄호를 뗀 것)
	pub name: String,
	/// 원소 하나의 타입.
	pub value_type: ShaderValueType,
	/// 배열의 원소 수. (배열이 아니면 1)
	pub count: u32,
	/// 배열인지.
	pub is_array: bool,
	/// 정점과 조각의 자리. (그 단계가 쓰지 않으면 None)
	pub places: [Option<ShaderUniformPlace>; 2],
}

//==============================================================================
/// 이름 있는 유니폼 블록 하나. (std140)
///
/// # 예제
/// 두 단계가 읽는 블록의 번호
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderUniformBlock, FRAGMENT_STAGE, VERTEX_STAGE};
///
/// let block = ShaderUniformBlock { name: String::from("FrameBlock"), byte_count: 256, bindings: [Some(1), Some(1)] };
/// assert_eq!(block.bindings[VERTEX_STAGE], block.bindings[FRAGMENT_STAGE]);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderUniformBlock {
	/// 이름. (set_program_uniform_block 의 block_name)
	pub name: String,
	/// 바이트. (16 의 배수)
	pub byte_count: u32,
	/// 정점과 조각의 묶는 자리. (그 단계가 쓰지 않으면 None)
	pub bindings: [Option<u32>; 2],
}

//==============================================================================
/// 샘플러 유니폼 하나.
///
/// # 예제
/// 견주며 읽는 그림자 지도
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderSampler};
/// use vanilla::graphicsdevice::TextureShape;
///
/// let sampler = ShaderSampler { name: String::from("shadowMap"), shape: TextureShape::Flat, component: ShaderComponent::Float, is_compare: true, count: 1, is_array: false, slots: [None, Some(2)] };
/// assert!(sampler.is_compare);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderSampler {
	/// 이름. (구조체 안이면 GL 의 이름 꼴, 배열이면 끝의 대괄호를 뗀 것)
	pub name: String,
	/// 읽는 텍스처의 꼴. (층 수와 깊이는 0)
	pub shape: TextureShape,
	/// 읽은 값의 성분. (Float, Int, Uint)
	pub component: ShaderComponent,
	/// 깊이를 견주어 읽는지. (sampler2DShadow 같은 것)
	pub is_compare: bool,
	/// 배열의 원소 수. (배열이 아니면 1)
	pub count: u32,
	/// 배열인지.
	pub is_array: bool,
	/// 정점과 조각의 텍스처 자리이자 샘플러 자리. (0 ~ 15, 배열이면 첫 원소이고 나머지는 이어서, 그 단계가 쓰지 않으면 None)
	pub slots: [Option<u32>; 2],
}

//==============================================================================
/// 정점 속성 하나.
///
/// # 예제
/// 글이 자리를 정하지 않은 속성
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderAttribute, ShaderComponent, ShaderValueType};
///
/// let attribute = ShaderAttribute { name: String::from("vertexPosition"), value_type: ShaderValueType { component: ShaderComponent::Float, column_count: 1, row_count: 3 }, location: 0, source_location: None };
/// assert_eq!(attribute.location, 0);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderAttribute {
	/// 이름.
	pub name: String,
	/// 타입. (행렬이면 열마다 자리 하나를 이어 쓴다)
	pub value_type: ShaderValueType,
	/// 구운 자리. (MSL 의 attribute, DXIL 의 TEXCOORD, SPIR-V 의 location)
	pub location: u32,
	/// 글에 `layout(location = n)` 으로 적힌 자리. (적혀 있으면 구운 자리와 같다, 없으면 None 이고 프로그램을 지을 때 고른 자리를 이름으로 잇는다)
	pub source_location: Option<u32>,
}

//==============================================================================
/// 조각 출력 하나.
///
/// # 예제
/// 둘째 색 판에 내는 정수
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderOutput, ShaderValueType};
///
/// let output = ShaderOutput { name: String::from("lineId"), location: 1, value_type: ShaderValueType { component: ShaderComponent::Uint, column_count: 1, row_count: 4 }, count: 1 };
/// assert_eq!(output.value_type.component, ShaderComponent::Uint);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderOutput {
	/// 이름.
	pub name: String,
	/// 색 판의 번호. (배열이면 첫 원소)
	pub location: u32,
	/// 원소 하나의 타입.
	pub value_type: ShaderValueType,
	/// 배열의 원소 수. (배열이 아니면 1)
	pub count: u32,
}

//==============================================================================
/// 백엔드가 알아야 할 셰이더의 쓰임. (셰이더가 실제로 지나는 코드만 본다)
///
/// # 예제
/// 깊이를 쓰는 셰이더
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::ShaderFeatures;
///
/// let features = ShaderFeatures { writes_fragment_depth: true, ..ShaderFeatures::default() };
/// assert!(!features.uses_discard);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShaderFeatures {
	/// 조각이 깊이를 쓰는지. (gl_FragDepth)
	pub writes_fragment_depth: bool,
	/// 조각을 버리는지. (discard)
	pub uses_discard: bool,
	/// 점의 크기를 쓰는지. (gl_PointSize)
	pub writes_point_size: bool,
	/// 점 안의 자리를 읽는지. (gl_PointCoord)
	pub reads_point_coordinate: bool,
	/// 정점 번호를 읽는지. (gl_VertexID)
	pub reads_vertex_index: bool,
	/// 인스턴스 번호를 읽는지. (gl_InstanceID)
	pub reads_instance_index: bool,
}

//==============================================================================
/// 유니폼 하나의 자리. (GraphicsDevice::find_uniform 의 답, 번호는 ShaderReflection 의 목록에서의 차례)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderUniformLocation {
	/// 느슨한 유니폼. (uniforms 의 번호와 배열의 원소)
	Value {
		/// 번호.
		index: u32,
		/// 배열의 원소.
		element: u32,
	},
	/// 샘플러. (samplers 의 번호와 배열의 원소, 쓰는 값은 텍스처 유닛의 번호다)
	Sampler {
		/// 번호.
		index: u32,
		/// 배열의 원소.
		element: u32,
	},
}

//==============================================================================
/// 짝 하나의 되비추기 자료. (GraphicsDevice 의 프로그램 물음에 백엔드가 답할 것 모두, 셰이더가 쓰지 않는 것은 없다)
///
/// # 예제
/// 그림자 블록에 유니폼 쓰기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderLooseBlock, ShaderReflection, ShaderUniform, ShaderUniformPlace, ShaderValueType};
/// use vanilla::graphicsdevice::UniformValue;
///
/// let reflection = ShaderReflection {
/// 	loose_blocks: [None, Some(ShaderLooseBlock { byte_count: 16, binding: 0 })],
/// 	uniforms: vec![ShaderUniform {
/// 		name: String::from("opacity"),
/// 		value_type: ShaderValueType { component: ShaderComponent::Float, column_count: 1, row_count: 1 },
/// 		count: 1,
/// 		is_array: false,
/// 		places: [None, Some(ShaderUniformPlace { byte_offset: 4, array_stride: 16, matrix_stride: 0 })],
/// 	}],
/// 	..ShaderReflection::default()
/// };
/// let mut fragment_bytes = [0u8; 16];
/// let location = reflection.find_uniform("opacity").unwrap();
/// assert_eq!(reflection.write_uniform([&mut [], &mut fragment_bytes], location, UniformValue::Float(1, &[0.5])), [false, true]);
/// assert_eq!(fragment_bytes[4..8], 0.5f32.to_le_bytes());
/// assert!(reflection.find_uniform("missing").is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShaderReflection {
	/// 정점과 조각의 느슨한 유니폼 블록. (그 단계가 느슨한 유니폼을 쓰지 않으면 None)
	pub loose_blocks: [Option<ShaderLooseBlock>; 2],
	/// 느슨한 유니폼.
	pub uniforms: Vec<ShaderUniform>,
	/// 이름 있는 유니폼 블록.
	pub blocks: Vec<ShaderUniformBlock>,
	/// 샘플러.
	pub samplers: Vec<ShaderSampler>,
	/// 정점 속성. (자리의 차례)
	pub attributes: Vec<ShaderAttribute>,
	/// 조각 출력. (자리의 차례)
	pub outputs: Vec<ShaderOutput>,
	/// 쓰임.
	pub features: ShaderFeatures,
}

impl ShaderReflection {
	//==============================================================================
	/// 유니폼 찾기. (GL 의 이름 꼴, `이름`, `이름[2]`, `이름[1].칸`, `이름[1].칸[2]`)
	///
	/// # 인자
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 자리. 셰이더가 쓰지 않거나, 배열이 아닌 것에 번호를 붙였거나, 번호가 배열을 넘으면 None. (GL 과 같다)
	//==============================================================================
	pub fn find_uniform(&self, name: &str) -> Option<ShaderUniformLocation> {
		// 끝의 [번호] 는 값의 배열의 원소다. (구조체 배열의 번호는 이름 안에 그대로 있다)
		let (base_name, element) = match name.strip_suffix(']').and_then(|text| text.rsplit_once('[')) {
			Some((base_name, element_text)) if !element_text.is_empty() && element_text.bytes().all(|byte| byte.is_ascii_digit()) => (base_name, Some(element_text.parse::<u32>().ok()?)),
			_ => (name, None),
		};
		let is_match = |entry_name: &str, is_array: bool, count: u32| entry_name == base_name && element.is_none_or(|element| is_array && element < count);
		let element = element.unwrap_or(0);
		if let Some(index) = self.uniforms.iter().position(|uniform| is_match(&uniform.name, uniform.is_array, uniform.count)) {
			return Some(ShaderUniformLocation::Value { index: index as u32, element });
		}
		self.samplers.iter().position(|sampler| is_match(&sampler.name, sampler.is_array, sampler.count)).map(|index| ShaderUniformLocation::Sampler { index: index as u32, element })
	}

	//==============================================================================
	/// 느슨한 유니폼의 값을 두 단계의 블록에 쓰기. (GraphicsDevice::write_uniform 이 그림자 블록을 채울 때)
	/// - 정점과 조각이 같은 유니폼을 다른 자리에 두면 둘 다 쓴다. 타입이 맞지 않는 값과 배열을 넘는 원소는 쓰지 않는다. (GL 의 uniform_* 와 같다)
	///
	/// # 인자
	/// - `block_bytes`: 정점과 조각의 블록 내용. (loose_blocks 의 바이트만큼)
	/// - `location`: find_uniform 이 준 자리. (샘플러면 하는 일이 없다)
	/// - `value`: 값.
	///
	/// # 돌려줌
	/// 단계마다 썼는지. (바뀐 블록만 올릴 때)
	//==============================================================================
	pub fn write_uniform(&self, block_bytes: [&mut [u8]; 2], location: ShaderUniformLocation, value: UniformValue) -> [bool; 2] {
		let ShaderUniformLocation::Value { index, element } = location else {
			return [false; 2];
		};
		let Some(uniform) = self.uniforms.get(index as usize) else {
			return [false; 2];
		};
		let value_type = uniform.value_type;
		let is_scalar_row = |count: u8| value_type.column_count == 1 && value_type.row_count == count;
		// 32 비트 낱말로 바꾼다. (열마다 성분, 원소마다 열)
		let word_list: Vec<u32> = match value {
			UniformValue::Float(count, values) if is_scalar_row(count) && value_type.component == ShaderComponent::Float => values.iter().map(|value| value.to_bits()).collect(),
			UniformValue::Float(count, values) if is_scalar_row(count) && value_type.component == ShaderComponent::Bool => values.iter().map(|value| u32::from(*value != 0.0)).collect(),
			UniformValue::Int(count, values) if is_scalar_row(count) && value_type.component == ShaderComponent::Bool => values.iter().map(|value| u32::from(*value != 0)).collect(),
			UniformValue::Int(count, values) if is_scalar_row(count) && value_type.component == ShaderComponent::Int => values.iter().map(|value| *value as u32).collect(),
			UniformValue::Uint(count, values) if is_scalar_row(count) && value_type.component == ShaderComponent::Bool => values.iter().map(|value| u32::from(*value != 0)).collect(),
			UniformValue::Uint(count, values) if is_scalar_row(count) && value_type.component == ShaderComponent::Uint => values.to_vec(),
			UniformValue::Matrix3(values) if value_type == (ShaderValueType { component: ShaderComponent::Float, column_count: 3, row_count: 3 }) => values.iter().map(|value| value.to_bits()).collect(),
			UniformValue::Matrix4(values) if value_type == (ShaderValueType { component: ShaderComponent::Float, column_count: 4, row_count: 4 }) => values.iter().map(|value| value.to_bits()).collect(),
			_ => return [false; 2],
		};
		let (column_count, row_count) = (usize::from(value_type.column_count), usize::from(value_type.row_count));
		let element_list = word_list.chunks_exact(column_count * row_count).take(uniform.count.saturating_sub(element) as usize);
		let mut is_written = [false; 2];
		for (stage, bytes) in block_bytes.into_iter().enumerate() {
			let Some(place) = uniform.places[stage] else {
				continue;
			};
			for (offset, words) in element_list.clone().enumerate() {
				let element_offset = place.byte_offset as usize + (element as usize + offset) * place.array_stride as usize;
				for (column, column_words) in words.chunks_exact(row_count).enumerate() {
					let column_offset = element_offset + column * place.matrix_stride as usize;
					for (target, word) in bytes[column_offset..column_offset + row_count * 4].chunks_exact_mut(4).zip(column_words) {
						target.copy_from_slice(&word.to_le_bytes());
					}
				}
				is_written[stage] = true;
			}
		}
		is_written
	}

	//==============================================================================
	/// 정점 속성의 구운 자리. (GraphicsDevice::find_attribute, 지을 때 자리를 골랐으면 백엔드가 그것을 먼저 답한다)
	///
	/// # 인자
	/// - `name`: 속성의 이름.
	///
	/// # 돌려줌
	/// 자리. 셰이더가 쓰지 않으면 None.
	//==============================================================================
	pub fn find_attribute(&self, name: &str) -> Option<u32> {
		self.attributes.iter().find(|attribute| attribute.name == name).map(|attribute| attribute.location)
	}

	//==============================================================================
	/// 정수로 읽는 정점 속성의 이름. (GraphicsDevice::list_integer_attributes)
	///
	/// # 돌려줌
	/// 이름들. (자리의 차례)
	//==============================================================================
	pub fn list_integer_attributes(&self) -> Vec<String> {
		self.attributes.iter().filter(|attribute| attribute.value_type.component != ShaderComponent::Float).map(|attribute| attribute.name.clone()).collect()
	}

	//==============================================================================
	/// 샘플러의 이름과 텍스처의 꼴. (GraphicsDevice::list_samplers)
	///
	/// # 돌려줌
	/// 샘플러들.
	//==============================================================================
	pub fn list_samplers(&self) -> Vec<ProgramSampler> {
		self.samplers.iter().map(|sampler| ProgramSampler { name: sampler.name.clone(), shape: sampler.shape, count: sampler.count }).collect()
	}

	//==============================================================================
	/// 이름 있는 유니폼 블록 찾기. (GraphicsDevice::set_program_uniform_block)
	///
	/// # 인자
	/// - `name`: 블록의 이름.
	///
	/// # 돌려줌
	/// 블록. 셰이더가 쓰지 않으면 None.
	//==============================================================================
	pub fn find_block(&self, name: &str) -> Option<&ShaderUniformBlock> {
		self.blocks.iter().find(|block| block.name == name)
	}
}

//==============================================================================
/// 덧붙인 셰이더의 갈래. (머리말의 'DirectX 12 와 Vulkan 의 변형')
///
/// # 예제
/// 점을 그리는 변형이 있는지 보기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderTarget, ShaderVariant, ShaderVariantKind};
///
/// let point = ShaderVariant { kind: ShaderVariantKind::PointQuads, integer_attributes: Vec::new(), vertex: vec![1], fragment: None };
/// let code = ShaderCode { target: ShaderTarget::Dxil, vertex: vec![2], fragment: vec![3], variants: vec![point] };
/// assert!(code.variants.iter().any(|variant| variant.kind == ShaderVariantKind::PointQuads));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaderVariantKind {
	/// 실수 속성을 정수로 받아 바꾸는 정점 셰이더.
	IntegerAttributes,
	/// 점 하나를 사각형으로 펼치는 정점 셰이더와, 점 안의 자리를 거기서 받는 조각 셰이더.
	PointQuads,
}

impl ShaderVariantKind {
	//==============================================================================
	/// 파일의 번호로 찾기.
	//==============================================================================
	fn from_byte(byte: u8) -> Result<ShaderVariantKind, String> {
		[ShaderVariantKind::IntegerAttributes, ShaderVariantKind::PointQuads].get(usize::from(byte)).copied().ok_or_else(|| format!("셰이더 꾸러미가 깨졌다. (모르는 변형 {})", byte))
	}
}

//==============================================================================
/// 짝에 덧붙인 셰이더 하나.
///
/// # 예제
/// 정수로 받는 관절 번호의 변형
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderVariant, ShaderVariantKind};
///
/// let variant = ShaderVariant { kind: ShaderVariantKind::IntegerAttributes, integer_attributes: vec![String::from("vertexJoints")], vertex: vec![1], fragment: None };
/// assert_eq!(variant.integer_attributes, ["vertexJoints"]);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderVariant {
	/// 갈래.
	pub kind: ShaderVariantKind,
	/// 정수로 받는 속성의 이름. (자리의 차례, IntegerAttributes 가 아니면 비었다)
	pub integer_attributes: Vec<String>,
	/// 정점 단계.
	pub vertex: Vec<u8>,
	/// 조각 단계. (None 이면 본래 것을 쓴다)
	pub fragment: Option<Vec<u8>>,
}

//==============================================================================
/// 표적 하나로 옮긴 두 단계. (MSL 은 UTF-8 글, DXIL 은 담는 통째의 바이트, SPIR-V 는 리틀 엔디언 32 비트 낱말들, metallib 는 단계마다 파일 하나의 바이트)
///
/// # 예제
/// MSL 의 글로 읽기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderTarget};
///
/// let code = ShaderCode { target: ShaderTarget::Msl, vertex: b"vertex".to_vec(), fragment: b"fragment".to_vec(), variants: Vec::new() };
/// assert_eq!(std::str::from_utf8(&code.vertex), Ok("vertex"));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderCode {
	/// 표적.
	pub target: ShaderTarget,
	/// 정점 단계.
	pub vertex: Vec<u8>,
	/// 조각 단계.
	pub fragment: Vec<u8>,
	/// 덧붙인 셰이더. (갈래의 차례, DXIL 과 SPIR-V 가 아니면 비었다)
	pub variants: Vec<ShaderVariant>,
}

impl ShaderCode {
	//==============================================================================
	/// 정점 꼴과 도형에 맞는 두 단계 고르기. (파이프라인을 지을 때)
	/// - Metal 의 것이면 늘 본래 것이다. (점의 크기와 정수를 실수로 읽는 꼴을 받는다)
	/// - SPIR-V 면 점은 본래 것으로 그린다. 정수를 실수로 읽는 꼴은 받지 않는 GPU 가 있어, 백엔드가 그런 GPU 에서만 integer_attributes 를 넘긴다.
	///
	/// # 인자
	/// - `integer_attributes`: 셰이더의 실수 속성 가운데 VertexFormat::Uscaled16x4 가 묶인 것의 이름. (차례는 상관없다, 셰이더가 읽지 않는 속성은 넣지 않는다)
	/// - `is_point`: 점을 그리는지.
	///
	/// # 돌려줌
	/// 정점과 조각. 맞는 변형을 굽지 않았으면 까닭과 할 일.
	///
	/// # 예제
	/// 관절 번호를 16 비트 정수로 넣는 파이프라인의 정점 셰이더 고르기
	/// ```rust
	/// use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderTarget, ShaderVariant, ShaderVariantKind};
	///
	/// let joint = ShaderVariant { kind: ShaderVariantKind::IntegerAttributes, integer_attributes: vec![String::from("vertexJoints")], vertex: vec![1], fragment: None };
	/// let code = ShaderCode { target: ShaderTarget::Dxil, vertex: vec![2], fragment: vec![3], variants: vec![joint] };
	/// assert_eq!(code.find_stages(&["vertexJoints"], false).unwrap(), [&[1u8][..], &[3u8][..]]);
	/// assert_eq!(code.find_stages(&[], false).unwrap(), [&[2u8][..], &[3u8][..]]);
	/// assert!(code.find_stages(&[], true).is_err());
	/// ```
	//==============================================================================
	pub fn find_stages(&self, integer_attributes: &[&str], is_point: bool) -> Result<[&[u8]; 2], String> {
		let is_point = is_point && self.target == ShaderTarget::Dxil;
		if matches!(self.target, ShaderTarget::Msl | ShaderTarget::Metallib) || (integer_attributes.is_empty() && !is_point) {
			return Ok([&self.vertex, &self.fragment]);
		}
		if is_point && !integer_attributes.is_empty() {
			return Err(format!("점을 그리면서 정점 속성 {} 를 16 비트 정수로 넣는 셰이더는 굽지 않는다. 그 속성을 실수로 넣는다.", integer_attributes.join(", ")));
		}
		let is_match = |variant: &&ShaderVariant| match variant.kind {
			ShaderVariantKind::IntegerAttributes => !is_point && variant.integer_attributes.len() == integer_attributes.len() && integer_attributes.iter().all(|name| variant.integer_attributes.iter().any(|attribute| attribute == name)),
			ShaderVariantKind::PointQuads => is_point,
		};
		if let Some(variant) = self.variants.iter().find(is_match) {
			return Ok([&variant.vertex, variant.fragment.as_ref().unwrap_or(&self.fragment)]);
		}
		if is_point {
			return Err(String::from("점의 크기를 정하지 않는 셰이더로 점을 그린다. (정점 셰이더가 gl_PointSize 를 쓰면 점의 변형이 구워진다)"));
		}
		let baked_text = self.variants.iter().find(|variant| variant.kind == ShaderVariantKind::IntegerAttributes).map_or(String::from("없다"), |variant| variant.integer_attributes.join(", "));
		Err(format!("정점 속성 {} 를 16 비트 정수로 넣는데, 꾸러미에 구워 둔 것은 {}. tools/shaderbaker 에 --integer-attribute <이름> 을 속성마다 주어 다시 굽거나, 그 속성을 실수로 넣는다.", integer_attributes.join(", "), baked_text))
	}
}

//==============================================================================
/// 점의 변형이 받는 상수 넷. (정점 단계의 b0, space4 에 32 비트 상수로 건다)
///
/// # 인자
/// - `viewport_size`: 뷰포트의 폭과 높이. (화소)
/// - `first_vertex`: 그리기의 first. (gl_VertexID 의 시작)
/// - `instance_index`: 인스턴스의 번호. (gl_InstanceID, 인스턴스로 그리지 않으면 0)
///
/// # 돌려줌
/// 상수의 비트.
///
/// # 예제
/// 1280 x 720 의 뷰포트에 처음부터 그리는 점
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::write_point_constants;
///
/// assert_eq!(write_point_constants([1280.0, 720.0], 0, 0), [1280.0f32.to_bits(), 720.0f32.to_bits(), 0, 0]);
/// ```
//==============================================================================
pub fn write_point_constants(viewport_size: [f32; 2], first_vertex: i32, instance_index: i32) -> [u32; 4] {
	[viewport_size[0].to_bits(), viewport_size[1].to_bits(), first_vertex as u32, instance_index as u32]
}

//==============================================================================
/// 짝 하나의 내용 모두. (굽는 도구가 쓰고, 찾는 쪽이 받는다)
///
/// # 예제
/// 꾸러미에서 꺼낸 짝에서 표적의 글 찾기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderPackPair, ShaderTarget};
///
/// fn find_code(pair: &ShaderPackPair, target: ShaderTarget) -> Option<&ShaderCode> {
/// 	pair.code_list.iter().find(|code| code.target == target)
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderPackPair {
	/// 정점 글의 해시.
	pub vertex_hash: SourceHash,
	/// 조각 글의 해시.
	pub fragment_hash: SourceHash,
	/// 이름. (사람이 보는 것, 여러 이름이 같은 짝이면 처음 것)
	pub name: String,
	/// 되비추기 자료.
	pub reflection: ShaderReflection,
	/// 이 짝으로 그린 파이프라인의 꼴들. (표적과 상관없다, 적은 것이 없으면 비었다)
	pub pipelines: Vec<ShaderPipeline>,
	/// 적은 실행에서 이 짝으로 처음 그린 차례. (작을수록 게임이 켜질 때 먼저 쓴다, 짓기만 하고 그리지 않았으면 u32::MAX, 짓지도 않았으면 UNBUILT_USE)
	pub first_use: u32,
	/// 옮긴 것들. (표적마다 하나)
	pub code_list: Vec<ShaderCode>,
}

/// 적은 실행이 짓지 않은 짝의 `first_use`. (창의 크기나 품질이 바뀌면 쓸 수 있어 함께 적은 것, 켤 때 미리 짓지 않는다)
pub const UNBUILT_USE: u32 = u32::MAX - 1;

//==============================================================================
/// 꾸러미에 적힌 짝 하나. (목록의 줄, 내용은 아직 읽지 않았다)
///
/// # 예제
/// 표적을 굽지 않은 짝 세기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderPack, ShaderTarget};
///
/// fn count_missing(pack: &ShaderPack, target: ShaderTarget) -> usize {
/// 	pack.list_entries().iter().filter(|entry| !entry.target_list.contains(&target)).count()
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ShaderPackEntry {
	/// 정점 글의 해시.
	pub vertex_hash: SourceHash,
	/// 조각 글의 해시.
	pub fragment_hash: SourceHash,
	/// 이름.
	pub name: String,
	/// 든 표적. (표적의 차례)
	pub target_list: Vec<ShaderTarget>,
	/// 적힌 파이프라인의 수.
	pub pipeline_count: u32,
	/// 처음 그린 차례. (ShaderPackPair 의 것)
	pub first_use: u32,
	/// 파이프라인의 덩어리. (하나도 없으면 None)
	pipeline_block: Option<u32>,
	reflection_block: u32,
	code_blocks: Vec<CodeBlocks>,
}

/// 표적 하나의 덩어리 번호들.
#[derive(Clone, Debug)]
struct CodeBlocks {
	/// 정점과 조각.
	stages: [u32; 2],
	/// 변형들.
	variants: Vec<VariantBlocks>,
}

/// 변형 하나의 덩어리 번호들.
#[derive(Clone, Debug)]
struct VariantBlocks {
	kind: ShaderVariantKind,
	integer_attributes: Vec<String>,
	vertex: u32,
	fragment: Option<u32>,
}

/// 덩어리 하나의 자리. (첫 덩어리의 시작에서 잰다)
#[derive(Clone, Copy, Debug)]
struct PackBlock {
	byte_offset: u64,
	byte_count: u32,
	inflated_byte_count: u32,
}

/// 꾸러미의 바이트가 있는 곳.
enum PackSource {
	/// 메모리.
	Bytes(Vec<u8>),
	/// 파일. (여러 스레드가 짝을 읽어도 되게 잠근다)
	File(Mutex<std::fs::File>),
}

impl PackSource {
	//==============================================================================
	/// 한 자리의 바이트 읽기.
	//==============================================================================
	fn read(&self, byte_offset: u64, byte_count: usize) -> Result<Vec<u8>, String> {
		match self {
			PackSource::Bytes(bytes) => {
				let start = usize::try_from(byte_offset).unwrap_or(usize::MAX);
				start.checked_add(byte_count).and_then(|end| bytes.get(start..end)).map(|bytes| bytes.to_vec()).ok_or_else(|| String::from("셰이더 꾸러미가 잘렸다."))
			}
			PackSource::File(file) => {
				let mut file = file.lock().unwrap_or_else(|error| error.into_inner());
				let mut bytes = vec![0; byte_count];
				file.seek(SeekFrom::Start(byte_offset)).and_then(|_| file.read_exact(&mut bytes)).map_err(|error| format!("셰이더 꾸러미를 읽지 못했다. ({})", error))?;
				Ok(bytes)
			}
		}
	}
}

//==============================================================================
/// 구운 꾸러미 하나. (열 때 목록만 읽는다)
///
/// # 예제
/// 꾸러미를 열어 두 글의 해시로 찾기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{read_sha256, ShaderCode, ShaderPack, ShaderTarget};
///
/// fn find_code(pack: &ShaderPack, vertex_source: &str, fragment_source: &str) -> Result<Option<ShaderCode>, String> {
/// 	match pack.find(&read_sha256(vertex_source.as_bytes()), &read_sha256(fragment_source.as_bytes())) {
/// 		Some(entry) => pack.read_code(entry, ShaderTarget::Dxil),
/// 		None => Ok(None),
/// 	}
/// }
///
/// assert!(ShaderPack::from_bytes(vec![0; 64]).is_err());
/// ```
//==============================================================================
pub struct ShaderPack {
	source: PackSource,
	tool: String,
	data_offset: u64,
	block_list: Vec<PackBlock>,
	entry_list: Vec<ShaderPackEntry>,
}

impl ShaderPack {
	//==============================================================================
	/// 파일에서 열기. (파일을 연 채로 들고, 짝을 물을 때 그 자리만 읽는다)
	///
	/// # 인자
	/// - `path`: 꾸러미 파일.
	///
	/// # 돌려줌
	/// 꾸러미. 열지 못하거나, 깨졌거나, 잘렸거나, 모르는 판이면 까닭.
	//==============================================================================
	pub fn open(path: &Path) -> Result<ShaderPack, String> {
		let with_path = |error_message: String| format!("{}: {}", path.display(), error_message);
		let file = std::fs::File::open(path).map_err(|error| with_path(format!("셰이더 꾸러미를 열지 못했다. ({})", error)))?;
		let byte_count = file.metadata().map_err(|error| with_path(format!("셰이더 꾸러미를 읽지 못했다. ({})", error)))?.len();
		ShaderPack::read(PackSource::File(Mutex::new(file)), byte_count).map_err(with_path)
	}

	//==============================================================================
	/// 메모리의 바이트에서 열기.
	///
	/// # 인자
	/// - `bytes`: 꾸러미 파일의 내용.
	///
	/// # 돌려줌
	/// 꾸러미. 깨졌거나, 잘렸거나, 모르는 판이면 까닭.
	//==============================================================================
	pub fn from_bytes(bytes: Vec<u8>) -> Result<ShaderPack, String> {
		let byte_count = bytes.len() as u64;
		ShaderPack::read(PackSource::Bytes(bytes), byte_count)
	}

	//==============================================================================
	/// 머리와 목록 읽기.
	//==============================================================================
	fn read(source: PackSource, byte_count: u64) -> Result<ShaderPack, String> {
		// 짧은 파일도 표시가 다르면 꾸러미가 아니라고 말한다.
		let mark = source.read(0, byte_count.min(SHADER_PACK_MARK.len() as u64) as usize)?;
		if !SHADER_PACK_MARK.starts_with(&mark) || mark.is_empty() {
			return Err(String::from("셰이더 꾸러미가 아니다. (파일의 표시가 다르다)"));
		}
		if byte_count < HEADER_BYTE_COUNT as u64 {
			return Err(String::from("셰이더 꾸러미가 잘렸다."));
		}
		let header = source.read(0, HEADER_BYTE_COUNT)?;
		let mut reader = ByteReader::new(&header[SHADER_PACK_MARK.len()..]);
		let version = reader.read_u32()?;
		if version != SHADER_PACK_VERSION {
			return Err(format!("셰이더 꾸러미의 판이 {} 이라 읽지 못한다. (이 엔진은 {}, 이 엔진의 tools/shaderbaker 로 다시 굽는다)", version, SHADER_PACK_VERSION));
		}
		let written_byte_count = reader.read_u64()?;
		if byte_count < written_byte_count {
			return Err(format!("셰이더 꾸러미가 잘렸다. ({} 바이트여야 하는데 {} 바이트다)", written_byte_count, byte_count));
		}
		if byte_count > written_byte_count {
			return Err(format!("셰이더 꾸러미가 깨졌다. ({} 바이트여야 하는데 {} 바이트다)", written_byte_count, byte_count));
		}
		let index_block = PackBlock { byte_offset: HEADER_BYTE_COUNT as u64, inflated_byte_count: reader.read_u32()?, byte_count: reader.read_u32()? };
		let index_bytes = inflate_block(&source, 0, &index_block)?;
		let data_offset = HEADER_BYTE_COUNT as u64 + u64::from(index_block.byte_count);
		let mut reader = ByteReader::new(&index_bytes);
		let tool = reader.read_text()?;
		let block_count = reader.read_u32()?;
		let mut block_list = Vec::new();
		for _ in 0..block_count {
			let block = PackBlock { byte_offset: reader.read_u64()?, byte_count: reader.read_u32()?, inflated_byte_count: reader.read_u32()? };
			if block.byte_offset.checked_add(u64::from(block.byte_count)).and_then(|end| end.checked_add(data_offset)).is_none_or(|end| end > byte_count) {
				return Err(String::from("셰이더 꾸러미가 깨졌다. (덩어리의 자리가 파일을 넘는다)"));
			}
			block_list.push(block);
		}
		let entry_count = reader.read_u32()?;
		let mut entry_list: Vec<ShaderPackEntry> = Vec::new();
		let check_block = |block: u32| if block < block_count { Ok(block) } else { Err(String::from("셰이더 꾸러미가 깨졌다. (없는 덩어리를 가리킨다)")) };
		for _ in 0..entry_count {
			let (vertex_hash, fragment_hash) = (reader.read_hash()?, reader.read_hash()?);
			let name = reader.read_text()?;
			let reflection_block = check_block(reader.read_u32()?)?;
			let [pipeline_count, pipeline_block, first_use] = reader.read_option()?.unwrap_or([0, 0, u32::MAX]);
			let pipeline_block = if pipeline_count > 0 { Some(check_block(pipeline_block)?) } else { None };
			let (mut target_list, mut code_blocks) = (Vec::new(), Vec::new());
			for _ in 0..reader.read_u8()? {
				target_list.push(ShaderTarget::from_byte(reader.read_u8()?)?);
				let stages = [check_block(reader.read_u32()?)?, check_block(reader.read_u32()?)?];
				let mut variants = Vec::new();
				for _ in 0..reader.read_u8()? {
					let kind = ShaderVariantKind::from_byte(reader.read_u8()?)?;
					let mut integer_attributes = Vec::new();
					for _ in 0..reader.read_u32()? {
						integer_attributes.push(reader.read_text()?);
					}
					variants.push(VariantBlocks { kind, integer_attributes, vertex: check_block(reader.read_u32()?)?, fragment: reader.read_option()?.map(|[block]| check_block(block)).transpose()? });
				}
				code_blocks.push(CodeBlocks { stages, variants });
			}
			// 찾기가 이 차례에 기댄다.
			if entry_list.last().is_some_and(|last| (last.vertex_hash, last.fragment_hash) >= (vertex_hash, fragment_hash)) {
				return Err(String::from("셰이더 꾸러미가 깨졌다. (짝의 차례가 어긋났다)"));
			}
			entry_list.push(ShaderPackEntry { vertex_hash, fragment_hash, name, target_list, pipeline_count, first_use, pipeline_block, reflection_block, code_blocks });
		}
		reader.finish()?;
		Ok(ShaderPack { source, tool, data_offset, block_list, entry_list })
	}

	//==============================================================================
	/// 구운 도구의 판. ("shaderbaker 0.4.6, glslang 16.7.0" 같은 것)
	///
	/// # 돌려줌
	/// 도구의 이름과 판.
	//==============================================================================
	pub fn get_tool(&self) -> &str {
		&self.tool
	}

	//==============================================================================
	/// 든 짝의 목록. (해시의 차례)
	///
	/// # 돌려줌
	/// 목록.
	//==============================================================================
	pub fn list_entries(&self) -> &[ShaderPackEntry] {
		&self.entry_list
	}

	//==============================================================================
	/// 두 해시로 짝 찾기.
	///
	/// # 인자
	/// - `vertex_hash`: 정점 글의 해시.
	/// - `fragment_hash`: 조각 글의 해시.
	///
	/// # 돌려줌
	/// 목록의 줄. 없으면 None.
	//==============================================================================
	pub fn find(&self, vertex_hash: &SourceHash, fragment_hash: &SourceHash) -> Option<&ShaderPackEntry> {
		self.entry_list.binary_search_by(|entry| (&entry.vertex_hash, &entry.fragment_hash).cmp(&(vertex_hash, fragment_hash))).ok().map(|index| &self.entry_list[index])
	}

	//==============================================================================
	/// 짝의 되비추기 자료 읽기.
	///
	/// # 인자
	/// - `entry`: 이 꾸러미의 목록에 있는 줄.
	///
	/// # 돌려줌
	/// 되비추기 자료. 깨졌으면 까닭.
	//==============================================================================
	pub fn read_reflection(&self, entry: &ShaderPackEntry) -> Result<ShaderReflection, String> {
		read_reflection_bytes(&self.read_block(entry.reflection_block)?)
	}

	//==============================================================================
	/// 짝으로 그린 파이프라인의 꼴들 읽기.
	///
	/// # 인자
	/// - `entry`: 이 꾸러미의 목록에 있는 줄.
	///
	/// # 돌려줌
	/// 꼴들. (적은 것이 없으면 비었다) 깨졌으면 까닭.
	//==============================================================================
	pub fn read_pipelines(&self, entry: &ShaderPackEntry) -> Result<Vec<ShaderPipeline>, String> {
		entry.pipeline_block.map_or(Ok(Vec::new()), |block| read_pipeline_list(&self.read_block(block)?, entry.pipeline_count))
	}

	//==============================================================================
	/// 짝의 옮긴 것 하나 읽기.
	///
	/// # 인자
	/// - `entry`: 이 꾸러미의 목록에 있는 줄.
	/// - `target`: 표적.
	///
	/// # 돌려줌
	/// 옮긴 두 단계와 변형들. 그 표적을 굽지 않았으면 None, 깨졌으면 까닭.
	//==============================================================================
	pub fn read_code(&self, entry: &ShaderPackEntry, target: ShaderTarget) -> Result<Option<ShaderCode>, String> {
		let Some(index) = entry.target_list.iter().position(|entry_target| *entry_target == target) else {
			return Ok(None);
		};
		let CodeBlocks { stages: [vertex_block, fragment_block], variants: variant_list } = &entry.code_blocks[index];
		let mut variants = Vec::new();
		for variant in variant_list {
			variants.push(ShaderVariant { kind: variant.kind, integer_attributes: variant.integer_attributes.clone(), vertex: self.read_block(variant.vertex)?, fragment: variant.fragment.map(|block| self.read_block(block)).transpose()? });
		}
		Ok(Some(ShaderCode { target, vertex: self.read_block(*vertex_block)?, fragment: self.read_block(*fragment_block)?, variants }))
	}

	//==============================================================================
	/// 짝의 내용 모두 읽기.
	///
	/// # 인자
	/// - `entry`: 이 꾸러미의 목록에 있는 줄.
	///
	/// # 돌려줌
	/// 짝. 깨졌으면 까닭.
	//==============================================================================
	pub fn read_pair(&self, entry: &ShaderPackEntry) -> Result<ShaderPackPair, String> {
		let mut code_list = Vec::new();
		for target in &entry.target_list {
			code_list.extend(self.read_code(entry, *target)?);
		}
		Ok(ShaderPackPair { vertex_hash: entry.vertex_hash, fragment_hash: entry.fragment_hash, name: entry.name.clone(), reflection: self.read_reflection(entry)?, pipelines: self.read_pipelines(entry)?, first_use: entry.first_use, code_list })
	}

	//==============================================================================
	/// 짝의 옮긴 것 하나의 크기. (내용을 읽지 않는다)
	///
	/// # 인자
	/// - `entry`: 이 꾸러미의 목록에 있는 줄.
	/// - `target`: 표적.
	///
	/// # 돌려줌
	/// 두 단계와 변형들을 더한 푼 바이트와 줄인 바이트. 그 표적을 굽지 않았으면 None. (다른 짝과 나눠 쓰는 덩어리도 저마다 센다)
	//==============================================================================
	pub fn read_code_size(&self, entry: &ShaderPackEntry, target: ShaderTarget) -> Option<(u64, u64)> {
		let index = entry.target_list.iter().position(|entry_target| *entry_target == target)?;
		let CodeBlocks { stages, variants } = &entry.code_blocks[index];
		let block_list: Vec<PackBlock> = stages.iter().copied().chain(variants.iter().flat_map(|variant| std::iter::once(variant.vertex).chain(variant.fragment))).map(|block| self.block_list[block as usize]).collect();
		Some((block_list.iter().map(|block| u64::from(block.inflated_byte_count)).sum(), block_list.iter().map(|block| u64::from(block.byte_count)).sum()))
	}

	//==============================================================================
	/// 덩어리 하나 풀기.
	//==============================================================================
	fn read_block(&self, block: u32) -> Result<Vec<u8>, String> {
		inflate_block(&self.source, self.data_offset, &self.block_list[block as usize])
	}
}

//==============================================================================
/// 덩어리를 읽어 풀기. (zlib 의 검사 합까지 본다)
//==============================================================================
fn inflate_block(source: &PackSource, data_offset: u64, block: &PackBlock) -> Result<Vec<u8>, String> {
	if block.inflated_byte_count > MAXIMUM_BLOCK_BYTE_COUNT || block.byte_count > MAXIMUM_BLOCK_BYTE_COUNT {
		return Err(String::from("셰이더 꾸러미가 깨졌다. (덩어리의 크기가 한도를 넘는다)"));
	}
	let bytes = source.read(data_offset + block.byte_offset, block.byte_count as usize)?;
	let mut inflated_bytes = Vec::new();
	let mut decoder = flate2::read::ZlibDecoder::new(bytes.as_slice()).take(u64::from(block.inflated_byte_count) + 1);
	decoder.read_to_end(&mut inflated_bytes).map_err(|error| format!("셰이더 꾸러미가 깨졌다. ({})", error))?;
	if inflated_bytes.len() != block.inflated_byte_count as usize || decoder.into_inner().total_in() != u64::from(block.byte_count) {
		return Err(String::from("셰이더 꾸러미가 깨졌다. (푼 크기가 다르다)"));
	}
	Ok(inflated_bytes)
}

//==============================================================================
/// 바이트 줄이기. (zlib, 가장 작게)
//==============================================================================
fn deflate_bytes(bytes: &[u8]) -> Vec<u8> {
	let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
	encoder.write_all(bytes).and_then(|_| encoder.finish()).expect("메모리에 줄이기는 실패하지 않는다")
}

//==============================================================================
/// 꾸러미의 바이트 짓기.
///
/// # 인자
/// - `tool`: 도구의 이름과 판. (시각과 경로를 넣지 않는다)
/// - `pair_list`: 담을 짝. (차례는 상관없다, 두 해시가 같은 것이 둘이면 뒤 것)
///
/// # 돌려줌
/// 파일의 내용. (같은 짝이면 넘긴 차례가 달라도 바이트까지 같다)
//==============================================================================
#[doc(hidden)]
pub fn write_shader_pack(tool: &str, pair_list: &[ShaderPackPair]) -> Vec<u8> {
	let pair_table: BTreeMap<(SourceHash, SourceHash), &ShaderPackPair> = pair_list.iter().map(|pair| ((pair.vertex_hash, pair.fragment_hash), pair)).collect();
	// 덩어리는 처음 쓰인 차례다. (내용이 같으면 하나를 나눠 쓴다)
	let mut block_table: HashMap<Vec<u8>, u32> = HashMap::new();
	let mut block_writer = ByteWriter::default();
	let mut data_bytes: Vec<u8> = Vec::new();
	let mut add_block = |bytes: Vec<u8>| -> u32 {
		let block_count = block_table.len() as u32;
		*block_table.entry(bytes).or_insert_with_key(|bytes| {
			let deflated_bytes = deflate_bytes(bytes);
			block_writer.write_u64(data_bytes.len() as u64);
			block_writer.write_u32(deflated_bytes.len() as u32);
			block_writer.write_u32(bytes.len() as u32);
			data_bytes.extend_from_slice(&deflated_bytes);
			block_count
		})
	};
	let mut entry_writer = ByteWriter::default();
	entry_writer.write_u32(pair_table.len() as u32);
	for pair in pair_table.values() {
		entry_writer.bytes.extend_from_slice(&pair.vertex_hash);
		entry_writer.bytes.extend_from_slice(&pair.fragment_hash);
		entry_writer.write_text(&pair.name);
		entry_writer.write_u32(add_block(write_reflection_bytes(&pair.reflection)));
		let (pipeline_count, pipeline_bytes) = write_pipeline_list(&pair.pipelines).expect("판에 붙일 수 있는 형식의 파이프라인만 싣는다");
		let pipeline_option = if pipeline_count > 0 {
			Some([pipeline_count, add_block(pipeline_bytes), pair.first_use])
		}
		else {
			(pair.first_use == UNBUILT_USE).then_some([0, 0, UNBUILT_USE])
		};
		entry_writer.write_option(pipeline_option);
		let code_table: BTreeMap<ShaderTarget, &ShaderCode> = pair.code_list.iter().map(|code| (code.target, code)).collect();
		entry_writer.write_u8(code_table.len() as u8);
		for (target, code) in code_table {
			entry_writer.write_u8(target.to_byte());
			entry_writer.write_u32(add_block(code.vertex.clone()));
			entry_writer.write_u32(add_block(code.fragment.clone()));
			entry_writer.write_u8(code.variants.len() as u8);
			for variant in &code.variants {
				entry_writer.write_u8(variant.kind as u8);
				entry_writer.write_u32(variant.integer_attributes.len() as u32);
				for name in &variant.integer_attributes {
					entry_writer.write_text(name);
				}
				entry_writer.write_u32(add_block(variant.vertex.clone()));
				entry_writer.write_option(variant.fragment.as_ref().map(|fragment| [add_block(fragment.clone())]));
			}
		}
	}
	let mut index_writer = ByteWriter::default();
	index_writer.write_text(tool);
	index_writer.write_u32(block_table.len() as u32);
	index_writer.bytes.extend_from_slice(&block_writer.bytes);
	index_writer.bytes.extend_from_slice(&entry_writer.bytes);
	let deflated_index = deflate_bytes(&index_writer.bytes);
	let mut writer = ByteWriter::default();
	writer.bytes.extend_from_slice(&SHADER_PACK_MARK);
	writer.write_u32(SHADER_PACK_VERSION);
	writer.write_u64((HEADER_BYTE_COUNT + deflated_index.len() + data_bytes.len()) as u64);
	writer.write_u32(index_writer.bytes.len() as u32);
	writer.write_u32(deflated_index.len() as u32);
	writer.bytes.extend_from_slice(&deflated_index);
	writer.bytes.extend_from_slice(&data_bytes);
	writer.bytes
}

//==============================================================================
/// 되비추기 자료를 바이트로.
//==============================================================================
fn write_reflection_bytes(reflection: &ShaderReflection) -> Vec<u8> {
	let mut writer = ByteWriter::default();
	for loose_block in reflection.loose_blocks {
		writer.write_option(loose_block.map(|block| [block.byte_count, block.binding]));
	}
	writer.write_u32(reflection.uniforms.len() as u32);
	for uniform in &reflection.uniforms {
		writer.write_text(&uniform.name);
		writer.write_value_type(uniform.value_type);
		writer.write_u32(uniform.count);
		writer.write_u8(u8::from(uniform.is_array));
		for place in uniform.places {
			writer.write_option(place.map(|place| [place.byte_offset, place.array_stride, place.matrix_stride]));
		}
	}
	writer.write_u32(reflection.blocks.len() as u32);
	for block in &reflection.blocks {
		writer.write_text(&block.name);
		writer.write_u32(block.byte_count);
		for binding in block.bindings {
			writer.write_option(binding.map(|binding| [binding]));
		}
	}
	writer.write_u32(reflection.samplers.len() as u32);
	for sampler in &reflection.samplers {
		writer.write_text(&sampler.name);
		writer.write_u8(match sampler.shape {
			TextureShape::Flat => 0,
			TextureShape::Cube => 1,
			TextureShape::Array(_) => 2,
			TextureShape::Volume(_) => 3,
		});
		writer.write_u8(sampler.component as u8);
		writer.write_u8(u8::from(sampler.is_compare));
		writer.write_u32(sampler.count);
		writer.write_u8(u8::from(sampler.is_array));
		for slot in sampler.slots {
			writer.write_option(slot.map(|slot| [slot]));
		}
	}
	writer.write_u32(reflection.attributes.len() as u32);
	for attribute in &reflection.attributes {
		writer.write_text(&attribute.name);
		writer.write_value_type(attribute.value_type);
		writer.write_u32(attribute.location);
		writer.write_option(attribute.source_location.map(|location| [location]));
	}
	writer.write_u32(reflection.outputs.len() as u32);
	for output in &reflection.outputs {
		writer.write_text(&output.name);
		writer.write_u32(output.location);
		writer.write_value_type(output.value_type);
		writer.write_u32(output.count);
	}
	let features = &reflection.features;
	for is_used in [features.writes_fragment_depth, features.uses_discard, features.writes_point_size, features.reads_point_coordinate, features.reads_vertex_index, features.reads_instance_index] {
		writer.write_u8(u8::from(is_used));
	}
	writer.bytes
}

//==============================================================================
/// 바이트에서 되비추기 자료 읽기.
//==============================================================================
fn read_reflection_bytes(bytes: &[u8]) -> Result<ShaderReflection, String> {
	let mut reader = ByteReader::new(bytes);
	let mut reflection = ShaderReflection::default();
	for loose_block in &mut reflection.loose_blocks {
		*loose_block = reader.read_option()?.map(|[byte_count, binding]| ShaderLooseBlock { byte_count, binding });
	}
	for _ in 0..reader.read_u32()? {
		let (name, value_type) = (reader.read_text()?, reader.read_value_type()?);
		let (count, is_array) = (reader.read_u32()?, reader.read_flag()?);
		let mut places = [None; 2];
		for place in &mut places {
			*place = reader.read_option()?.map(|[byte_offset, array_stride, matrix_stride]| ShaderUniformPlace { byte_offset, array_stride, matrix_stride });
		}
		reflection.uniforms.push(ShaderUniform { name, value_type, count, is_array, places });
	}
	for _ in 0..reader.read_u32()? {
		let (name, byte_count) = (reader.read_text()?, reader.read_u32()?);
		let mut bindings = [None; 2];
		for binding in &mut bindings {
			*binding = reader.read_option()?.map(|[binding]| binding);
		}
		reflection.blocks.push(ShaderUniformBlock { name, byte_count, bindings });
	}
	for _ in 0..reader.read_u32()? {
		let name = reader.read_text()?;
		let shape = match reader.read_u8()? {
			0 => TextureShape::Flat,
			1 => TextureShape::Cube,
			2 => TextureShape::Array(0),
			3 => TextureShape::Volume(0),
			shape => return Err(format!("셰이더 꾸러미가 깨졌다. (모르는 텍스처의 꼴 {})", shape)),
		};
		let component = ShaderComponent::from_byte(reader.read_u8()?)?;
		let (is_compare, count, is_array) = (reader.read_flag()?, reader.read_u32()?, reader.read_flag()?);
		let mut slots = [None; 2];
		for slot in &mut slots {
			*slot = reader.read_option()?.map(|[slot]| slot);
		}
		reflection.samplers.push(ShaderSampler { name, shape, component, is_compare, count, is_array, slots });
	}
	for _ in 0..reader.read_u32()? {
		let (name, value_type, location) = (reader.read_text()?, reader.read_value_type()?, reader.read_u32()?);
		reflection.attributes.push(ShaderAttribute { name, value_type, location, source_location: reader.read_option()?.map(|[location]| location) });
	}
	for _ in 0..reader.read_u32()? {
		reflection.outputs.push(ShaderOutput { name: reader.read_text()?, location: reader.read_u32()?, value_type: reader.read_value_type()?, count: reader.read_u32()? });
	}
	reflection.features = ShaderFeatures {
		writes_fragment_depth: reader.read_flag()?,
		uses_discard: reader.read_flag()?,
		writes_point_size: reader.read_flag()?,
		reads_point_coordinate: reader.read_flag()?,
		reads_vertex_index: reader.read_flag()?,
		reads_instance_index: reader.read_flag()?,
	};
	reader.finish()?;
	Ok(reflection)
}

//==============================================================================
/// 바이트 쓰기. (리틀 엔디언)
//==============================================================================
#[derive(Default)]
struct ByteWriter {
	bytes: Vec<u8>,
}

impl ByteWriter {
	//==============================================================================
	/// 한 바이트 쓰기.
	//==============================================================================
	fn write_u8(&mut self, value: u8) {
		self.bytes.push(value);
	}

	//==============================================================================
	/// 32 비트 수 쓰기.
	//==============================================================================
	fn write_u32(&mut self, value: u32) {
		self.bytes.extend_from_slice(&value.to_le_bytes());
	}

	//==============================================================================
	/// 64 비트 수 쓰기.
	//==============================================================================
	fn write_u64(&mut self, value: u64) {
		self.bytes.extend_from_slice(&value.to_le_bytes());
	}

	//==============================================================================
	/// 글 쓰기. (바이트 수와 UTF-8)
	//==============================================================================
	fn write_text(&mut self, text: &str) {
		self.write_u32(text.len() as u32);
		self.bytes.extend_from_slice(text.as_bytes());
	}

	//==============================================================================
	/// 있거나 없는 수 몇 쓰기. (있으면 1 과 수들, 없으면 0)
	//==============================================================================
	fn write_option<const COUNT: usize>(&mut self, value_list: Option<[u32; COUNT]>) {
		self.write_u8(u8::from(value_list.is_some()));
		for value in value_list.into_iter().flatten() {
			self.write_u32(value);
		}
	}

	//==============================================================================
	/// 값의 타입 쓰기. (세 바이트)
	//==============================================================================
	fn write_value_type(&mut self, value_type: ShaderValueType) {
		self.bytes.extend_from_slice(&[value_type.component as u8, value_type.column_count, value_type.row_count]);
	}
}

//==============================================================================
/// 바이트 읽기. (모자라면 Err, 멈추지 않는다)
//==============================================================================
struct ByteReader<'a> {
	bytes: &'a [u8],
}

impl<'a> ByteReader<'a> {
	//==============================================================================
	/// 생성.
	//==============================================================================
	fn new(bytes: &'a [u8]) -> ByteReader<'a> {
		ByteReader { bytes }
	}

	//==============================================================================
	/// 바이트 몇 개 읽기.
	//==============================================================================
	fn read_bytes(&mut self, count: usize) -> Result<&'a [u8], String> {
		if count > self.bytes.len() {
			return Err(String::from("셰이더 꾸러미가 깨졌다. (자료가 모자란다)"));
		}
		let (bytes, rest) = self.bytes.split_at(count);
		self.bytes = rest;
		Ok(bytes)
	}

	//==============================================================================
	/// 바이트 몇 개를 배열로 읽기.
	//==============================================================================
	fn read_array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT], String> {
		let mut array = [0; COUNT];
		array.copy_from_slice(self.read_bytes(COUNT)?);
		Ok(array)
	}

	//==============================================================================
	/// 한 바이트 읽기.
	//==============================================================================
	fn read_u8(&mut self) -> Result<u8, String> {
		Ok(self.read_array::<1>()?[0])
	}

	//==============================================================================
	/// 참과 거짓 읽기.
	//==============================================================================
	fn read_flag(&mut self) -> Result<bool, String> {
		Ok(self.read_u8()? != 0)
	}

	//==============================================================================
	/// 32 비트 수 읽기.
	//==============================================================================
	fn read_u32(&mut self) -> Result<u32, String> {
		Ok(u32::from_le_bytes(self.read_array()?))
	}

	//==============================================================================
	/// 64 비트 수 읽기.
	//==============================================================================
	fn read_u64(&mut self) -> Result<u64, String> {
		Ok(u64::from_le_bytes(self.read_array()?))
	}

	//==============================================================================
	/// 해시 읽기.
	//==============================================================================
	fn read_hash(&mut self) -> Result<SourceHash, String> {
		self.read_array()
	}

	//==============================================================================
	/// 글 읽기.
	//==============================================================================
	fn read_text(&mut self) -> Result<String, String> {
		let byte_count = self.read_u32()? as usize;
		String::from_utf8(self.read_bytes(byte_count)?.to_vec()).map_err(|_| String::from("셰이더 꾸러미가 깨졌다. (글이 UTF-8 이 아니다)"))
	}

	//==============================================================================
	/// 있거나 없는 수 몇 읽기.
	//==============================================================================
	fn read_option<const COUNT: usize>(&mut self) -> Result<Option<[u32; COUNT]>, String> {
		if !self.read_flag()? {
			return Ok(None);
		}
		let mut value_list = [0; COUNT];
		for value in &mut value_list {
			*value = self.read_u32()?;
		}
		Ok(Some(value_list))
	}

	//==============================================================================
	/// 값의 타입 읽기.
	//==============================================================================
	fn read_value_type(&mut self) -> Result<ShaderValueType, String> {
		let [component, column_count, row_count] = self.read_array()?;
		Ok(ShaderValueType { component: ShaderComponent::from_byte(component)?, column_count, row_count })
	}

	//==============================================================================
	/// 다 읽었는지 보기. (남은 것이 있으면 꼴이 어긋난 것이다)
	//==============================================================================
	fn finish(&self) -> Result<(), String> {
		if self.bytes.is_empty() { Ok(()) } else { Err(String::from("셰이더 꾸러미가 깨졌다. (자료가 남는다)")) }
	}
}
