//==============================================================================
//! 구운 HLSL 을 윈도우의 셰이더 컴파일러(d3dcompiler_47.dll 의 D3DCompile)로 짓는 시험. (윈도우에서 손으로만)
//! - `VANILLA_SHADER_PACK=<꾸러미> cargo test -p vanilla-engine-shaderbaker --test hlsl -- --ignored --nocapture`
//!   GitHub Actions 의 .github/workflows/directx.yml 이 '셰이더' 를 고르면 돌린다.
//! - 짝마다 vs_5_1 과 ps_5_1 로 지어지고, 조각 입력의 레지스터가 정점 출력과 같은지 본다. (다르면 DirectX 12 가 파이프라인을 짓지 않는다)
//! - 컴파일러가 안에서 죽으면 짓던 짝의 이름을 표준 오류에 적고 끝난다.
//==============================================================================
#![cfg(target_os = "windows")]

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::{c_char, c_void, CString};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use vanilla::core::graphicsdevice::shaderpack::{ShaderPack, ShaderTarget};

/// ID3DBlob 의 함수 표. (IUnknown 의 셋 다음)
#[repr(C)]
struct BlobTable {
	query_interface: unsafe extern "system" fn(*mut Blob, *const c_void, *mut *mut c_void) -> i32,
	add_reference: unsafe extern "system" fn(*mut Blob) -> u32,
	release: unsafe extern "system" fn(*mut Blob) -> u32,
	get_buffer_pointer: unsafe extern "system" fn(*mut Blob) -> *mut c_void,
	get_buffer_size: unsafe extern "system" fn(*mut Blob) -> usize,
}

#[repr(C)]
struct Blob {
	table: *const BlobTable,
}

/// D3DCompile 의 꼴.
type CompileFunction = unsafe extern "system" fn(*const c_void, usize, *const c_char, *const c_void, *const c_void, *const c_char, *const c_char, u32, u32, *mut *mut Blob, *mut *mut Blob) -> i32;

/// EXCEPTION_POINTERS. (기록의 첫 칸이 예외의 번호다)
#[repr(C)]
struct ExceptionPointers {
	record: *const u32,
	context: *const c_void,
}

/// 아무도 받지 않은 예외를 윈도우가 넘기는 함수의 꼴.
type ExceptionFilter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;

extern "system" {
	fn LoadLibraryA(name: *const c_char) -> *mut c_void;
	fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
	fn SetUnhandledExceptionFilter(filter: Option<ExceptionFilter>) -> Option<ExceptionFilter>;
}

thread_local! {
	/// 이 스레드가 짓고 있는 글의 이름.
	static COMPILING_LABEL: Cell<&'static str> = const { Cell::new("없음") };
}

//==============================================================================
/// 컴파일러가 안에서 죽을 때 짓던 글의 이름을 표준 오류에 적고 프로세스를 끝낸다. (죽은 스레드에서 불린다)
/// - 시험 틀이 모으는 eprintln 은 프로세스와 함께 사라지므로 표준 오류에 바로 쓴다.
//==============================================================================
unsafe extern "system" fn report_crash(pointers: *const ExceptionPointers) -> i32 {
	const EXCEPTION_EXECUTE_HANDLER: i32 = 1;
	let exception_code = unsafe { *(*pointers).record };
	let _ = writeln!(std::io::stderr(), "컴파일러가 안에서 죽었다. (예외 {:#010x}) 짓던 글: {}", exception_code, COMPILING_LABEL.get());
	EXCEPTION_EXECUTE_HANDLER
}

//==============================================================================
/// D3DCompile 찾기.
//==============================================================================
fn load_compiler() -> CompileFunction {
	unsafe {
		let library = LoadLibraryA(c"d3dcompiler_47.dll".as_ptr());
		assert!(!library.is_null(), "d3dcompiler_47.dll 이 없다");
		let function = GetProcAddress(library, c"D3DCompile".as_ptr());
		assert!(!function.is_null(), "D3DCompile 이 없다");
		std::mem::transmute::<*mut c_void, CompileFunction>(function)
	}
}

//==============================================================================
/// 덩어리의 바이트를 꺼내고 놓기. (없으면 빈 것)
//==============================================================================
fn take_blob(blob: *mut Blob) -> Vec<u8> {
	if blob.is_null() {
		return Vec::new();
	}
	unsafe {
		let table = &*(*blob).table;
		let bytes = std::slice::from_raw_parts((table.get_buffer_pointer)(blob) as *const u8, (table.get_buffer_size)(blob)).to_vec();
		(table.release)(blob);
		bytes
	}
}

//==============================================================================
/// 글 하나 짓기. (지은 바이트, 짓지 못했으면 컴파일러의 말)
//==============================================================================
fn compile(compiler: CompileFunction, source: &[u8], profile: &str) -> Result<Vec<u8>, String> {
	let (entry_name, profile) = (CString::new(ShaderTarget::Hlsl.get_entry_name()).unwrap(), CString::new(profile).unwrap());
	let (mut code, mut error_text) = (std::ptr::null_mut(), std::ptr::null_mut());
	let result = unsafe { compiler(source.as_ptr() as *const c_void, source.len(), std::ptr::null(), std::ptr::null(), std::ptr::null(), entry_name.as_ptr(), profile.as_ptr(), 0, 0, &mut code, &mut error_text) };
	let (code, error_text) = (take_blob(code), take_blob(error_text));
	if result < 0 {
		return Err(format!("{:#x} {}", result, String::from_utf8_lossy(&error_text).trim_end_matches('\0')));
	}
	Ok(code)
}

//==============================================================================
/// 지은 셰이더의 드나드는 값. (이름과 번호 → 레지스터와 성분 마스크, chunk_name 은 ISGN 이나 OSGN)
//==============================================================================
fn read_signature(code: &[u8], chunk_name: &[u8; 4]) -> BTreeMap<(String, u32), (u32, u8)> {
	let read = |offset: usize| u32::from_le_bytes(code[offset..offset + 4].try_into().unwrap());
	assert_eq!(&code[..4], b"DXBC");
	// 머리는 표시 4, 검사 합 16, 판 4, 전체 크기 4, 덩어리 수 4 와 덩어리마다의 자리다.
	let chunk = (0..read(28) as usize).map(|index| read(32 + index * 4) as usize).find(|offset| &code[*offset..*offset + 4] == chunk_name).unwrap_or_else(|| panic!("{} 덩어리가 없다", String::from_utf8_lossy(chunk_name)));
	let data = chunk + 8;
	(0..read(data) as usize).map(|index| {
		let element = data + 8 + index * 24;
		let name_start = data + read(element) as usize;
		let name = code[name_start..].iter().take_while(|byte| **byte != 0).map(|byte| char::from(*byte)).collect::<String>();
		((name.to_uppercase(), read(element + 4)), (read(element + 16), code[element + 20]))
	}).collect()
}

//==============================================================================
/// 꾸러미의 HLSL 이 모두 지어지고 두 단계의 레지스터가 이어진다.
//==============================================================================
#[test]
#[ignore = "윈도우에서 VANILLA_SHADER_PACK 을 주고 손으로 돌린다"]
fn baked_hlsl_compiles() {
	let pack_path = std::env::var("VANILLA_SHADER_PACK").expect("VANILLA_SHADER_PACK=<HLSL 을 담은 꾸러미>");
	let pack = ShaderPack::open(Path::new(&pack_path)).expect("꾸러미");
	let compiler = load_compiler();
	let code_list: Vec<_> = pack.list_entries().iter().map(|entry| (entry.name.as_str(), pack.read_code(entry, ShaderTarget::Hlsl).expect("읽기").expect("HLSL"))).collect();
	assert!(!code_list.is_empty(), "빈 꾸러미다");
	// 같은 글은 한 번만 짓는다.
	let mut source_table: HashMap<(&str, &[u8]), usize> = HashMap::new();
	let mut source_list: Vec<(&str, &[u8])> = Vec::new();
	let mut label_list: Vec<&'static str> = Vec::new();
	for (name, code) in &code_list {
		for source in [("vs_5_1", code.vertex.as_slice()), ("ps_5_1", code.fragment.as_slice())] {
			source_table.entry(source).or_insert_with(|| {
				source_list.push(source);
				label_list.push(format!("{} {}", source.0, name).leak());
				source_list.len() - 1
			});
		}
	}
	unsafe { SetUnhandledExceptionFilter(Some(report_crash)) };
	let start_time = Instant::now();
	let next_index = AtomicUsize::new(0);
	let compiled_list: Mutex<Vec<Option<(Result<Vec<u8>, String>, f64)>>> = Mutex::new(source_list.iter().map(|_| None).collect());
	std::thread::scope(|scope| {
		for _ in 0..std::thread::available_parallelism().map_or(1, |count| count.get()) {
			scope.spawn(|| {
				while let Some((index, (profile, source))) = Some(next_index.fetch_add(1, Ordering::Relaxed)).and_then(|index| Some((index, source_list.get(index)?))) {
					COMPILING_LABEL.set(label_list[index]);
					let compile_time = Instant::now();
					let result = compile(compiler, source, profile);
					compiled_list.lock().unwrap()[index] = Some((result, compile_time.elapsed().as_secs_f64()));
				}
			});
		}
	});
	let compiled_list: Vec<(Result<Vec<u8>, String>, f64)> = compiled_list.into_inner().unwrap().into_iter().flatten().collect();
	let slowest = compiled_list.iter().map(|(_, seconds)| *seconds).fold(0.0, f64::max);
	eprintln!("짝 {} 개, 글 {} 개를 {:.1} 초에 지음. 하나에 가장 긴 것 {:.2} 초, 지은 것 {} 바이트", code_list.len(), source_list.len(), start_time.elapsed().as_secs_f64(), slowest, compiled_list.iter().map(|(result, _)| result.as_ref().map_or(0, Vec::len)).sum::<usize>());
	let mut failure_list = Vec::new();
	for (name, code) in &code_list {
		let get_result = |profile: &'static str, source: &[u8]| &compiled_list[source_table[&(profile, source)]].0;
		match (get_result("vs_5_1", &code.vertex), get_result("ps_5_1", &code.fragment)) {
			(Ok(vertex), Ok(fragment)) => {
				let output_table = read_signature(vertex, b"OSGN");
				for (semantic, (register, mask)) in read_signature(fragment, b"ISGN") {
					// 앞면인지는 정점이 내보내지 않고 하드웨어가 만든다.
					if semantic.0 == "SV_ISFRONTFACE" {
						continue;
					}
					let is_linked = output_table.get(&semantic).is_some_and(|(output_register, output_mask)| *output_register == register && output_mask & mask == mask);
					if !is_linked {
						failure_list.push(format!("{}: 조각의 {}{} (레지스터 {}) 이 정점과 이어지지 않는다. {:?}", name, semantic.0, semantic.1, register, output_table));
					}
				}
			}
			(vertex, fragment) => {
				failure_list.extend([vertex, fragment].into_iter().filter_map(|result| Some(format!("{}: {}", name, result.as_ref().err()?.lines().take(6).collect::<Vec<_>>().join("\n    ")))));
			}
		}
	}
	assert!(failure_list.is_empty(), "{} 곳이 틀리다.\n{}", failure_list.len(), failure_list.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}
