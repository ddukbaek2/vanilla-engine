//==============================================================================
//! 웹(wasm)의 굽기. (원본 vanilla.js 의 씬 에디터가 웹 워커 여럿에서 부른다, 셈은 명령줄과 같은 함수다)
//! - 짓기: 저장소에서
//!   ```text
//!   cargo rustc --release -p vanilla-engine-lightbaker --lib --crate-type cdylib --target wasm32-unknown-unknown
//!   ```
//!   나온 lightbaker.wasm 을 원본의 tools/sceneviewer/lightbaker.wasm 으로 옮긴다. (원본의 tools/sceneviewer/buildlightbaker.mjs 가 이 둘과 쓰지 않는 내보내기 지우기를 한 번에 한다)
//! - C ABI 와 선형 메모리로만 주고받는다. (wasm-bindgen 의 묶음 코드가 없다) 받는 바이트는 부르는 쪽이 lightbaker_allocate 로 얻은 자리에 쓰고, 받은 함수가 그 자리를 거둔다.
//!   내는 바이트는 lightbaker_get_output_pointer 와 lightbaker_get_output_length 로 읽는다. (다음 부름까지 남는다) 함수는 잘 되었으면 1, 못 했으면 0 을 돌려주고, 못 한 까닭은 낸 바이트의 JSON { file, text } 다. (file 은 읽다가 막힌 파일, 없으면 "")
//! - 워커마다 인스턴스를 따로 두고, 모두 같은 파일과 자료로 시작한다. (준비는 장면만으로 정해져 저마다 지어도 같다) 그중 하나가 결과를 모은다.
//!   1. add_file 로 자료가 부르는 파일들을 주고 start. (낸 것은 { sizes, probeCount, sampleCount, probeSampleCount, isDenoised })
//!   2. 한 장마다 open_atlas, 텍셀 구간을 나눠 bake_texels, 모으는 쪽에 put_texels.
//!      거르기가 켜졌으면 모으는 쪽의 read_rows 로 줄을 떼어 filter_rows, 모으는 쪽에 put_filtered. 끝으로 모으는 쪽의 close_atlas.
//!   3. 프로브 구간을 나눠 bake_probes, 모으는 쪽에 put_probes.
//!   4. 모으는 쪽의 finish. (낸 것은 [목록 JSON 의 길이 u32][목록 JSON { files: [{ name, byteLength }], messages, overlapCount }][파일들의 바이트를 이어 붙인 것])
//==============================================================================
use crate::bake::{bake_atlas_texel, bake_probe, collect_probes, create_atlas_plan, filter_rows, finish_atlas, prepare_bake, AtlasPlan, BakePlan, BakeResult, BakedAtlas, TexelSample, FILTER_REACH};
use crate::output::create_result_files;
use crate::scene::BakeScene;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 텍셀 구간 하나의 표본 수. (일을 나누는 크기, 한 구간이 0.1 초 안팎이다)
const CHUNK_SAMPLE_COUNT: usize = 65536;
/// 텍셀 구간 하나의 텍셀 수의 상한.
const CHUNK_TEXEL_LIMIT: usize = 4096;

/// 굽는 중인 것.
struct Session {
	scene: BakeScene,
	plan: BakePlan,
	/// 지금 굽는 장.
	atlas: Option<AtlasPlan>,
	/// 모은 텍셀. (모으는 쪽만)
	sample_list: Vec<Option<TexelSample>>,
	/// 모은 거른 값. (read_rows 가 거르기 앞의 값을 주도록 close_atlas 에서 넣는다)
	filtered_list: Vec<Vec<u32>>,
	/// 다 구운 장.
	atlas_list: Vec<BakedAtlas>,
	/// 모은 프로브.
	probe_list: Vec<Option<[f32; 27]>>,
	texel_count: usize,
	/// 세모 둘 이상이 덮은 텍셀. (파일의 두 번째 UV 가 겹친 것)
	overlap_count: usize,
}

thread_local! {
	static FILE_TABLE: RefCell<HashMap<String, Vec<u8>>> = RefCell::new(HashMap::new());
	static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
	static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

//==============================================================================
/// 받을 바이트의 자리.
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_allocate(byte_length: usize) -> *mut u8 {
	Box::into_raw(vec![0u8; byte_length].into_boxed_slice()) as *mut u8
}

//==============================================================================
/// 받은 바이트 거두기.
/// # Safety
/// pointer 는 lightbaker_allocate(byte_length) 가 준 자리이고 한 번만 거둔다.
//==============================================================================
unsafe fn take_bytes(pointer: *mut u8, byte_length: usize) -> Vec<u8> {
	Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, byte_length)).into_vec()
}

//==============================================================================
/// 바이트를 32 비트 수들로.
//==============================================================================
fn read_words(bytes: &[u8]) -> Vec<u32> {
	bytes.chunks_exact(4).map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]])).collect()
}

//==============================================================================
/// 32 비트 수들을 내기.
//==============================================================================
fn write_words(words: impl Iterator<Item = u32>) -> u32 {
	write_output(words.flat_map(u32::to_le_bytes).collect())
}

fn write_output(bytes: Vec<u8>) -> u32 {
	OUTPUT.set(bytes);
	1
}

fn write_error(file_name: &str, text: &str) -> u32 {
	write_output(json!({ "file": file_name, "text": text }).to_string().into_bytes());
	0
}

//==============================================================================
/// 굽는 중인 것과 지금 장으로 일하기.
//==============================================================================
fn use_session(work: impl FnOnce(&mut Session) -> u32) -> u32 {
	SESSION.with_borrow_mut(|session| session.as_mut().map_or_else(|| write_error("", "굽기를 시작하지 않았다."), work))
}

fn use_atlas(work: impl FnOnce(&Session, &AtlasPlan) -> u32) -> u32 {
	use_session(|session| session.atlas.as_ref().map_or_else(|| write_error("", "펼친 장이 없다."), |atlas| work(session, atlas)))
}

#[no_mangle]
pub extern "C" fn lightbaker_get_output_pointer() -> *const u8 {
	OUTPUT.with_borrow(|output| output.as_ptr())
}

#[no_mangle]
pub extern "C" fn lightbaker_get_output_length() -> usize {
	OUTPUT.with_borrow(|output| output.len())
}

//==============================================================================
/// 자료가 부르는 파일 하나 주기.
/// # Safety
/// 두 자리 모두 lightbaker_allocate 가 준 것이다.
//==============================================================================
#[no_mangle]
pub unsafe extern "C" fn lightbaker_add_file(name_pointer: *mut u8, name_length: usize, pointer: *mut u8, byte_length: usize) {
	let name = String::from_utf8_lossy(&take_bytes(name_pointer, name_length)).into_owned();
	let bytes = take_bytes(pointer, byte_length);
	FILE_TABLE.with_borrow_mut(|file_table| file_table.insert(name, bytes));
}

//==============================================================================
/// 자료를 읽고 준비하기.
/// # Safety
/// pointer 는 lightbaker_allocate 가 준 것이다.
//==============================================================================
#[no_mangle]
pub unsafe extern "C" fn lightbaker_start(pointer: *mut u8, byte_length: usize) -> u32 {
	let json_text = String::from_utf8_lossy(&take_bytes(pointer, byte_length)).into_owned();
	let last_file_name = RefCell::new(String::new());
	let result = FILE_TABLE.with_borrow(|file_table| {
		BakeScene::read_with(&json_text, &|file_name| {
			last_file_name.replace(String::from(file_name));
			file_table.get(file_name).cloned().ok_or_else(|| format!("{} 을 받지 못했다.", file_name))
		})
	});
	let mut scene = match result {
		Ok(scene) => {
			scene
		}
		Err(error_message) => {
			return write_error(&last_file_name.borrow(), &error_message);
		}
	};
	let plan = prepare_bake(&mut scene);
	let description = json!({ "sizes": plan.size_list, "probeCount": scene.probe_grid.map_or(0, |grid| grid.get_count()), "sampleCount": scene.settings.sample_count, "probeSampleCount": scene.settings.probe_sample_count, "isDenoised": scene.settings.is_denoised });
	SESSION.set(Some(Session { scene, plan, atlas: None, sample_list: Vec::new(), filtered_list: Vec::new(), atlas_list: Vec::new(), probe_list: Vec::new(), texel_count: 0, overlap_count: 0 }));
	write_output(description.to_string().into_bytes())
}

//==============================================================================
/// 한 장 펼치기. (낸 것은 텍셀 구간의 끝들, 32 비트 수, 한 구간의 일이 비슷하다)
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_open_atlas(atlas_index: usize) -> u32 {
	use_session(|session| {
		session.atlas = None; // 앞 장의 자리를 먼저 돌려준다.
		let atlas = create_atlas_plan(&session.scene, &session.plan, atlas_index);
		let texel_count = (atlas.coverage.size * atlas.coverage.size) as usize;
		let chunk_texel_count = (CHUNK_SAMPLE_COUNT / session.scene.settings.sample_count as usize).clamp(1, CHUNK_TEXEL_LIMIT);
		let mut end_list = Vec::new();
		let mut covered_count = 0;
		for texel in 0..texel_count {
			covered_count += usize::from(atlas.coverage.is_covered(texel));
			if covered_count == chunk_texel_count || texel + 1 == texel_count {
				end_list.push(texel as u32 + 1);
				covered_count = 0;
			}
		}
		session.atlas = Some(atlas);
		write_words(end_list.into_iter())
	})
}

//==============================================================================
/// 텍셀 구간 굽기. (낸 것은 구운 텍셀마다 [텍셀 번호][TexelSample 의 수들])
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_bake_texels(first: usize, end: usize) -> u32 {
	use_atlas(|session, atlas| write_words((first..end).filter_map(|texel| bake_atlas_texel(&session.scene, &session.plan.surface, atlas, texel).map(|sample| (texel, sample))).flat_map(|(texel, sample)| std::iter::once(texel as u32).chain(sample.to_words()))))
}

//==============================================================================
/// 구운 텍셀 모으기.
/// # Safety
/// pointer 는 lightbaker_allocate 가 준 것이다.
//==============================================================================
#[no_mangle]
pub unsafe extern "C" fn lightbaker_put_texels(pointer: *mut u8, byte_length: usize) -> u32 {
	let words = read_words(&take_bytes(pointer, byte_length));
	use_session(|session| {
		let size = session.atlas.as_ref().map_or(0, |atlas| atlas.coverage.size as usize);
		session.sample_list.resize(size * size, None);
		for entry in words.chunks_exact(1 + TexelSample::WORD_COUNT) {
			session.sample_list[entry[0] as usize] = Some(TexelSample::from_words(&entry[1..]));
		}
		write_output(Vec::new())
	})
}

//==============================================================================
/// 거를 줄 떼기. (낸 것은 [거르기에 드는 첫 줄][그 줄 수][구운 텍셀마다 텍셀 번호와 TexelSample 의 수들])
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_read_rows(first_row: u32, end_row: u32) -> u32 {
	use_atlas(|session, atlas| {
		let size = atlas.coverage.size;
		let window_first = first_row.saturating_sub(FILTER_REACH);
		let window_end = (end_row + FILTER_REACH).min(size);
		let entries = ((window_first * size) as usize..(window_end * size) as usize).filter_map(|texel| session.sample_list.get(texel).copied().flatten().map(|sample| (texel, sample)));
		write_words([window_first, window_end - window_first].into_iter().chain(entries.flat_map(|(texel, sample)| std::iter::once(texel as u32).chain(sample.to_words()))))
	})
}

//==============================================================================
/// 떼어 준 줄 거르기. (낸 것은 first_row 부터 end_row 앞까지의 텍셀마다 [텍셀 번호][거른 값])
/// # Safety
/// pointer 는 lightbaker_allocate 가 준 것이다.
//==============================================================================
#[no_mangle]
pub unsafe extern "C" fn lightbaker_filter_rows(pointer: *mut u8, byte_length: usize, first_row: u32, end_row: u32) -> u32 {
	let words = read_words(&take_bytes(pointer, byte_length));
	use_atlas(|session, atlas| {
		let size = atlas.coverage.size;
		let window_start = (words[0] * size) as usize;
		let mut sample_list = vec![None; (words[1] * size) as usize];
		for entry in words[2..].chunks_exact(1 + TexelSample::WORD_COUNT) {
			sample_list[entry[0] as usize - window_start] = Some(TexelSample::from_words(&entry[1..]));
		}
		let sample_list = filter_rows(&session.plan.surface, sample_list, size, atlas.texel_size, 1);
		write_words(((first_row * size) as usize..(end_row * size) as usize).filter_map(|texel| sample_list[texel - window_start].as_ref().map(|sample| (texel, sample))).flat_map(|(texel, sample)| std::iter::once(texel as u32).chain(sample.to_filtered_words())))
	})
}

//==============================================================================
/// 거른 값 모으기.
/// # Safety
/// pointer 는 lightbaker_allocate 가 준 것이다.
//==============================================================================
#[no_mangle]
pub unsafe extern "C" fn lightbaker_put_filtered(pointer: *mut u8, byte_length: usize) -> u32 {
	let words = read_words(&take_bytes(pointer, byte_length));
	use_session(|session| {
		session.filtered_list.push(words);
		write_output(Vec::new())
	})
}

//==============================================================================
/// 모은 텍셀로 한 장 마무리하기.
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_close_atlas() -> u32 {
	use_session(|session| {
		let Some(atlas) = session.atlas.take() else {
			return write_error("", "펼친 장이 없다.");
		};
		let mut sample_list = std::mem::take(&mut session.sample_list);
		sample_list.resize((atlas.coverage.size * atlas.coverage.size) as usize, None);
		for words in std::mem::take(&mut session.filtered_list) {
			for entry in words.chunks_exact(1 + TexelSample::FILTERED_WORD_COUNT) {
				if let Some(sample) = &mut sample_list[entry[0] as usize] {
					sample.set_filtered_words(&entry[1..]);
				}
			}
		}
		session.texel_count += atlas.covered_count;
		session.overlap_count += atlas.overlap_count;
		let baked = finish_atlas(&session.scene, &session.plan, &atlas, &sample_list, 1, &|_| {});
		session.atlas_list.push(baked);
		write_output(Vec::new())
	})
}

//==============================================================================
/// 프로브 구간 굽기. (낸 것은 프로브마다 [번호][구웠으면 1, 벽 속이면 0][계수 27])
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_bake_probes(first: usize, end: usize) -> u32 {
	use_session(|session| {
		let Some(grid) = &session.scene.probe_grid else {
			return write_error("", "구울 프로브가 없다.");
		};
		write_words((first..end).flat_map(|probe_index| {
			let result = bake_probe(&session.scene, &session.plan.surface, grid, probe_index);
			[probe_index as u32, u32::from(result.is_some())].into_iter().chain(result.unwrap_or([0.0; 27]).map(f32::to_bits))
		}))
	})
}

//==============================================================================
/// 구운 프로브 모으기.
/// # Safety
/// pointer 는 lightbaker_allocate 가 준 것이다.
//==============================================================================
#[no_mangle]
pub unsafe extern "C" fn lightbaker_put_probes(pointer: *mut u8, byte_length: usize) -> u32 {
	let words = read_words(&take_bytes(pointer, byte_length));
	use_session(|session| {
		session.probe_list.resize(session.scene.probe_grid.map_or(0, |grid| grid.get_count()), None);
		for entry in words.chunks_exact(29) {
			session.probe_list[entry[0] as usize] = if entry[1] == 1 { Some(std::array::from_fn(|index| f32::from_bits(entry[2 + index]))) } else { None };
		}
		write_output(Vec::new())
	})
}

//==============================================================================
/// 결과 파일들 내기. (굽는 중인 것은 비운다)
//==============================================================================
#[no_mangle]
pub extern "C" fn lightbaker_finish() -> u32 {
	let Some(mut session) = SESSION.take() else {
		return write_error("", "굽기를 시작하지 않았다.");
	};
	let probes = session.scene.probe_grid.map(|grid| collect_probes(&session.plan.surface, grid, std::mem::take(&mut session.probe_list)));
	let result = BakeResult { atlas_list: session.atlas_list, placement_list: session.plan.placement_list, probes, message_list: session.plan.message_list, texel_count: session.texel_count };
	let files = FILE_TABLE.with_borrow(|file_table| create_result_files(&session.scene, &result, &|file_name| file_table.get(file_name).cloned().ok_or_else(|| format!("{} 을 받지 못했다.", file_name))));
	match files {
		Ok(file_list) => {
			let files: Vec<serde_json::Value> = file_list.iter().map(|(name, bytes)| json!({ "name": name, "byteLength": bytes.len() })).collect();
			let description = json!({ "files": files, "messages": result.message_list, "texelCount": result.texel_count, "overlapCount": session.overlap_count }).to_string().into_bytes();
			let mut output = (description.len() as u32).to_le_bytes().to_vec();
			output.extend(description);
			for (_, bytes) in file_list {
				output.extend(bytes);
			}
			write_output(output)
		}
		Err(error_message) => {
			write_error("", &error_message)
		}
	}
}
