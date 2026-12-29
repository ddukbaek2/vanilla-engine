//==============================================================================
//! 지은 셰이더와 나중에 지을 수 있는 셰이더와 그린 파이프라인 적기. (구울 것을 모으는 길)
//! - 환경 변수 `VANILLA_SHADER_RECORD_PATH=<폴더>` 를 주고 게임을 돌리면, 엔진이 짓는 프로그램마다(ShaderProgram, ShaderWarmer, 게임의 셰이더까지) 두 글을 그 폴더에 쓴다.
//!   그 폴더를 tools/shaderbaker 에 주면 꾸러미가 된다. GlContext::create_device_program 한곳에서 부르므로 지은 것 가운데 빠지는 것은 게임이 GL 함수로 직접 지은 프로그램뿐이다.
//! - 그 실행에서 짓지 않았어도 나중에 지을 수 있는 엔진의 프로그램을 같은 꼴로 함께 적는다. 무엇이 적히나:
//!
//!   | 무엇이 가르나 | 적히나 |
//!   |---|---|
//!   | 창의 크기와 비, 렌더 배율, 화면의 멀티샘플, 기계의 한도 | 그 실행에 나오지 않아도 적힌다 |
//!   | 품질 설정(QualitySettings)의 단계와 항목 | 그 실행이 쓴 렌더러와 재질과 빛에서 나올 수 있는 것이 다 적힌다 |
//!   | 게임의 내용 (재질, 켠 효과, 빛의 꼴, 새 화면) | 그 실행에서 쓴 것만 적힌다. 게임의 화면을 골고루 지나가야 한다 |
//!
//!   적는 자리와 빠뜨리지 않게 하는 시험은 core/reachableprogram.rs 에 있다. 게임이 스스로 지은 셰이더(ShaderProgram, FullscreenPass)는 엔진이 언제 지을지 모르므로 쓴 것만 적힌다.
//!   품질의 툰 기능 덜기(ToonFeatureMask)는 네 단계의 값과 지금 값만 본다.
//! - 파일은 짝마다 셋이다: <이름>.vert, <이름>.frag, <이름>.label(지을 때의 이름). 이름은 두 글의 해시라 여러 번 돌려도 겹치지 않고, 이미 있는 것은 다시 쓰지 않는다.
//!   그 실행이 짓지 않고 함께 적기만 한 짝에는 빈 파일 <이름>.unbuilt 가 하나 더 있다. 꾸러미에는 실리지만 켤 때 미리 짓지 않는다. 뒤에 지으면 지워진다.
//! - 함께 적는 것이 필요 없으면 환경 변수 `VANILLA_SHADER_RECORD_UNBUILT=0` 으로 끈다. (창의 크기와 품질을 바꾸지 않는 게임이 꾸러미를 줄일 때)
//! - 그 프로그램으로 그린 파이프라인의 꼴마다 파일 하나를 더 쓴다: <이름>.<꼴의 해시>.pipeline. 앞단(drawcontext.rs)이 장치에 파이프라인을 고를 때 적으므로 끼운 장치로 돌 때만 적힌다.
//!   그래서 데스크탑에서 적기를 켜면 OpenGL 을 바로 부르지 않고 엔진의 OpenGL 장치를 끼워 돈다. (platform/desktop.rs, 그림은 바이트까지 같다)
//!   속성의 자리는 프로그램마다, OpenGL 이면 드라이버마다 다르므로 이름으로 적고, 굽는 도구가 되비추기 자료로 구운 자리로 바꾼다.
//!   파이프라인은 그 실행에서 그린 것만 적힌다. 나중에 지을 수 있다고 적은 셰이더의 파이프라인은 처음 그리는 순간에 짓는다.
//!   그 실행에서 몇 번째로 쓰였는지도 적는다. 게임이 켜질 때 먼저 쓰는 것부터 미리 짓게 하는 것이고, 이름에는 들지 않는다. (먼저 적은 것이 남는다)
//! - 폴더를 여러 번, 여러 기계에서 돌려 모아도 된다. 파일을 한 폴더에 합치거나 굽는 도구에 폴더를 여럿 준다.
//! - 환경 변수가 없으면 하는 일이 없다. (글을 해시하지도 않는다)
//==============================================================================
use super::pipeline::{read_pipeline, write_pipeline, ShaderPipeline};
use super::{read_sha256, write_hash_text, write_pair_file_name, write_whole_file, ByteReader, ByteWriter, ShaderReflection, SourceHash};
use crate::core::graphicsdevice::{GraphicsDevice, PipelineDescriptor, ProgramDescriptor, ProgramHandle, VertexAttribute, VertexBufferLayout};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 적은 파이프라인 파일의 표시. (끝의 수가 꼴의 판이다)
const PIPELINE_FILE_MARK: [u8; 8] = *b"VSPIPE\r\x01";

/// 그 실행이 짓지 않은 짝의 표시. (빈 파일 <이름>.unbuilt, 지으면 지운다)
pub const UNBUILT_EXTENSION: &str = "unbuilt";

/// 적을 폴더. (처음 지을 때 한 번 읽는다)
static RECORD_FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();

//==============================================================================
/// 적을 폴더. (적기를 켜지 않았으면 None)
//==============================================================================
#[inline]
fn find_record_folder() -> Option<&'static Path> {
	RECORD_FOLDER.get_or_init(|| std::env::var_os("VANILLA_SHADER_RECORD_PATH").filter(|path| !path.is_empty()).map(PathBuf::from)).as_deref()
}

//==============================================================================
/// 적기를 켰는지. (데스크탑이 장치를 고를 때와, 엔진이 나중에 지을 수 있는 것을 적을지 볼 때 묻는다, core/reachableprogram.rs)
//==============================================================================
#[inline]
pub(crate) fn is_recording() -> bool {
	find_record_folder().is_some()
}

//==============================================================================
/// 짓지 않은 것까지 적는지. (적기를 켰고 VANILLA_SHADER_RECORD_UNBUILT=0 이 아닐 때)
//==============================================================================
#[inline]
pub(crate) fn is_recording_reachable() -> bool {
	static IS_ENABLED: OnceLock<bool> = OnceLock::new();
	is_recording() && *IS_ENABLED.get_or_init(|| std::env::var("VANILLA_SHADER_RECORD_UNBUILT").map_or(true, |value| value != "0"))
}

//==============================================================================
/// 지을 프로그램 하나 적기. (적기를 켜지 않았으면 하는 일이 없다, 쓰지 못하면 표준 오류에 알리고 짓기는 그대로 간다)
///
/// # 인자
/// - `descriptor`: 지을 프로그램.
//==============================================================================
pub(crate) fn record_program(descriptor: &ProgramDescriptor) {
	#[cfg(test)]
	crate::core::reachableprogram::capture::note_built(descriptor.label, descriptor.vertex_source, descriptor.fragment_source);
	if let Some(record_folder) = find_record_folder() {
		if let Err(error_message) = write_program_sources(record_folder, descriptor.label, descriptor.vertex_source, descriptor.fragment_source) {
			eprintln!("[셰이더 적기] {}", error_message);
		}
	}
}

//==============================================================================
/// 짓지 않았지만 나중에 지을 수 있는 것 적기. (core/reachableprogram.rs 가 부른다)
///
/// # 인자
/// - `label`: 지을 때의 이름.
/// - `vertex_source`: 정점 셰이더의 글.
/// - `fragment_source`: 조각 셰이더의 글.
//==============================================================================
pub(crate) fn record_reachable_sources(label: &str, vertex_source: &str, fragment_source: &str) {
	if let Some(record_folder) = find_record_folder() {
		if let Err(error_message) = write_reachable_sources(record_folder, label, vertex_source, fragment_source) {
			eprintln!("[셰이더 적기] {}", error_message);
		}
	}
}

//==============================================================================
/// 짓지 않은 짝을 폴더에 쓰기. (글과 함께 <이름>.unbuilt 를 둔다, 이미 지어 적은 짝이면 그대로 둔다)
///
/// # 인자
/// - `folder`: 폴더. (없으면 짓는다)
/// - `label`: 지을 때의 이름.
/// - `vertex_source`: 정점 셰이더의 글.
/// - `fragment_source`: 조각 셰이더의 글.
///
/// # 돌려줌
/// 확장자 앞의 파일 이름. 쓰지 못했으면 까닭.
//==============================================================================
pub(super) fn write_reachable_sources(folder: &Path, label: &str, vertex_source: &str, fragment_source: &str) -> Result<String, String> {
	let file_name = write_pair_file_name(&read_sha256(vertex_source.as_bytes()), &read_sha256(fragment_source.as_bytes()));
	if !folder.join(format!("{}.frag", file_name)).exists() {
		std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
		// 글보다 먼저 쓴다. (도중에 끊겨도 지은 것으로 읽히지 않게)
		write_whole_file(&folder.join(format!("{}.{}", file_name, UNBUILT_EXTENSION)), b"")?;
		write_pair_files(folder, &file_name, label, vertex_source, fragment_source)?;
	}
	Ok(file_name)
}

//==============================================================================
/// 지은 짝의 두 글과 이름을 폴더에 쓰기. (이미 있으면 그대로 둔다, 짓지 않은 것으로 적혀 있었으면 그 표시를 지운다)
///
/// # 인자
/// - `folder`: 폴더. (없으면 짓는다)
/// - `label`: 지을 때의 이름.
/// - `vertex_source`: 정점 셰이더의 글.
/// - `fragment_source`: 조각 셰이더의 글.
///
/// # 돌려줌
/// 확장자 앞의 파일 이름. 쓰지 못했으면 까닭.
//==============================================================================
pub fn write_program_sources(folder: &Path, label: &str, vertex_source: &str, fragment_source: &str) -> Result<String, String> {
	let file_name = write_pair_file_name(&read_sha256(vertex_source.as_bytes()), &read_sha256(fragment_source.as_bytes()));
	std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
	write_pair_files(folder, &file_name, label, vertex_source, fragment_source)?;
	let mark_path = folder.join(format!("{}.{}", file_name, UNBUILT_EXTENSION));
	if mark_path.exists() {
		std::fs::remove_file(&mark_path).map_err(|error| format!("{} 을 지우지 못했다. ({})", mark_path.display(), error))?;
	}
	Ok(file_name)
}

//==============================================================================
/// 짝 하나의 파일 셋 쓰기. (있는 것은 다시 쓰지 않는다)
//==============================================================================
fn write_pair_files(folder: &Path, file_name: &str, label: &str, vertex_source: &str, fragment_source: &str) -> Result<(), String> {
	// 조각 글을 맨 뒤에 쓴다. (도구는 두 글이 다 있는 것만 본다)
	for (extension, text) in [("label", label), ("vert", vertex_source), ("frag", fragment_source)] {
		let path = folder.join(format!("{}.{}", file_name, extension));
		if !path.exists() {
			write_whole_file(&path, text.as_bytes())?;
		}
	}
	Ok(())
}

//==============================================================================
/// 적은 파이프라인 하나. (파일 하나의 내용)
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedPipeline {
	/// 정점과 조각 글의 해시.
	pub hashes: [SourceHash; 2],
	/// 적은 실행에서 몇 번째로 처음 쓰인 파이프라인인지. (0 부터)
	pub first_use: u32,
	/// 꼴. (속성의 location 은 적은 프로그램의 자리다, resolve 가 구운 자리로 바꾼다)
	pub pipeline: ShaderPipeline,
	/// 속성마다(pipeline.attributes 의 차례) 셰이더의 이름과, 그 이름의 첫 자리에서 몇째 자리인지. (행렬은 열마다 자리 하나를 쓴다, 셰이더가 읽지 않는 속성도 앞 이름의 몇째로 적힌다)
	pub attribute_names: Vec<(String, u32)>,
}

impl RecordedPipeline {
	//==============================================================================
	/// 파일의 바이트로.
	///
	/// # 돌려줌
	/// 바이트. 적을 수 없는 값이면 까닭.
	//==============================================================================
	pub fn write_bytes(&self) -> Result<Vec<u8>, String> {
		let mut writer = ByteWriter::default();
		writer.bytes.extend_from_slice(&PIPELINE_FILE_MARK);
		for hash in &self.hashes {
			writer.bytes.extend_from_slice(hash);
		}
		writer.write_u32(self.first_use);
		write_pipeline(&mut writer, &self.pipeline)?;
		// 이름의 수는 앞에 적은 속성의 수다.
		for (name, column) in &self.attribute_names {
			writer.write_text(name);
			writer.write_u32(*column);
		}
		Ok(writer.bytes)
	}

	//==============================================================================
	/// 파일의 바이트에서 읽기.
	///
	/// # 인자
	/// - `bytes`: 파일의 내용.
	///
	/// # 돌려줌
	/// 적은 것. 이 엔진이 적은 파일이 아니거나 깨졌으면 까닭.
	//==============================================================================
	pub fn read_bytes(bytes: &[u8]) -> Result<RecordedPipeline, String> {
		let bytes = bytes.strip_prefix(&PIPELINE_FILE_MARK).ok_or_else(|| String::from("이 엔진이 적은 파이프라인이 아니다. (파일의 표시가 다르다, 지우고 다시 적는다)"))?;
		let mut reader = ByteReader::new(bytes);
		let hashes = [reader.read_hash()?, reader.read_hash()?];
		let first_use = reader.read_u32()?;
		let pipeline = read_pipeline(&mut reader)?;
		let mut attribute_names = Vec::new();
		for _ in &pipeline.attributes {
			attribute_names.push((reader.read_text()?, reader.read_u32()?));
		}
		reader.finish()?;
		Ok(RecordedPipeline { hashes, first_use, pipeline, attribute_names })
	}

	//==============================================================================
	/// 되비추기 자료로 속성의 자리를 구운 자리로 바꾸기. (셰이더가 읽지 않는 속성은 빠진다)
	///
	/// # 인자
	/// - `reflection`: 그 짝의 되비추기 자료.
	///
	/// # 돌려줌
	/// 꾸러미에 실을 꼴.
	//==============================================================================
	pub fn resolve(&self, reflection: &ShaderReflection) -> ShaderPipeline {
		let mut attributes: Vec<VertexAttribute> = self.pipeline.attributes.iter().zip(&self.attribute_names).filter_map(|(attribute, (name, column))| {
			let shader_attribute = reflection.attributes.iter().find(|shader_attribute| shader_attribute.name == *name && *column < u32::from(shader_attribute.value_type.column_count))?;
			Some(VertexAttribute { location: shader_attribute.location + column, ..*attribute })
		}).collect();
		attributes.sort_by_key(|attribute| attribute.location);
		ShaderPipeline { attributes, ..self.pipeline.clone() }
	}
}

/// 적는 중인 프로그램 하나.
struct RecordedProgram {
	hashes: [SourceHash; 2],
	vertex_source: String,
	/// 지을 때 준 속성의 자리.
	chosen_location_list: Vec<(String, u32)>,
	/// 속성의 이름과 첫 자리. (자리의 차례, 처음 그릴 때 장치에 묻는다. 맡긴 프로그램은 지을 때 물을 수 없다)
	location_list: Option<Vec<(String, u32)>>,
}

//==============================================================================
/// 그린 파이프라인을 적는 것. (앞단이 하나를 든다, 적기를 켰을 때만)
//==============================================================================
pub(crate) struct PipelineRecorder {
	folder: PathBuf,
	program_table: HashMap<ProgramHandle, RecordedProgram>,
	/// 이미 적은 것. (화면에 그리는지까지)
	known_set: HashSet<(PipelineDescriptor, bool)>,
	/// 여태 적은 수.
	use_count: u32,
}

impl PipelineRecorder {
	//==============================================================================
	/// 환경 변수를 따라 짓기. (적기를 켜지 않았으면 None)
	//==============================================================================
	pub(crate) fn find() -> Option<PipelineRecorder> {
		find_record_folder().map(PipelineRecorder::new)
	}

	//==============================================================================
	/// 폴더를 골라 짓기.
	//==============================================================================
	pub(crate) fn new(folder: &Path) -> PipelineRecorder {
		PipelineRecorder { folder: folder.to_path_buf(), program_table: HashMap::new(), known_set: HashSet::new(), use_count: 0 }
	}

	//==============================================================================
	/// 지은 프로그램 기억하기.
	//==============================================================================
	pub(crate) fn note_program(&mut self, program: ProgramHandle, descriptor: &ProgramDescriptor) {
		self.forget_program(program);
		self.program_table.insert(program, RecordedProgram {
			hashes: [read_sha256(descriptor.vertex_source.as_bytes()), read_sha256(descriptor.fragment_source.as_bytes())],
			vertex_source: String::from(descriptor.vertex_source),
			chosen_location_list: descriptor.attribute_locations.iter().map(|(name, location)| (String::from(*name), *location)).collect(),
			location_list: None,
		});
	}

	//==============================================================================
	/// 지운 프로그램 잊기. (같은 번호를 다음 프로그램이 다시 쓸 수 있다)
	//==============================================================================
	pub(crate) fn forget_program(&mut self, program: ProgramHandle) {
		if self.program_table.remove(&program).is_some() {
			self.known_set.retain(|(pipeline, _)| pipeline.program != program);
		}
	}

	//==============================================================================
	/// 지은 프로그램을 모두 잊기. (장치를 바꿨을 때, 이미 적은 파일은 그대로다)
	//==============================================================================
	pub(crate) fn forget_all(&mut self) {
		self.program_table.clear();
		self.known_set.clear();
	}

	//==============================================================================
	/// 고른 파이프라인 적기. (이미 적은 것이면 하는 일이 없다, 쓰지 못하면 표준 오류에 알리고 그리기는 그대로 간다)
	///
	/// # 인자
	/// - `device`: 장치. (속성의 자리를 묻는다)
	/// - `descriptor`: 고른 파이프라인.
	/// - `is_screen`: 화면에 그리는지.
	/// - `attribute_list`: 정점 묶음의 속성.
	/// - `layout_list`: 정점 묶음의 칸마다의 걸음.
	//==============================================================================
	pub(crate) fn note_pipeline(&mut self, device: &dyn GraphicsDevice, descriptor: &PipelineDescriptor, is_screen: bool, attribute_list: &[VertexAttribute], layout_list: &[VertexBufferLayout]) {
		let Some(program) = self.program_table.get_mut(&descriptor.program) else {
			return;
		};
		if !self.known_set.insert((*descriptor, is_screen)) {
			return;
		}
		let location_list: &[(String, u32)] = program.location_list.get_or_insert_with(|| list_attribute_locations(device, descriptor.program, &program.vertex_source, &program.chosen_location_list));
		let (attributes, attribute_names) = attribute_list.iter().filter_map(|attribute| {
			let (name, location) = location_list.iter().rev().find(|(_, location)| *location <= attribute.location)?;
			Some((*attribute, (name.clone(), attribute.location - location)))
		}).unzip();
		let recorded = RecordedPipeline { hashes: program.hashes, first_use: self.use_count, pipeline: ShaderPipeline { attributes, layouts: layout_list.to_vec(), state: descriptor.state, target: descriptor.target, is_screen }, attribute_names };
		self.use_count += 1;
		if let Err(error_message) = write_recorded_pipeline(&self.folder, &recorded) {
			eprintln!("[셰이더 적기] {}", error_message);
		}
	}
}

//==============================================================================
/// 프로그램의 속성 이름과 첫 자리. (자리의 차례)
/// - 이름을 늘어놓는 물음은 장치에 없어, 정점 글에 나오는 이름마다 자리를 묻는다. 속성이 아닌 이름이면 답이 없다. (적을 때 프로그램마다 한 번이다)
/// - 지을 때 자리를 준 이름은 컴파일러가 뺀 것이라도 넣는다. 다른 컴파일러는 빼지 않을 수 있다.
//==============================================================================
fn list_attribute_locations(device: &dyn GraphicsDevice, program: ProgramHandle, vertex_source: &str, chosen_location_list: &[(String, u32)]) -> Vec<(String, u32)> {
	let name_set: BTreeSet<&str> = vertex_source.split(|character: char| !character.is_ascii_alphanumeric() && character != '_').filter(|name| !name.is_empty() && !name.starts_with(|character: char| character.is_ascii_digit()) && !name.starts_with("gl_")).collect();
	let mut location_list: Vec<(String, u32)> = name_set.into_iter().filter_map(|name| Some((String::from(name), device.find_attribute(program, name)?))).collect();
	for (name, location) in chosen_location_list {
		if location_list.iter().all(|(known_name, known_location)| known_name != name && known_location != location) {
			location_list.push((name.clone(), *location));
		}
	}
	location_list.sort_by_key(|(_, location)| *location);
	location_list
}

//==============================================================================
/// 적은 파이프라인을 폴더에 쓰기. (이름은 쓰인 차례를 뺀 내용의 해시라, 같은 것은 한 번만 쓴다)
///
/// # 인자
/// - `folder`: 폴더. (없으면 짓는다)
/// - `recorded`: 적은 것.
///
/// # 돌려줌
/// 파일 이름. 쓰지 못했으면 까닭.
//==============================================================================
pub fn write_recorded_pipeline(folder: &Path, recorded: &RecordedPipeline) -> Result<String, String> {
	let bytes = recorded.write_bytes()?;
	let content_hash = read_sha256(&RecordedPipeline { first_use: 0, ..recorded.clone() }.write_bytes()?);
	let file_name = format!("{}.{}.pipeline", write_pair_file_name(&recorded.hashes[0], &recorded.hashes[1]), &write_hash_text(&content_hash)[..16]);
	std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
	let path = folder.join(&file_name);
	if !path.exists() {
		write_whole_file(&path, &bytes)?;
	}
	Ok(file_name)
}
