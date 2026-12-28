//==============================================================================
//! 프로그램과 속성과 짓는 차례의 시험. (그래픽 API 없이, 흉내 낸 백엔드로)
//==============================================================================
use crate::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use vanilla::graphicsdevice::shaderpack::*;
use vanilla::graphicsdevice::*;

/// 짓는 것이 숫자뿐인 백엔드. (꼴은 판의 표본 수, 0 이면 짓기 전에, 3 이면 짓다가 틀린다)
#[derive(Default)]
struct CountingBackend {
	/// 지은 파이프라인의 수.
	build_count: Arc<AtomicUsize>,
}

impl BuildPlatform for CountingBackend {
	const DEVICE_NAME: &'static str = "시험";
	const THREAD_NAME: &'static str = "vanilla-engine-test";
	const BUILD_LOG_VARIABLE: &'static str = "VANILLA_TEST_BUILD_LOG";
}

impl ShaderBackend for CountingBackend {
	type Code = usize;
	type Shape = u8;
	type Pipeline = u8;
	type UniformSlice = Vec<u8>;

	fn build_code(&self, _label: &str, pair: &mut ShaderPackPair) -> BuildResult<usize> {
		Ok(pair.code_list.len())
	}

	fn describe_packed_pipeline(&self, _shader: &BuiltShader<Self>, pipeline: &ShaderPipeline, _screen_target: &TargetSignature) -> Option<u8> {
		Some(pipeline.target.sample_count)
	}

	fn plan_pipeline(&self, label: &str, _shader: &BuiltShader<Self>, shape: &u8) -> BuildResult<BuildJob<u8>> {
		let (label, shape, build_count) = (String::from(label), *shape, self.build_count.clone());
		if shape == 0 {
			return Err(format!("{}: 뿌리가 없다", label));
		}
		Ok(Box::new(move || {
			build_count.fetch_add(1, Ordering::Relaxed);
			if shape == 3 { Err(format!("{}: 표본 셋", label)) } else { Ok(shape) }
		}))
	}
}

//==============================================================================
/// 실수 벡터나 행렬의 타입.
//==============================================================================
fn create_type(column_count: u8, row_count: u8) -> ShaderValueType {
	ShaderValueType { component: ShaderComponent::Float, column_count, row_count }
}

//==============================================================================
/// 속성 하나.
//==============================================================================
fn create_attribute(name: &str, column_count: u8, location: u32, source_location: Option<u32>) -> ShaderAttribute {
	ShaderAttribute { name: String::from(name), value_type: create_type(column_count, 4), location, source_location }
}

//==============================================================================
/// 되비추기 자료. (정점만 읽는 행렬, 두 단계가 읽는 색의 배열, 샘플러의 배열, 블록 하나)
//==============================================================================
fn create_reflection() -> ShaderReflection {
	let create_place = |byte_offset: u32, array_stride: u32, matrix_stride: u32| Some(ShaderUniformPlace { byte_offset, array_stride, matrix_stride });
	ShaderReflection {
		loose_blocks: [Some(ShaderLooseBlock { byte_count: 80, binding: 2 }), Some(ShaderLooseBlock { byte_count: 32, binding: 1 })],
		uniforms: vec![
			ShaderUniform { name: String::from("transform"), value_type: create_type(3, 3), count: 1, is_array: false, places: [create_place(0, 0, 16), None] },
			ShaderUniform { name: String::from("tints"), value_type: create_type(1, 4), count: 2, is_array: true, places: [create_place(48, 16, 0), create_place(0, 16, 0)] },
		],
		blocks: vec![ShaderUniformBlock { name: String::from("Lights"), byte_count: 64, bindings: [None, Some(3)] }],
		samplers: vec![ShaderSampler { name: String::from("maps"), shape: TextureShape::Flat, component: ShaderComponent::Float, is_compare: false, count: 2, is_array: true, slots: [None, Some(4)] }],
		attributes: vec![create_attribute("position", 1, 0, None), create_attribute("instance", 4, 1, Some(4)), create_attribute("color", 1, 5, None)],
		..ShaderReflection::default()
	}
}

//==============================================================================
/// 다 지은 프로그램의 기억.
//==============================================================================
fn create_program(attribute_locations: &[(&str, u32)]) -> ProgramRecord<CountingBackend> {
	let shader = BuiltShader::new([[0; 32], [1; 32]], create_reflection(), 0);
	let descriptor = ProgramDescriptor { label: "시험", vertex_source: "", fragment_source: "", attribute_locations, uniform_blocks: &[("Lights", 7), ("없는 것", 1)], is_deferred: false };
	let mut record = ProgramRecord::new(&descriptor, BuildSlot::new_done(shader));
	assert!(record.find_ready().is_none() && record.is_built());
	record.finish().expect("짓기");
	record
}

//==============================================================================
/// 유니폼은 std140 의 자리에 놓이고, 값이 달라진 블록만 다시 올린다. 차례가 바뀌면 값이 그대로여도 다시 올린다.
//==============================================================================
#[test]
fn only_changed_blocks_are_uploaded() {
	let mut record = create_program(&[]);
	let program = record.find_ready_mut().expect("프로그램");
	assert_eq!((program.block_list[0].block_binding, program.block_list[0].bindings), (7, [None, Some(3)]));
	// 단계마다 올렸으면 참.
	let upload = |program: &mut Program<CountingBackend>, serial: u64| [0, 1].map(|stage| {
		let mut is_uploaded = false;
		let block = program.loose_block_list[stage].as_mut().expect("블록");
		block.find_slice(serial, |bytes| {
			is_uploaded = true;
			bytes.to_vec()
		});
		is_uploaded
	});
	assert_eq!([upload(program, 1), upload(program, 1), upload(program, 2)], [[true; 2], [false; 2], [true; 2]]);
	// 지난 차례의 자리만 놓는다.
	program.release_uploads(2);
	assert_eq!(upload(program, 2), [false; 2]);
	program.release_uploads(3);
	assert_eq!(upload(program, 2), [true; 2]);
	let (transform, tints) = (program.find_uniform("transform").expect("행렬"), program.find_uniform("tints[1]").expect("색"));
	let matrix = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
	assert!(!program.write_uniform(transform, UniformValue::Matrix3(&matrix)));
	assert_eq!([upload(program, 2), upload(program, 2)], [[true, false], [false; 2]]);
	program.write_uniform(transform, UniformValue::Matrix3(&matrix));
	assert_eq!(upload(program, 2), [false; 2], "같은 값을 다시 썼다");
	// 둘째 원소부터 넷을 써도 배열의 끝까지만 쓴다.
	program.write_uniform(tints, UniformValue::Float(4, &[0.5; 16]));
	assert_eq!(upload(program, 2), [true; 2]);
	let read_floats = |program: &Program<CountingBackend>, stage: usize| -> Vec<f32> { program.loose_block_list[stage].as_ref().expect("블록").get_bytes().chunks_exact(4).map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect() };
	assert_eq!(read_floats(program, 0), [1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0, 7.0, 8.0, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5]);
	assert_eq!(read_floats(program, 1), [0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5]);
	// 타입이 맞지 않는 값은 GL 처럼 쓰지 않는다.
	let before = [read_floats(program, 0), read_floats(program, 1)];
	for value in [UniformValue::Matrix4(&[9.0; 16]), UniformValue::Float(3, &[9.0; 3]), UniformValue::Int(1, &[9])] {
		program.write_uniform(transform, value);
	}
	for value in [UniformValue::Float(3, &[9.0; 3]), UniformValue::Int(4, &[9; 4]), UniformValue::Uint(4, &[9; 4])] {
		program.write_uniform(tints, value);
	}
	assert_eq!([read_floats(program, 0), read_floats(program, 1)], before);
}

//==============================================================================
/// 샘플러의 배열은 원소마다 유닛이 있고, 유닛이 바뀐 때만 알린다.
//==============================================================================
#[test]
fn sampler_units_report_changes() {
	let mut record = create_program(&[]);
	let program = record.find_ready_mut().expect("프로그램");
	assert_eq!(program.sampler_list.iter().map(|sampler| sampler.slots[FRAGMENT_STAGE]).collect::<Vec<_>>(), [Some(4), Some(5)]);
	let second = program.find_uniform("maps[1]").expect("샘플러");
	assert_eq!([3, 3, 0].map(|unit| program.write_uniform(second, UniformValue::Int(1, &[unit]))), [true, false, true]);
	assert!(program.find_uniform("maps[2]").is_none() && program.find_uniform("없는 것").is_none());
}

//==============================================================================
/// 속성의 자리: 글에 적힌 것, 지을 때 준 것, 나머지는 구운 자리이고 남이 쓰면 빈 자리다. 묶음에 없는 것은 고정 값에서 읽고, 걸음 0 은 빈틈없이 이어진 것이다.
//==============================================================================
#[test]
fn attributes_find_their_places() {
	let record = create_program(&[("position", 5)]);
	let program = record.find_ready().expect("프로그램");
	// 행렬이 4 ~ 7 을, position 이 5 를 쓴다. color 의 구운 자리 5 는 찼으므로 0 으로 간다.
	assert_eq!(["position", "instance", "color", "없는 것"].map(|name| program.find_attribute(name)), [Some(5), Some(4), Some(0), None]);
	let columns: Vec<_> = program.attribute_list.iter().filter_map(|attribute| attribute.matrix_place.map(|place| (attribute.location, attribute.baked_location, place))).collect();
	assert_eq!(columns, [(4, 1, (1, 0)), (5, 2, (1, 1)), (6, 3, (1, 2)), (7, 4, (1, 3))]);
	let source_list = [VertexAttribute { location: 0, buffer_slot: 1, format: VertexFormat::Float2, offset: 0 }, VertexAttribute { location: 4, buffer_slot: 0, format: VertexFormat::Float4, offset: 16 }];
	let layout_list = [VertexBufferLayout { stride: 64, is_per_instance: true }, VertexBufferLayout { stride: 0, is_per_instance: false }, VertexBufferLayout { stride: 0, is_per_instance: false }];
	let result = match_attributes(&program.attribute_list, &source_list, &layout_list);
	assert_eq!((result.stride_list, result.has_constant_attribute), (vec![64, 8, 0], true));
	assert_eq!(result.attribute_list.iter().filter_map(|(binding, attribute)| attribute.map(|attribute| (binding.baked_location, attribute.buffer_slot))).collect::<Vec<_>>(), [(1, 0), (5, 1)]);
	// 꾸러미에 적힌 것은 구운 자리로 찾는다.
	let baked_list = list_baked_attributes(program.get_reflection());
	assert!(baked_list.iter().all(|binding| binding.location == binding.baked_location));
	assert_eq!(baked_list.len(), program.attribute_list.len());
}

//==============================================================================
/// 묶음의 꼴은 속성을 준 차례와 상관없이 번호 하나이고, 칸을 더하면 같은 자리의 속성은 새것이 이긴다.
//==============================================================================
#[test]
fn vertex_layouts_share_numbers() {
	let buffers = [1, 2].map(|index| (BufferHandle::from_index(std::num::NonZeroU32::new(index).expect("번호")), 0));
	let attributes = [0, 1].map(|location| VertexAttribute { location, buffer_slot: 0, format: VertexFormat::Float4, offset: location * 16 });
	let layouts = [VertexBufferLayout { stride: 32, is_per_instance: false }];
	let mut table = VertexLayoutTable::default();
	let descriptor = VertexInputDescriptor { layouts: &layouts, attributes: &attributes, buffers: &buffers[..1], index: None };
	let mut record = table.create_record(&descriptor);
	let reversed = [attributes[1], attributes[0]];
	assert_eq!(table.create_record(&VertexInputDescriptor { attributes: &reversed, ..descriptor }).layout_number, record.layout_number);
	table.extend_record(&mut record, &VertexInputDescriptor { attributes: &attributes[1..], buffers: &buffers[1..], ..descriptor });
	let layout = table.get(record.layout_number).expect("꼴");
	assert_eq!((record.layout_number, record.buffer_list.len(), layout.attribute_list.iter().map(|attribute| attribute.buffer_slot).collect::<Vec<_>>()), (2, 2, vec![0, 1]));
	assert!(table.get(0).is_none() && table.get(3).is_none());
	assert!(check_vertex_input_descriptor(&VertexInputDescriptor { buffers: &buffers, ..descriptor }).is_err());
	assert!(check_vertex_input_descriptor(&VertexInputDescriptor { attributes: &[attributes[0]; 2], ..descriptor }).is_err());
}

//==============================================================================
/// 같은 꼴은 한 번만 짓고, 틀린 까닭은 고를 때 준다. 꾸러미에 없는 프로그램은 바로 짓든 맡기든 까닭을 준다.
//==============================================================================
#[test]
fn pipelines_are_built_once() {
	let backend = CountingBackend::default();
	let build_count = backend.build_count.clone();
	let library = ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, std::env::temp_dir());
	let builder = ShaderBuilder::new(backend, library, TargetSignature::EMPTY);
	let shader = BuiltShader::new([[0; 32], [1; 32]], create_reflection(), 0);
	builder.prepare_pipeline("미리", &shader, 1);
	let slot = builder.open_pipeline("그리기", &shader, 1).expect("자리");
	assert_eq!((slot.wait(), build_count.load(Ordering::Relaxed)), (Ok(1), 1));
	assert_eq!(builder.open_pipeline("그리기", &shader, 3).expect("자리").wait(), Err(String::from("그리기: 표본 셋")));
	assert_eq!(builder.open_pipeline("그리기", &shader, 0).err(), Some(String::from("그리기: 뿌리가 없다")));
	builder.wait_for_builds();
	assert_eq!((builder.read_pipeline_count(), build_count.load(Ordering::Relaxed)), (2, 2));
	let descriptor = ProgramDescriptor { label: "없는 셰이더", vertex_source: "a", fragment_source: "b", attribute_locations: &[], uniform_blocks: &[], is_deferred: false };
	assert!(builder.open_program(&descriptor).is_err_and(|error| error.contains("없는 셰이더")));
	let mut record = builder.open_program(&ProgramDescriptor { is_deferred: true, ..descriptor }).expect("맡기기");
	assert!(record.finish().is_err_and(|error| error.contains("없는 셰이더")));
}

//==============================================================================
/// 셰이더와 판에 없는 것은 고정 상태에서 지워진다.
//==============================================================================
#[test]
fn meaningless_state_is_dropped() {
	let mut state = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: u8::MAX, cull: None, is_front_counter_clockwise: true, depth: Some((vanilla::graphics3d::stencilstate::CompareFunction::Less, true)), stencil: None, depth_bias: None, is_alpha_to_coverage: true };
	let mut reflection = create_reflection();
	reflection.outputs = [(0, 1), (2, 2)].map(|(location, count)| ShaderOutput { name: String::from("색"), value_type: create_type(1, 4), location, count }).to_vec();
	let reduced = reduce_state(&state, &reflection, &TargetSignature::EMPTY);
	assert_eq!((reduced.color_attachment_mask, reduced.depth, reduced.is_alpha_to_coverage), (0b1101, None, false));
	let target = TargetSignature { depth_stencil: Some(TextureFormat::Depth24), sample_count: 4, ..TargetSignature::EMPTY };
	state.color_attachment_mask = 0b1101;
	assert_eq!(reduce_state(&state, &reflection, &target), state);
}
