//==============================================================================
//! 툰 렌더러. (vanilla.js graphics3d/toon/toonrenderer.js 의 ToonRenderer)
//! - MeshBuilder 의 배열이나 read_glb_arrays 로 읽은 모형을 한 색 재질과 바깥선으로 그린다.
//! - 빛: ToonLightSet 하나를 기본으로 든다. 해(방향과 색, 그림자), 하늘색과 땅색의 바탕빛, 채움 빛, 점광과 스포트라이트(TOON_MAXIMUM_POINT_LIGHTS 까지), 림 빛, 하이라이트, 빛 꼴(÷π).
//!   셀 셰이딩은 그늘 램프다. (유니티 툰 셰이더의 바탕, 1 차 그늘, 2 차 그늘과 Step, Feather, 그림자는 그늘 색으로 들어간다, 경계는 fwidth 로 계단 없이, 램프 텍스처도 된다)
//!   해는 램프 색을 통째로, 채움 빛과 점광과 스포트라이트는 램프의 밝기 단계를 받는다. 하이라이트와 림은 단단한 툰 꼴에서 부드러운 꼴까지. 셈은 toonlightset.rs 머리말에 있다.
//!   set_light, set_sun_direction, set_fill_light, set_shade, set_shade_ramp, clear_shade_ramp, set_band_count, set_band_ramp, set_ramp_texture, set_rim_light, set_specular, set_point_lights,
//!   set_point_light_limit, set_light_model 은 기본 묶음을 고친다. 그리기마다 ToonDrawOptions 의 light_set 으로 다른 묶음(create_light_set)을 줄 수 있다.
//! - 노멀: 모형 행렬과 본 행렬의 왼쪽 위 3x3 의 역행렬의 전치로 옮긴다. (늘이고 줄인 모형도 빛이 맞다, 정점 조각이 고친 행렬도 같다)
//! - 재질: 꼭짓점의 색(sRGB), 빛남(바탕색에 곱해 더함), 빛을 받지 않음. 꼭짓점 UV(arrays.uv_data, 2 씩)가 있으면 텍스처를 읽는다.
//! - 그리기 꼴(ToonDrawOptions, 기본값이면 지금까지와 같은 화면):
//!   tint_color [r, g, b, a] sRGB 와 alpha. tint_amount 를 주면(0 ~ 1) 틴트를 곱하지 않고 sRGB 로 섞는다. (맞은 번쩍임, 고장 빨강)
//!   glow_scale 꼭짓점 빛남의 배(기본 1), color_scale 마지막 선형 색의 배(기본 1, 거울에 비친 모습을 어둡게), emissive_color [r, g, b] sRGB 와 emissive_intensity(선형 배, 기본 1, 색 기본 검정).
//!   base_color_texture(바탕색에 곱함, 알파는 불투명도에), emissive_texture(빛남 색에 곱함), uv_transform [u 옮김, v 옮김, u 배, v 배] (KHR_texture_transform 의 offset, scale).
//!   decal_texture 는 바탕색 위에 알파로 덮는다(색 = 텍스처 x decal_color). decal_emission 만큼 그 색으로 빛난다. decal_uv_transform 은 묶음 그림의 한 칸을 고를 때.
//!   alpha_cutoff 는 불투명도가 그보다 작은 화소를 버린다. (0 이면 끔, glTF MASK)
//!   blend_mode: ToonBlendMode::Alpha(기본, 곧은 알파), Premultiplied(미리 곱한 알파), Additive(더하기). Alpha 가 아니면 비치는 것으로 그린다.
//!   soft_edge 는 pow(|dot(N, V)|, soft_edge) 를 불투명도에 곱해 가장자리를 엷게 한다. (0 이면 끔, 프레넬 꼴)
//!   is_mirrored 는 감기를 뒤집어 그린다. None 이면 모형 행렬의 행렬식이 음수일 때 스스로 뒤집는다. 보기 행렬이 거울에 비쳤으면 그것도 더해 뒤집는다.
//!   index_start, index_count 는 몸의 꼭짓점 번호 가운데 그 자리만 그린다. (0 이면 끝까지, GLB 재질 범위, 숨긴 부분) outline_index_start, outline_index_count 는 바깥선 껍데기.
//!   material(ToonMaterial), textures([(유니폼 이름, 텍스처)]), on_before_draw(program, gl, ToonProgramKind) 는 확장 자리다. (toonmaterial.rs 머리말)
//!   light_set(ToonLightSet) 은 그 그리기의 빛 묶음이다. group, is_depth_prepassed 는 ToonDrawQueue 만 읽는다.
//!   receives_shadow (기본 true) 가 false 면 해의 그림자를 보지 않는다. shade_offset 은 빛을 받는 몫에 더해 그늘 경계를 옮긴다. (길티기어 Xrd 의 꼭짓점 색 문턱, 유니티 툰 셰이더의 Shading Grade Map 꼴)
//!   specular_scale, rim_scale (기본 1) 은 그 그리기의 하이라이트와 림 배다. (0 이면 없음, 재질마다의 세기)
//!   normal_texture 는 접선 공간 노멀 맵이다. (RGB = 노멀 x 0.5 + 0.5, 접선 틀은 화면 미분으로 셈하니 모형에 접선 어트리뷰트가 없어도 된다) normal_texture 는 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다. normal_scale (기본 1) 은 맵 노멀의 xy 배다. (0 이면 모형 노멀 그대로, glTF normalTexture.scale 과 같은 셈)
//!   box_projection_scale (기본 0 이면 끔) 를 주면 바탕색과 노멀 맵을 모형 좌표의 상자 투영(면 노멀이 가장 큰 축의 나머지 두 좌표 x 값)으로 읽는다. UV 없는 모형용. (유니티 Triplanar, 언리얼 WorldAlignedTexture)
//!   minimum_brightness (기본 0) 는 빛을 받는 몸 색의 밝기 바닥이다. 확산 몫을 바탕색 x 그 값 아래로 내리지 않아 그늘이 새까맣게 가라앉지 않는다. (lilToon 의 明るさの下限, 유니티 툰 셰이더의 최소 밝기와 같은 뜻) 하이라이트, 림, 빛남은 그 위에 그대로 더한다. 0 이면 화면이 그대로다.
//!   mask_texture 는 텍셀마다 R 을 하이라이트, G 를 림, B 를 매트캡 세기에 곱하는 마스크다. (유니티 툰 셰이더의 High Color Mask, Rim Light Mask, MatCap Mask 를 한 장에 묶음, A 는 뒤 판을 위해 비워 둔다) mask_texture 는 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다.
//!   UV 는 노멀 맵과 같다. (uv_transform 을 건 UV, 상자 투영이면 상자 UV) 마스크를 주지 않은 그리기는 기능 비트로 샘플러와 셈이 프로그램에서 빠져 화면과 비용이 그대로다.
//!   shade_color_texture 는 그늘 색 텍스처다. (sRGB 색 자료, UV 는 노멀 맵과 같다) shade_color_blend (ToonShadeColorBlend::Multiply 기본이면 바탕색 x 텍셀, Replace 면 텍셀) 로 그늘 쪽 바탕색을 정하고 해를 받는 몫으로 바탕색과 섞는다.
//!   해를 다 받는 밝은 면은 바탕색 그대로다. (유니티 툰 셰이더의 1st Shade Map, 길티기어 Xrd 의 틴트 텍스처, lilToon 의 그늘 색 텍스처) 그 뒤 빛 셈은 그대로라 그늘 단 색이 다시 곱해진다.
//!   Replace 로 유니티 툰 셰이더처럼 그림 색을 그대로 보이려면 그늘 램프의 그늘 단 색을 밝게 둔다. (set_shade 의 색, set_shade_ramp)
//!   face_shadow_texture 는 얼굴 그림자 맵이다. (R 이 문턱, 빛이 face_right 쪽에서 올 때를 그린 것, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로, 거리장처럼 매끈하게 그린 것을 권함)
//!   얼굴은 노멀로 해 그늘을 셈하지 않고, 해 방향을 머리의 수평면에 내려 앞에서 얼마나 돌았는지(앞 0, 옆 0.5, 뒤 1)를 문턱과 견줘 문턱이 크면 빛, 작으면 그늘로 손그림 모양대로 낸다.
//!   해가 왼쪽이면 u 를 1 - u 로 뒤집어 읽으니 얼굴 UV 는 u = 0.5 를 두고 좌우 대칭이어야 한다. (하이파이 러시, 명조의 얼굴 그림자, 언리얼 툰의 거리장 램프 오프셋)
//!   face_forward [x, y, z] (월드, 기본 [0, 0, 1]) 는 머리 앞, face_right [x, y, z] (월드, 기본 [1, 0, 0]) 는 얼굴 UV 의 u 가 커지는 쪽이다. face_shadow_softness (기본 0.02) 는 문턱 경계의 부드러움이다.
//!   해의 램프 자리와 받는 몫만 바뀌고 채움빛, 점광, 그림자 맵은 그대로다. 뼈대 캐릭터는 모형 행렬이 아니라 머리 뼈가 도니 게임이 머리 뼈의 앞과 오른쪽(월드)을 그리기마다 준다.
//!   hair_highlight_strength, hair_highlight_secondary_strength (기본 0 이면 끔) 를 주면 머리카락 이방성 하이라이트 두 겹을 더한다. (Kajiya-Kay 셈에 Scheuermann 의 접선 옮기기, 붕괴3rd 의 두 겹, 문턱 0.5 의 툰 띠)
//!   접선은 노멀 맵과 같은 화면 미분 틀에서 머리카락 결을 따라 UV 의 v 쪽(hair_tangent_axis ToonHairTangentAxis::V, 기본, 원본 "v")이나 u 쪽(ToonHairTangentAxis::U, 원본 "u")이다. (모형에 접선 어트리뷰트가 없어도 된다, UV 는 노멀 맵과 같다)
//!   첫째 겹은 hair_highlight_color [r, g, b] sRGB (기본 흰색), hair_highlight_exponent (기본 80), hair_highlight_shift (기본 0.1, 접선을 노멀 쪽으로 옮겨 띠를 결을 따라 옮김)이다.
//!   둘째 겹은 hair_highlight_secondary_color (기본 [1, 0.9, 0.8]), hair_highlight_secondary_exponent (기본 20), hair_highlight_secondary_shift (기본 -0.1)이다. hair_highlight_feather (기본 0.1) 는 띠 경계의 부드러움이다.
//!   hair_shift_texture 는 R 을 텍셀마다 두 겹의 이동에 더하는 잡음이다. (0 ~ 1 을 -0.5 ~ 0.5 로, is_color_data false) 해의 받는 몫과 해 빛색을 곱해 하이라이트에 더하니 specular_scale 과 마스크 텍스처의 R 이 같이 곱해진다.
//!   그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 하이라이트를 주지 않은 그리기는 기능 비트로 샘플러와 셈이 프로그램에서 빠져 화면과 비용이 그대로다.
//!   matcap_texture 는 보기 공간 노멀로 읽는 매트캡이다. matcap_strength (기본 1), matcap_blend (ToonMatcapBlend::Multiply 기본, Add)
//!   outline_color [r, g, b, a] sRGB 는 그 그리기의 껍데기 바깥선 색 (None 이면 set_outline_color), outline_width_scale (기본 1) 은 지은 굵기의 배다.
//!   outline_offset_z (기본 0) 는 껍데기를 카메라에서 먼 쪽으로 미는 월드 길이다. (몸 앞으로 비치지 않게, 유니티 툰 셰이더의 Offset Z)
//!   angel_ring_texture 는 천사 고리 텍스처다. u 는 보기 공간 노멀의 x, v 는 2 번 UV 의 y 와 보기 노멀의 y 를 angel_ring_offset_v (기본 0.3) 로 섞은 것이다. (유니티 툰 셰이더의 Angel Ring)
//!   angel_ring_color [r, g, b] (선형 배, 기본 흰색), angel_ring_offset_u (0 ~ 0.5, 기본 0), is_angel_ring_alpha (기본 false 면 더하고 true 면 텍스처 알파로 덮는다)
//!   천사 고리 UV 는 카메라 기울임만큼 되돌려 돌린다. (read_camera_roll, 유니티 툰 셰이더의 Camera Rolling Stabilizer, 카메라를 기울여도 고리는 머리에 붙어 있다)
//!   morph_weights 는 모프 타깃 가중치다. (타깃 차례의 수 배열, 주지 않으면 모형의 기본 가중치, 아래 모프 타깃)
//!   line_id, has_screen_outline, has_crease_line 은 ToonDrawQueue 가 화면 공간 바깥선에 넘기는 값이다. (렌더러는 읽지 않는다)
//!   world_offset [x, y, z] 는 모형 행렬 앞에 거는 f64 월드 옮김이다. (월드 = 옮김 x 모형 행렬, 큰 좌표의 자리를 f32 행렬 밖에 든다, draw_mesh_instanced 는 인스턴스마다 ToonInstance::world_offset 도 받는다)
//!   행렬에는 그 옮김에서 가까운 자리만 두고 큰 자리는 world_offset 에 준다. (언리얼 5 큰 월드 좌표의 타일 자리와 상대 행렬 꼴) 영구 인스턴스 버퍼는 버퍼의 자리 전체에 건다.
//! - 카메라 상대 렌더링: set_camera_relative_rendering(true) 면 GPU 에 올리는 보기, 모형 행렬, 빛 자리, 그림자 행렬을 렌더 원점(get_render_origin)을 뺀 값으로 올린다. (유니티 HDRP 의 카메라 상대 렌더링)
//!   begin_frame_with_camera 는 카메라 눈(Camera3D::get_eye_position, f64)이 원점이고 보기는 돌림만 남긴 것(Camera3D::get_relative_view_projection_matrix)이다.
//!   begin_frame_with_matrices 는 받은 보기 행렬에서 뽑은 눈이 원점이다. 해 그림자 패스는 ShadowMap 의 초점, 점광 그림자 칸은 그 빛의 자리가 원점이다.
//!   빼기는 f64 로 하고 f32 로 줄이므로 원점에서 10^6, 10^7 떨어진 장면도 원점 둘레의 장면처럼 그린다. (모형 자리는 world_offset 을 주어야 f64 로 든다)
//!   셰이더 조각이 읽는 surface.worldPosition 과 vertex.modelMatrix 는 렌더 원점에서 잰 자리다. 절대 월드 자리가 필요한 조각은 get_render_origin 을 머티리얼 유니폼으로 넘겨 더한다.
//!   기본은 꺼짐이다. (켜면 원점 둘레에서도 행렬 셈의 차례가 달라 화소가 조금 다를 수 있다) begin_frame_with_render_origin(보기와 투영, 렌더 원점) 으로 원점을 바로 줄 수도 있다. (원본 beginFrame 의 둘째 인자)
//! - 바깥선 껍데기(inverted hull): MeshBuilder 가 지은 껍데기의 바탕 자리와 미는 쪽(지은 굵기, 같은 자리의 노멀을 평균한 쪽)을 올리고, 셰이더가 outline_width_scale 만큼 밀어 뒷면만 그린다.
//!   set_outline_distance_scale(기준 거리, 가장 작은 배, 가장 큰 배) 를 주면 카메라까지의 거리 / 기준 거리 를 굵기에 곱해 화면 굵기를 맞춘다. (원근만)
//!   set_outline_fade_distance(가까운 거리, 먼 거리) 를 주면 모형의 자리에서 카메라까지가 먼 거리에 다가갈수록 굵기가 0 이 된다. (smoothstep, 유니티 툰 셰이더의 Nearest, Farthest Distance)
//!   껍데기 색은 빛 묶음의 outline 빛 색 쓰기가 켜져 있으면(기본) 해의 색을 곱한다. (세기가 1 이상이면 세기로 나눈 색, 유니티 툰 셰이더 바깥선과 같다)
//! - 뼈대: write_skin_pose 가 셈한 본 행렬을 draw_mesh 에 넘긴다. (TOON_MAXIMUM_JOINTS 까지, 엔진 SkinnedModelRenderer 와 같은 96)
//! - 모프 타깃(블렌드 셰이프, glTF morph targets): 배열의 morph_targets(read_glb_arrays 가 glTF 타깃의 위치와 노멀 델타를 읽고, 코드로는 MeshBuilder::add_morph_targets)를 create_mesh 가 실수 텍스처로 올리고,
//!   그리기 꼴의 morph_weights(타깃 차례의 가중치, 주지 않으면 모형의 기본 가중치 ToonMesh::get_morph_weights)로 건다. 이름의 차례는 get_morph_target_index 로 찾는다. (TOON_MAXIMUM_MORPH_TARGETS 까지)
//!   몸, 바깥선 껍데기, 그림자 깊이(해와 점광 아틀라스), 깊이 먼저 그리기, 화면 공간 바깥선의 선의 판(모서리 어둠이 읽는 판)이 모두 같은 모프를 뼈대보다 먼저 건다. (TOON_MORPH_GLSL, 엔진 MORPH_GLSL 과 같은 셈)
//!   바깥선 껍데기는 몸 꼭짓점의 위치 델타만 받고 미는 쪽(지은 굵기의 쪽)은 그대로다. (껍데기가 이음매에서 갈라지지 않는다, 유니티 툰 셰이더가 꼭짓점 색이나 접선에 구운 바깥선 노멀을 쓰는 것과 같다)
//!   모형에 모프 타깃이 없거나 쓰는 가중치가 모두 0 이면 모프를 넣기 전과 같은 프로그램으로 그려 화면과 비용이 그대로다. 모프 가중치를 준 그리기는 자동 인스턴싱으로 묶지 않는다.
//! - GPU 인스턴싱: draw_mesh_instanced 로 같은 모형 여럿을 인스턴스마다 행렬과 틴트로 한 번에 그린다. (몸과 바깥선 모두, 그릴 때마다 걸러서 올림)
//!   오래 두는 인스턴스는 create_instance_layout 과 create_instance_buffer 로 영구 버퍼를 짓고 draw_mesh_instance_buffer 로 그린다. (버퍼 전체의 경계로 통째 거름, 머티리얼 정점 조각이 사용자 어트리뷰트를 읽음)
//!   고칠 때는 update_instance_buffer(전체) 나 update_instance_buffer_range(일부, bufferSubData). 몸, 바깥선 껍데기, 그림자, 화면 공간 바깥선의 선의 판이 같은 GPU 버퍼를 같이 쓴다.
//! - 화면 밖 거르기: 모형의 경계 구를 보기와 투영의 절두체에 대어 밖이면 그리지 않는다. (인스턴스는 하나씩 걸러 남은 것만 올린다)
//! - 그림자: 엔진 ShadowMap 에 begin_shadow_pass 와 draw_mesh 로 드리우고, set_shadow 로 받는다. (3x3 PCF, 치우침은 ShadowMap::set_bias 의 텍셀 단위 값에 텍셀 크기와 기울기를 곱한다)
//!   점광과 스포트라이트 그림자는 ShadowAtlas 에 begin_shadow_atlas_pass, 칸마다 set_shadow_atlas_tile 과 draw_mesh 로 드리우고, set_local_shadows 로 받는다. (점광은 큐브 여섯 칸, 스포트라이트는 원근 한 칸)
//!   그 빛의 받는 몫에 그림자를 곱해 그늘 램프에 넣는다. (해와 같은 꼴) casts_shadow 가 true 인 점광만 칸을 받는다. (SHADOW_ATLAS_MAXIMUM_LIGHTS 까지)
//!   그림자를 받지 않을 때도 두 그림자 유닛에 1x1 비교 깊이 텍스처를 묶는다. (sampler2DShadow 유닛에 깊이 텍스처가 없으면 맥 드라이버가 알리고, 색 텍스처가 묶여 있으면 WebGL 이 그리기를 거부한다)
//! - HDR: set_hdr_output(true) 면 감마를 걸지 않은 선형 색을 낸다. 실수 렌더 타겟(ToonPostProcess)에 그리고 블룸과 톤매핑으로 마무리한다.
//! - 사용: create_mesh(gl, arrays) → 매 프레임 begin_frame(gl, 보기와 투영) → draw_mesh / draw_mesh_instanced → end_frame(gl) → 다 쓰면 delete_mesh.
//!   begin_frame 이 앞의 그리기 상태(섞기, 깊이, 면 가리기, 프로그램, 버텍스 어레이)를 적어 두고 깊이 시험과 면 가리기를 켜며, end_frame 이 적어 둔 상태로 돌린다.
//!   (엔진 2D 그리기 사이에 끼울 때, 그 전에 Graphic 의 묶음을 내보낸다)
//!   begin_frame_with_matrices(gl, 보기, 투영) 는 두 행렬로 시작한다. (직교 원 행렬 카메라) 카메라의 자리와 보기 돌림(하이라이트, 림, 소프트 엣지, 매트캡)은 보기와 투영에서 읽는다.
//! - 프로그램마다 프레임 값(보기와 투영, 카메라, 그림자, HDR)과 빛 묶음은 바뀔 때만 올린다. 그리기마다 바뀌는 값(모형 행렬, 틴트, 텍스처)만 매번 올린다.
//! - read_program_sources 로 ShaderWarmer 에 넘길 기본 소스를, read_material_program_sources(머티리얼, 인스턴스 꼴, 모서리 어둠, 색 공간, 모프) 로 그 프로그램의 소스를 준다. (원본은 한 함수에 선택 인자)
//! - 노드 사각형 안에 그리기: set_screen_rect(x, y, 너비, 높이) 를 주면 begin_frame 이 보기와 투영의 클립 공간을 그 사각형으로 옮기고 가위로 밖을 자른다.
//!   사각형은 begin_frame 때의 뷰포트(보통 드로잉 버퍼 전체) 안의 픽셀이고 왼쪽 위가 원점이다. 화면 밖 거르기는 옮기기 전의 절두체로 한다. end_frame 이 가위를 푼다.
//! - begin_frame_with_camera(Camera3D) 는 카메라의 보기와 투영으로 begin_frame 을 부른다. 2D 표시(Camera3D::project_to_view)와 같은 카메라를 쓴다.
//! - draw_mesh_outline 은 바깥선 껍데기만 그린다. (ToonDrawQueue 가 불투명한 몸을 다 그린 뒤 바깥선을 몰아 그릴 때, 그린 수는 세지 않는다)
//! - ToonDrawOptions 의 casts_shadow 는 ToonDrawQueue::draw_shadows 만 읽는다. is_body_drawn 이 false 면 바깥선만 그린다. (원본은 꼴 객체에 이름으로 단다)
//! - 텍스처: create_texture(gl, 너비, 높이, RGBA 바이트, ToonTextureOptions) 로 짓는다. UV (0, 0) 이 그림의 왼쪽 위다. (glTF 와 같음)
//! - 색 공간: new_with_options 의 ToonRendererOptions::color_space(기본은 엔진의 EngineConfiguration::color_space, 엔진이 없으면 Gamma)로 정하고 바뀌지 않는다. (get_color_space)
//!   Gamma(기본): 넘기는 색과 색 텍스처는 sRGB 이고 바탕색, 틴트, 데칼은 sRGB 로 곱하고 섞은 뒤 pow(색, 2.2) 로 선형으로 바꿔 빛을 셈한다. 화면에 낼 때 pow(1 / 2.2) 를 건다.
//!   Linear: 색 텍스처를 sRGB 형식으로 올려 GPU 가 선형으로 풀고, 넘기는 색은 sRGB 표준 곡선으로 선형으로 바꿔 곱하고 섞는다. 화면에 낼 때 같은 곡선으로 sRGB 로 바꾼다.
//!   셰이더 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다. (ToonPostProcess, ToonScreenOutline 도 같은 값으로 짓는다)
//! - 텍스처 유닛: 점광 그림자 아틀라스 0, 램프 1, 매트캡 2, 해 그림자 3, 바탕색 4, 빛남 5, 데칼 6, 천사 고리 7, 머티리얼 8 ~ 15, 모서리 어둠 16, 모프 타깃 22(정점 셰이더). 유닛 0 의 묶음은 begin_frame 이 적어 두고 end_frame 이 돌린다.
//!   몸 조각 셰이더 하나가 쓰는 샘플러는 TOON_MAXIMUM_SOLID_SAMPLERS(16, GL 3.3 과 WebGL2 의 MAX_TEXTURE_IMAGE_UNITS 최솟값) 안이어야 한다. 머티리얼 텍스처(유니폼 조각의 sampler 선언)와 그 그리기가 켠 내장 샘플러를 더해
//!   넘는 그리기는 기기와 상관없이 짓지 않고 건너뛰며(그림자, 바깥선, 몸) 엔진 오류 길로 무엇이 몇 개인지 한 번 알린다. 모든 갈래를 켠 몸은 내장 13 개(모서리 어둠이면 14 개)라
//!   그 몸이 넘는 머티리얼은 몸을 그리기마다 켠 갈래만 지어 그린다. (read_toon_solid_sampler_count 로 미리 센다)
//!   유닛마다 묶인 텍스처가 같으면 묶지 않고, 고른 유닛도 그리기마다 0 으로 되돌리지 않는다. (고른 유닛은 end_frame 이 돌린다, 단계 콜백과 on_before_draw 에는 유닛 0 을 고른 채 넘긴다)
//! - 모서리 어둠: set_ambient_occlusion_texture(ToonPostProcess::draw_ambient_occlusion 의 결과, 직접 빛 몫) 를 건 동안 몸은 TOON_AMBIENT_OCCLUSION 을 정의한 몸 프로그램으로 그린다.
//!   (원점과 직접 빛 몫은 프레임 블록 ToonFrame 의 칸 ambientOcclusionOrigin, ambientOcclusionDirectLightingStrength 로 올린다, 원본과 같다)
//! - 2 번 UV: 배열에 uv1_data 가 있으면 vertexUv 가 (UV, 2 번 UV) 넷이다. 셰이더 조각은 ToonSurface.uv1 로 읽는다. (없으면 (0, 1))
//! - 빛 색 쓰기(set_light_color_usage), 그늘 쪽 림(set_shade_rim_light), 빛 세기 막기(set_light_intensity_limited)는 빛 묶음(ToonLightSet)에 둔다.
//==============================================================================
use crate::core::glcontext::GlContext;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use crate::core::qualitysettings::{QualityItem, ShadowFilter};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::gluniform::GlUniformF64;

use crate::base::rect::Rect;
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::jointblock::{joint_block_glsl_source, JointBlockBuffer, MORPH_WEIGHT_VECTOR_COUNT};
use crate::graphics3d::skinnedmodel::{MorphTarget, SkinnedModel, MORPH_TARGET_MAXIMUM};

use crate::base::matrix4::Matrix4;
use crate::core::graphic::{GlBuffer, GlProgram, GlTexture, GlUniformLocation, GlVertexArray};
use crate::graphics3d::GlFramebuffer;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::materialbase::MaterialBase;
use crate::graphics3d::shader::{Shader, ShaderDescription, ShaderPass, ShaderPassSources, ShaderProgramRequest, ShaderSampler, SHADER_MAXIMUM_SAMPLERS};
use crate::graphics3d::shaderprogramcache::{ShaderPendingBuild, ShaderProgramCache, ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmSource};
use crate::core::colorspace::{add_color_space_define, read_engine_color_space, ColorSpace};
use crate::graphics3d::texturequality::{apply_bound_texture_quality, read_texture_level_count, read_texture_quality, TextureQualityTracker};
use crate::graphics3d::shadowmap::{create_relative_light_view_projection_matrix, create_shadow_depth_sampler, read_shadow_filter_radius, read_shadow_filter_settings, shadow_pcss_glsl, LightBasis, ShadowAtlas, ShadowAtlasLight, ShadowMap, ShadowTarget, DEFAULT_SHADOW_FILTER_SETTINGS, SHADOW_ATLAS_MAXIMUM_LIGHTS};
use crate::graphics3d::toon::meshbuilder::{ToonMeshArrays, SKIN_FLOAT_COUNT, VERTEX_FLOAT_COUNT};
use crate::graphics3d::lightenvironment::{LightEnvironment, ToonPointLight};
use crate::graphics3d::toon::toonlightresponse::{ToonLightColorUsage, ToonLightModel, ToonShade, TOON_MAXIMUM_BAND_STEPS};
use crate::graphics3d::toon::toonlightset::{ToonLightSet, TOON_MAXIMUM_POINT_LIGHTS};
use crate::graphics3d::toon::toondrawqueue::ToonDrawQueue;
use crate::graphics3d::toon::toonmaterial::{ToonBlendMode, ToonBufferUsage, ToonHairTangentAxis, ToonMatcapBlend, ToonShadeColorBlend, ToonInstanceLayout, ToonMaterial, ToonMaterialChunks, TOON_INSTANCE_MATRIX_NAME, TOON_INSTANCE_TINT_NAME};

/// 한 모형이 쓰는 뼈대 수의 상한. (셰이더의 유니폼 배열 크기)
pub const TOON_MAXIMUM_JOINTS: usize = crate::graphics3d::jointblock::JOINT_BLOCK_MAXIMUM;

/// 한 모형이 쓰는 모프 타깃 수의 상한. (셰이더의 가중치 배열 크기, 엔진 SkinnedModel 과 같은 96, 넘는 타깃은 올리지 않는다)
pub const TOON_MAXIMUM_MORPH_TARGETS: usize = MORPH_TARGET_MAXIMUM;

/// 인스턴스 하나의 수 개수. (행렬 16, 틴트 4)
/// - 행렬은 아핀 3x4 로 읽는다. 아래 줄 네 칸(원소 3, 7, 11, 15)은 인스턴스 빛남(sRGB r, g, b 와 선형 세기)이다. (Godot MultiMesh, 유니티 BatchRendererGroup 의 3x4 행렬 꼴)
///   Matrix4 원소를 그대로 담으면 아래 줄이 0, 0, 0, 1 이라 빛남이 없다.
pub const TOON_INSTANCE_FLOAT_COUNT: usize = 20;

/// 해 그림자 치우침. (ShadowMap::set_bias 의 텍셀 단위 값에 곱하는 PCF 반지름은 shadowmap 의 read_shadow_filter_radius, 기울기 비례 치우침의 텍셀 배수, 기울기 상한)
/// - 3x3 PCF 는 가운데에서 1.5 텍셀까지 읽으므로 깊이와 노멀 치우침에 1.5 를 곱한다. (유니티 URP ShadowUtils 의 soft shadow kernel radius, Low 3x3 이 1.5)
///   품질 항목 ShadowFilter 가 Hard 면 1 이다. (read_shadow_filter_radius, URP 는 부드러운 그림자를 끄면 곱하지 않는다)
/// - 기울기 비례 치우침은 텍셀 하나 안에서 면의 깊이가 바뀌는 몫(텍셀 크기 x tan(빛과 노멀 사이 각))에 2.5 를 곱한다. (URP 가 HDRP 기본값과 같다고 적은 slope scale 2.5)
/// - 기울기는 10(약 84 도)에서 자른다. (빛과 거의 나란한 면에서 치우침이 끝없이 커지지 않게, 언리얼의 MaxSlopeDepthBias 와 같은 자리)
const SHADOW_SLOPE_BIAS: f64 = 2.5;
const SHADOW_MAXIMUM_SLOPE: f64 = 10.0;

/// 텍스처 유닛. (점광 그림자 아틀라스 0, 램프, 매트캡, 해 그림자, 바탕색, 빛남, 데칼, 천사 고리, 머티리얼 텍스처는 8 부터 15 까지)
/// - 유닛 0 은 엔진 2D 가 기억하는 유닛이라 begin_frame 이 묶음을 적어 두고 end_frame 이 돌린다.
const LOCAL_SHADOW_TEXTURE_UNIT: u32 = 0;
const RAMP_TEXTURE_UNIT: u32 = 1;
const MATCAP_TEXTURE_UNIT: u32 = 2;
const SHADOW_TEXTURE_UNIT: u32 = 3;
const BASE_COLOR_TEXTURE_UNIT: u32 = 4;
const EMISSIVE_TEXTURE_UNIT: u32 = 5;
const DECAL_TEXTURE_UNIT: u32 = 6;
const ANGEL_RING_TEXTURE_UNIT: u32 = 7;
const FIRST_MATERIAL_TEXTURE_UNIT: u32 = 8;
/// 모서리 어둠(화면 공간 AO) 텍스처 유닛. (조각 셰이더 유닛 16 개를 머티리얼까지 다 쓰므로 그 뒤, WebGL2 가 보장하는 합친 유닛 32 안)
const AMBIENT_OCCLUSION_TEXTURE_UNIT: u32 = 16;
/// 노멀 맵 텍스처 유닛. (normal_texture 를 준 그리기만 묶는다. 안 쓰는 그리기는 기능 비트로 샘플러가 프로그램에서 빠진다)
const NORMAL_TEXTURE_UNIT: u32 = 17;
/// 마스크 텍스처 유닛. (mask_texture 를 준 그리기만 묶는다. 안 쓰는 그리기는 기능 비트로 샘플러가 프로그램에서 빠진다)
const MASK_TEXTURE_UNIT: u32 = 18;
/// 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 이동 텍스처 유닛. (준 그리기만 묶는다. 안 쓰는 그리기는 기능 비트로 샘플러가 프로그램에서 빠진다)
const SHADE_COLOR_TEXTURE_UNIT: u32 = 19;
const FACE_SHADOW_TEXTURE_UNIT: u32 = 20;
const HAIR_SHIFT_TEXTURE_UNIT: u32 = 21;
/// 모프 타깃 텍스처 유닛. (정점 셰이더가 읽는 샘플러 하나, 조각 셰이더 유닛 0 ~ 21 뒤, WebGL2 가 보장하는 합친 유닛 32 안, 모프를 쓰는 그리기만 묶는다)
pub(crate) const MORPH_TEXTURE_UNIT: u32 = 22;
/// 모프 가중치를 쓰지 않는 것으로 보는 크기. (셰이더 applyMorphTargets 가 건너뛰는 값과 같다)
const MORPH_WEIGHT_EPSILON: f64 = 0.0001;

/// 머티리얼이 그리기마다 묶을 수 있는 텍스처 수의 상한. (유닛 8 ~ 15)
pub const TOON_MAXIMUM_MATERIAL_TEXTURES: usize = 8;

/// 어트리뷰트 자리. (모든 프로그램이 같은 자리를 쓴다, 인스턴스 꼴의 사용자 어트리뷰트는 13 부터)
pub const TOON_ATTRIBUTE_LOCATIONS: [(&str, u32); 13] = [
	("vertexPosition", 0),
	("vertexNormal", 1),
	("vertexColor", 2),
	("vertexMaterial", 3),
	("vertexDetail", 4),
	("vertexJoints", 5),
	("vertexWeights", 6),
	("instanceMatrix0", 7),
	("instanceMatrix1", 8),
	("instanceMatrix2", 9),
	("instanceMatrix3", 10),
	("instanceTint", 11),
	("vertexUv", 12),
];

/// 자주 쓰는 어트리뷰트 자리.
const INSTANCE_MATRIX_LOCATION: u32 = 7;
const INSTANCE_TINT_LOCATION: u32 = 11;
const UV_LOCATION: u32 = 12;

const MATERIAL_BLOCK_NAME: &str = "ToonDrawMaterial"; // 재질 블록. (몸 프로그램의 재질 값 열아홉을 std140 으로, 유니티 SRP Batcher 의 UnityPerMaterial 꼴)
const MATERIAL_BLOCK_BINDING: u32 = 0;
/// 재질 블록의 vec4 칸 수. (원본 MATERIAL_BLOCK_ROW_COUNT)
/// - 블록을 늘릴 때는 셰이더 블록 끝(hairHighlightSettings 뒤)에 vec4 칸을 더하고 이 값을 그만큼 올린 뒤 write_material_block_values 에 그 칸을 쓴다.
///   (std140 에서 vec4 는 채움이 없어 float 자리가 칸 x 4 그대로다, 빈 칸 47 과 75 는 다음 판을 위해 비워 둔다, 시험은 크기를 링크한 프로그램에서 읽는다)
const MATERIAL_BLOCK_ROW_COUNT: usize = 19;
pub(crate) const MATERIAL_BLOCK_FLOAT_COUNT: usize = MATERIAL_BLOCK_ROW_COUNT * 4;
const OUTLINE_BLOCK_NAME: &str = "ToonDrawOutline"; // 바깥선 껍데기의 값 여섯. (vec4, vec3 + float, float 셋 = 12)
const OUTLINE_BLOCK_BINDING: u32 = 1;
const OUTLINE_BLOCK_FLOAT_COUNT: usize = 12;
/// 블록 갈래마다 기억할 블록 수. (넘으면 오래 안 쓴 블록 하나를 내보내고 그 버퍼에 새 값을 buffer_sub_data 로 쓴다, 갈래를 통째 지우지 않는다)
const MATERIAL_BLOCK_LIMIT: usize = 1024;
/// 묶음 자리마다 버텍스 어레이를 지어 둘 모형 수. (넘으면 그 자리의 것을 모두 지우고 다시)
const BATCH_SLOT_MESH_LIMIT: usize = 8;
/// draw_with_count 가 그릴 것. (바깥선 껍데기, 몸, 둘 다)
pub(crate) const DRAW_PART_OUTLINE: u32 = 1;
pub(crate) const DRAW_PART_BODY: u32 = 2;
pub(crate) const DRAW_PART_ALL: u32 = 3;
const FRAME_BLOCK_NAME: &str = "ToonFrame"; // 프레임 블록. (FRAME_BLOCK_CHUNK)
const FRAME_BLOCK_BINDING: u32 = 2;
const FRAME_BLOCK_FLOAT_COUNT: usize = 176;
/// 프레임 블록 장(유니폼 버퍼 하나)마다 칸 수. (하나면 장을 통째 bind_buffer_base 로 묶어 멈춘 장면의 GL 호출이 값마다 버퍼를 짓던 꼴과 같다, 여럿이면 칸을 bind_buffer_range 로 고른다)
const FRAME_RING_SLOT_COUNT: usize = 1;
/// 장을 다시 쓰기 전에 아무 칸도 안 쓰고 지나야 할 begin_frame 수. (GPU 가 아직 읽는 장을 고치지 않는다, 그림자와 선의 판까지 화면 한 장에 begin_frame 이 둘셋이라 화면 세 장 남짓)
const FRAME_RING_LATENCY: u64 = 8;
/// UNIFORM_BUFFER_OFFSET_ALIGNMENT 의 쓸 수 있는 가장 큰 값. (칸 사이 걸음, 칸이 여럿일 때만 쓴다)
const FRAME_RING_ALIGNMENT: usize = 256;

/// 모형마다 다른 번호를 주는 셈. (인스턴스 버퍼가 모형마다 지은 버텍스 어레이를 가린다)
static NEXT_MESH_ID: AtomicU64 = AtomicU64::new(1);

//==============================================================================
/// 기억한 유니폼 하나. (원본 readUniformSlot 의 칸, serial 이 렌더러의 판 번호와 같을 때만 values 가 GL 의 값과 같다)
//==============================================================================
struct ToonUniformSlot {
	location: Option<GlUniformLocation>,
	serial: u64,
	values: Vec<f64>,
}

//==============================================================================
/// 같은 수인지. (원본 isSameNumber, 0 과 -0 을 가르고 NaN 은 늘 다르다)
//==============================================================================
fn is_same_number(left: f64, right: f64) -> bool {
	left == right && left.is_sign_negative() == right.is_sign_negative()
}

//==============================================================================
/// 그리기의 프로그램 종류. (on_before_draw 의 셋째 인자)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToonProgramKind {
	/// 몸.
	Solid,
	/// 바깥선 껍데기.
	Outline,
	/// 그림자 깊이.
	Depth,
}

/// 프레임 블록. (프로그램마다 올리던 프레임 값을 std140 블록 하나로, 패스마다 한 번 올리고 바인딩 2 에 묶는다, 차례와 자리는 write_frame_block_values)
/// - 몸, 바깥선, 깊이 프로그램의 정점과 조각 셰이더가 모두 같은 선언을 쓴다. (float 배열은 std140 에서 칸마다 vec4 자리)
macro_rules! frame_block_chunk {
	() => {
		"layout(std140) uniform ToonFrame {
	mat4 viewProjectionMatrix;
	mat4 lightViewProjectionMatrix;
	vec4 cameraPosition;
	vec3 cameraForward;
	float hdrOutput;
	mat3 viewRotation;
	vec3 outlineDistanceScale;
	float shadowEnabled;
	vec2 cameraRoll;
	vec2 outlineFadeDistance;
	float shadowStrength;
	float shadowTexelSize;
	vec2 ambientOcclusionOrigin;
	vec4 localShadowAtlas;
	vec4 localShadowPositions[4];
	vec4 localShadowForwards[4];
	vec4 localShadowUps[4];
	float localShadowTiles[4];
	float pointLightShadowSlots[8];
	vec4 shadowBias;
	float ambientOcclusionDirectLightingStrength;
	float frameTime;
	vec4 shadowFilterSettings;
};
"
	};
}
const FRAME_BLOCK_CHUNK: &str = frame_block_chunk!();

/// 세 정점 셰이더의 머리. (몸에만 있는 어트리뷰트도 모두 적는다, 바깥선 버텍스 어레이에 없는 것은 기본값으로 읽힘)
const VERTEX_HEAD_CHUNK: &str = "#version 300 es
in vec3 vertexPosition;
in vec3 vertexNormal;
in vec3 vertexColor;
in vec2 vertexMaterial;
in vec4 vertexDetail;
in vec4 vertexUv;
";

/// 꼭짓점을 본으로 움직이고 인스턴스 행렬을 고르는 셰이더 조각.
/// - instanced: 0 이면 인스턴스 아님, 1 이면 인스턴스 행렬과 틴트, 2 면 인스턴스 틴트만(모형 행렬은 유니폼).
/// - 인스턴스 행렬은 아핀 3x4 로 짓고, 네 열의 w(행렬의 아래 줄)는 인스턴스 빛남으로 읽는다. (TOON_INSTANCE_FLOAT_COUNT 머리말)
const VERTEX_COMMON_CHUNK: &str = concat!("in vec4 vertexJoints;
in vec4 vertexWeights;
in vec4 instanceMatrix0;
in vec4 instanceMatrix1;
in vec4 instanceMatrix2;
in vec4 instanceMatrix3;
in vec4 instanceTint;
", joint_block_glsl_source!(), "
uniform float skinned;
uniform float instanced;
uniform mat4 modelMatrix;
uniform vec3 instanceOrigin;
mat4 readSkinMatrix() {
	if (skinned < 0.5) {
		return mat4(1.0);
	}
	return jointMatrices[int(vertexJoints.x)] * vertexWeights.x + jointMatrices[int(vertexJoints.y)] * vertexWeights.y + jointMatrices[int(vertexJoints.z)] * vertexWeights.z + jointMatrices[int(vertexJoints.w)] * vertexWeights.w;
}
mat4 readModelMatrix() {
	if (instanced < 0.5 || instanced > 1.5) {
		return modelMatrix;
	}
	return mat4(vec4(instanceMatrix0.xyz, 0.0), vec4(instanceMatrix1.xyz, 0.0), vec4(instanceMatrix2.xyz, 0.0), vec4(instanceMatrix3.xyz + instanceOrigin, 1.0));
}
vec4 readInstanceTint() {
	if (instanced < 0.5) {
		return vec4(1.0);
	}
	return instanceTint;
}
vec4 readInstanceEmissive() {
	if (instanced < 0.5 || instanced > 1.5) {
		return vec4(0.0);
	}
	return vec4(instanceMatrix0.w, instanceMatrix1.w, instanceMatrix2.w, instanceMatrix3.w);
}
");

/// 모프 타깃 GLSL. (원본 TOON_MORPH_GLSL, 세 정점 셰이더와 화면 공간 바깥선의 선의 판에 넣는다, 엔진 MORPH_GLSL 과 같은 이름, 텍스처 꼴, 셈)
/// - 텍스처는 SkinnedModel::build_morph_texel_data 의 꼴이다. (텍셀 자리 = 모프 꼭짓점 번호, 타깃 블록 = [위치 행들][노멀 행들] 차례, RGBA32F)
/// - 모형의 꼭짓점 가운데 모프 델타가 있는 범위(morphFirstVertex 부터 morphVertexCount 개)만 텍스처에 담는다. 범위 밖 꼭짓점은 그대로다. (얼굴만 표정이 있는 캐릭터의 몸, 머리카락 꼭짓점이 텍스처를 차지하지 않는다)
/// - 정점 셰이더의 샘플러 기본 정밀도는 lowp 라(GLSL ES 3.00 4.5.4) highp 로 적는다. (델타를 실수 그대로 읽게)
/// - TOON_MORPH 를 정의하므로 머티리얼 정점 조각이 #ifdef TOON_MORPH 로 가를 수 있다.
/// - 원본 템플릿의 ${MORPH_WEIGHT_VECTOR_COUNT} 는 숫자 24 로 옮겼다. (시험이 상수와 같은지 본다)
macro_rules! toon_morph_glsl_source {
	() => {
		"#define TOON_MORPH
uniform highp sampler2D morphTexture;
uniform int morphTargetCount;
uniform int morphRowsPerTarget;
uniform int morphTextureWidth;
uniform int morphFirstVertex;
uniform int morphVertexCount;
uniform vec4 morphWeights[24];
vec3 fetchMorphDelta(int blockRow, int vertexIndex) {
	int texelX = vertexIndex % morphTextureWidth;
	int texelY = blockRow + vertexIndex / morphTextureWidth;
	return texelFetch(morphTexture, ivec2(texelX, texelY), 0).xyz;
}
void applyMorphTargets(inout vec3 position, inout vec3 normal) {
	int vertexIndex = gl_VertexID - morphFirstVertex;
	if (vertexIndex < 0 || vertexIndex >= morphVertexCount) {
		return;
	}
	for (int targetIndex = 0; targetIndex < morphTargetCount; ++targetIndex) {
		float weight = morphWeights[targetIndex >> 2][targetIndex & 3];
		if (abs(weight) < 0.0001) {
			continue;
		}
		int blockRow = targetIndex * 2 * morphRowsPerTarget;
		position += weight * fetchMorphDelta(blockRow, vertexIndex);
		normal += weight * fetchMorphDelta(blockRow + morphRowsPerTarget, vertexIndex);
	}
}
"
	};
}
pub(crate) use toon_morph_glsl_source;

/// 모프 타깃 GLSL. (toon_morph_glsl_source 의 글, 머티리얼 정점 조각이 #ifdef TOON_MORPH 로 가를 수 있다)
pub const TOON_MORPH_GLSL: &str = toon_morph_glsl_source!();

/// 정점 조각이 고칠 꼭짓점의 셰이더 조각. (월드로 옮기기 전, 원본 readVertexStructChunk 의 두 판)
/// - 모프 판은 꼭짓점을 읽자마자 모프 타깃을 건다. (머티리얼 정점 조각과 뼈대보다 먼저, glTF 와 엔진 SkinnedModel 처럼 모프 뒤 스키닝)
///   몸, 바깥선 껍데기, 그림자 깊이 셰이더가 모두 이 readVertex 를 쓰니 한 자리에서 셋에 같이 걸린다. 껍데기의 localNormal 은 미는 쪽이다.
/// - 모프가 없는 판은 모프를 넣기 전과 글이 바이트까지 같다.
macro_rules! vertex_struct_chunk {
	($morph_line:literal) => {
		concat!("struct ToonVertex {
	vec3 localPosition;
	vec3 localNormal;
	vec3 color;
	vec2 material;
	vec4 detail;
	vec2 uv;
	vec2 uv1;
	vec4 tint;
	vec4 emissive;
	mat4 modelMatrix;
};
ToonVertex readVertex() {
	ToonVertex vertex;
	vertex.localPosition = vertexPosition;
	vertex.localNormal = vertexNormal;
", $morph_line, "	vertex.color = vertexColor;
	vertex.material = vertexMaterial;
	vertex.detail = vertexDetail;
	vertex.uv = vertexUv.xy;
	vertex.uv1 = vertexUv.zw;
	vertex.tint = readInstanceTint();
	vertex.emissive = readInstanceEmissive();
	vertex.modelMatrix = readModelMatrix();
	return vertex;
}
")
	};
}
const VERTEX_STRUCT_CHUNK: &str = vertex_struct_chunk!("");
/// 모프 타깃을 거는 판. (TOON_MORPH_GLSL 뒤에 둔다)
const MORPH_VERTEX_STRUCT_CHUNK: &str = vertex_struct_chunk!("	applyMorphTargets(vertex.localPosition, vertex.localNormal);
");

/// 머티리얼에 조각이 없을 때의 빈 함수.
const DEFAULT_VERTEX_CHUNK: &str = "void applyVertex(inout ToonVertex vertex) {
}
";

const DEFAULT_SURFACE_CHUNK: &str = "void applySurface(inout ToonSurface surface) {
}
";

const DEFAULT_LIGHT_CHUNK: &str = "void applyLight(ToonSurface surface, inout ToonLighting lighting) {
}
";

/// 몸을 그리는 정점 셰이더의 몸통.
const SOLID_VERTEX_BODY: &str = "out vec3 worldPosition;
out vec3 localPosition;
out vec3 worldNormal;
out vec3 surfaceColor;
out vec2 surfaceMaterial;
out vec4 surfaceDetail;
out vec2 surfaceUv;
out vec2 surfaceUv1;
out vec4 surfaceTint;
out vec4 surfaceEmissive;
out vec4 lightSpacePosition;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	mat4 skinMatrix = readSkinMatrix();
	mat4 objectMatrix = vertex.modelMatrix;
	vec4 position = objectMatrix * skinMatrix * vec4(vertex.localPosition, 1.0);
	worldPosition = position.xyz;
	localPosition = vertex.localPosition;
	worldNormal = normalize(transpose(inverse(mat3(objectMatrix) * mat3(skinMatrix))) * vertex.localNormal);
	surfaceColor = vertex.color;
	surfaceMaterial = vertex.material;
	surfaceDetail = vertex.detail;
	surfaceUv = vertex.uv;
	surfaceUv1 = vertex.uv1;
	surfaceTint = vertex.tint;
	surfaceEmissive = vertex.emissive;
	// 해 그림자 치우침. (노멀 쪽으로 밀어 읽고, 깊이와 기울기 비례 몫만큼 빛 쪽으로 당겨 견준다, shadowBias 는 x 깊이, y 노멀 월드 거리, z 기울기 깊이, w 기울기 상한)
	vec3 shadowLightDirection = normalize(vec3(lightViewProjectionMatrix[0][2], lightViewProjectionMatrix[1][2], lightViewProjectionMatrix[2][2]));
	float shadowCosine = clamp(abs(dot(worldNormal, shadowLightDirection)), 0.0001, 1.0);
	float shadowSlope = min(sqrt(1.0 - shadowCosine * shadowCosine) / shadowCosine, shadowBias.w);
	lightSpacePosition = lightViewProjectionMatrix * vec4(position.xyz + worldNormal * shadowBias.y, 1.0);
	lightSpacePosition.z -= 2.0 * (shadowBias.x + shadowBias.z * shadowSlope) * lightSpacePosition.w;
	gl_Position = viewProjectionMatrix * position;
}
";

/// 몸 조각 셰이더의 기능 갈래. (원본 SOLID_FEATURE_CHUNK, 정의가 없으면 예전과 같은 유니폼 갈래이고, TOON_NO_* 를 정의하면 그 갈래의 글이 프로그램에서 빠진다)
/// - 쓰지 않는 갈래의 글은 건너뛰어도 프로그램 크기와 레지스터 몫을 차지해 화소마다 비용이 든다.
macro_rules! solid_feature_chunk {
	() => {
		"#ifdef TOON_NO_BASE_TEXTURE
#define TOON_USES_BASE_TEXTURE false
#else
#define TOON_USES_BASE_TEXTURE (textureEnabled.x > 0.5)
#endif
#ifdef TOON_NO_EMISSIVE_TEXTURE
#define TOON_USES_EMISSIVE_TEXTURE false
#else
#define TOON_USES_EMISSIVE_TEXTURE (textureEnabled.y > 0.5)
#endif
#ifdef TOON_NO_DECAL_TEXTURE
#define TOON_USES_DECAL_TEXTURE false
#else
#define TOON_USES_DECAL_TEXTURE (textureEnabled.z > 0.5)
#endif
#ifdef TOON_NO_MATCAP
#define TOON_USES_MATCAP false
#else
#define TOON_USES_MATCAP (matcapSettings.x > 0.5)
#endif
#ifdef TOON_NO_ANGEL_RING
#define TOON_USES_ANGEL_RING false
#else
#define TOON_USES_ANGEL_RING (angelRingSettings.x > 0.5)
#endif
#ifdef TOON_NO_RAMP_TEXTURE
#define TOON_USES_RAMP_TEXTURE false
#else
#define TOON_USES_RAMP_TEXTURE (rampTextureEnabled > 0.5)
#endif
#ifdef TOON_NO_SHADE_STOPS
#define TOON_USES_SHADE_STOPS false
#else
#define TOON_USES_SHADE_STOPS (shadeStopCount >= 2)
#endif
#ifdef TOON_NO_SHADOW
#define TOON_USES_SHADOW false
#else
#define TOON_USES_SHADOW (receivesShadow > 0.5)
#endif
#ifdef TOON_NO_INTENSITY_LIMIT
#define TOON_USES_INTENSITY_LIMIT false
#else
#define TOON_USES_INTENSITY_LIMIT (lightIntensityLimit > 0.5)
#endif
#ifdef TOON_NO_RIM
#define TOON_USES_RIM false
#else
#define TOON_USES_RIM (rimLight.a > 0.0)
#endif
#ifdef TOON_NO_SHADE_RIM
#define TOON_USES_SHADE_RIM false
#else
#define TOON_USES_SHADE_RIM (shadeRimLight.a > 0.0)
#endif
#ifdef TOON_NO_NORMAL_MAP
#define TOON_USES_NORMAL_MAP false
#else
#define TOON_USES_NORMAL_MAP (normalSettings.x > 0.5)
#endif
#ifdef TOON_NO_BOX_PROJECTION
#define TOON_USES_BOX_PROJECTION false
#else
#define TOON_USES_BOX_PROJECTION (normalSettings.z > 0.0)
#endif
#ifdef TOON_NO_MASK_TEXTURE
#define TOON_USES_MASK_TEXTURE false
#else
#define TOON_USES_MASK_TEXTURE (surfaceSettings.x > 0.5)
#endif
#ifdef TOON_NO_SHADE_COLOR_TEXTURE
#define TOON_USES_SHADE_COLOR_TEXTURE false
#else
#define TOON_USES_SHADE_COLOR_TEXTURE (surfaceSettings.z > 0.5)
#endif
#ifdef TOON_NO_FACE_SHADOW_TEXTURE
#define TOON_USES_FACE_SHADOW_TEXTURE false
#else
#define TOON_USES_FACE_SHADOW_TEXTURE (faceRightSettings.w > 0.5)
#endif
#ifdef TOON_NO_HAIR_HIGHLIGHT
#define TOON_USES_HAIR_HIGHLIGHT false
#else
#define TOON_USES_HAIR_HIGHLIGHT (hairHighlightColor.w > 0.0 || hairHighlightSecondaryColor.w > 0.0)
#endif
#ifdef TOON_NO_HAIR_SHIFT_TEXTURE
#define TOON_USES_HAIR_SHIFT_TEXTURE false
#else
#define TOON_USES_HAIR_SHIFT_TEXTURE (hairHighlightSettings.z > 0.5)
#endif
#ifdef TOON_NO_POINT_SPOT
#define TOON_USES_POINT_SPOT false
#else
#define TOON_USES_POINT_SPOT (spot.w > 0.5)
#endif
#ifdef TOON_NO_POINT_DECAY
#define TOON_USES_POINT_DECAY false
#else
#define TOON_USES_POINT_DECAY (shape.x > 0.0)
#endif
#ifdef TOON_NO_POINT_RANGE
#define TOON_USES_POINT_RANGE false
#else
#define TOON_USES_POINT_RANGE (lightRange > 0.0)
#endif
#ifdef TOON_NO_SPECULAR
#define TOON_USES_SPECULAR false
#else
#define TOON_USES_SPECULAR (specularLight.x > 0.0)
#endif
#ifdef TOON_NO_SOFT_SHADOW
#define TOON_USES_SOFT_SHADOW false
#else
#define TOON_USES_SOFT_SHADOW (shadowFilterSettings.x > 0.5)
#endif
"
	};
}

/// 몸 조각 셰이더의 기능 갈래 이름. (원본 TOON_FEATURE_DEFINE_LIST, 갈래가 켜져 있으면 그 갈래를 쓰는 그리기, 꺼져 있으면 TOON_NO_* 를 정의해 글을 뺀다)
/// - 렌더러가 그리기의 텍스처, 빛 묶음, 그림자 입력을 보고 스스로 비트를 정한다. (유니티 셰이더 키워드 변형과 같은 꼴, 게임이 이름을 적지 않는다)
/// - 이 목록은 지운 갈래의 #define 을 소스에 넣는 차례다. (차례가 소스 글이라 새 이름은 뒤에 붙인다)
/// - 비트는 두 낱말에 둔다. 그리기 낱말(그리기 꼴이 켜는 것, TOON_DRAW_FEATURE_LIST 의 자리 i 가 비트 i)과 빛 낱말(빛 묶음이 켜는 것, TOON_LIGHT_FEATURE_LIST).
///   원본은 갈래가 32 를 넘어 자바스크립트 비트 연산(32 비트 정수) 하나에 담기지 않아 나눴고, 러스트도 같은 이름과 차례를 쓴다. 프로그램 열쇠도 두 낱말을 쓴다.
/// - alphaTest 는 버리기 문(discard)이다. alpha_cutoff 를 준 그리기만 켜고, 나머지 몸은 버리기 문이 없는 프로그램을 쓴다. (유니티 URP 의 _ALPHATEST_ON 셰이더 변형)
/// - pointLights 는 점광 고리 자체다. 빛 묶음이 셰이더에 넘기는 점광이 하나라도 있을 때만 켠다. (유니티 URP 의 _ADDITIONAL_LIGHTS 키워드)
/// - specular 는 빛 묶음의 하이라이트(반사광)다. 세기가 0 이면 끈다. (유니티 URP 의 _SPECULARHIGHLIGHTS_OFF 키워드, 머리카락 하이라이트는 따로)
/// - softShadow 는 해 그림자의 3x3 PCF 다. 품질 항목 ShadowFilter 가 Hard 면 끄고 비교 읽기 한 번(하드웨어 쌍선형 비교)만 남긴다. (유니티 URP 의 _SHADOWS_SOFT 키워드)
///   켠 몸(기본 몸 포함)은 프레임 블록의 shadowFilterSettings.x 로 다시 갈라, 변형을 짓는 동안 기본 몸으로 그려도 같은 화면이다.
/// - shadowCompare 는 해 그림자를 비교 샘플러(sampler2DShadow)로 읽는 갈래다. PCSS(Pcss16, Pcss32)면 끄고, 같은 유닛을 비교를 끈 샘플러 객체와 highp sampler2D 로 읽어 손으로 견준다.
///   (0.4.1 설계 C D1 의 날 깊이 읽기, 샘플러 수가 늘지 않는다) 기본 몸은 비교 갈래라, PCSS 변형을 짓는 동안은 3x3 PCF 로 그린다.
/// - 그림자 두 비트는 해 그림자를 받지 않는 그리기(그림자 갈래가 꺼진 것)와 받을 그림자가 없을 때 모두 켠다. (글을 바꾸지 않으니 열쇠를 하나로 모은다, read_shadow_feature_mask)
const TOON_FEATURE_DEFINE_LIST: [&str; 26] = ["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "rampTexture", "shadeStops", "rim", "shadeRim", "shadow", "intensityLimit", "normalMap", "boxProjection", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture", "pointSpot", "pointDecay", "pointRange", "alphaTest", "pointLights", "specular", "softShadow", "shadowCompare"];
/// 기능 갈래 이름이 정의하는 이름. (원본 TOON_FEATURE_DEFINE_TABLE)
const TOON_FEATURE_DEFINE_TABLE: [(&str, &str); 26] = [("baseTexture", "TOON_NO_BASE_TEXTURE"), ("emissiveTexture", "TOON_NO_EMISSIVE_TEXTURE"), ("decalTexture", "TOON_NO_DECAL_TEXTURE"), ("matcap", "TOON_NO_MATCAP"), ("angelRing", "TOON_NO_ANGEL_RING"), ("rampTexture", "TOON_NO_RAMP_TEXTURE"), ("shadeStops", "TOON_NO_SHADE_STOPS"), ("rim", "TOON_NO_RIM"), ("shadeRim", "TOON_NO_SHADE_RIM"), ("shadow", "TOON_NO_SHADOW"), ("intensityLimit", "TOON_NO_INTENSITY_LIMIT"), ("normalMap", "TOON_NO_NORMAL_MAP"), ("boxProjection", "TOON_NO_BOX_PROJECTION"), ("maskTexture", "TOON_NO_MASK_TEXTURE"), ("shadeColorTexture", "TOON_NO_SHADE_COLOR_TEXTURE"), ("faceShadowTexture", "TOON_NO_FACE_SHADOW_TEXTURE"), ("hairHighlight", "TOON_NO_HAIR_HIGHLIGHT"), ("hairShiftTexture", "TOON_NO_HAIR_SHIFT_TEXTURE"), ("pointSpot", "TOON_NO_POINT_SPOT"), ("pointDecay", "TOON_NO_POINT_DECAY"), ("pointRange", "TOON_NO_POINT_RANGE"), ("alphaTest", "TOON_NO_ALPHA_TEST"), ("pointLights", "TOON_NO_POINT_LIGHTS"), ("specular", "TOON_NO_SPECULAR"), ("softShadow", "TOON_NO_SOFT_SHADOW"), ("shadowCompare", "TOON_NO_SHADOW_COMPARE")];
/// 그리기 꼴이 켜는 갈래 이름. (원본 TOON_DRAW_FEATURE_LIST, 자리 i 가 그리기 낱말의 비트 i)
const TOON_DRAW_FEATURE_LIST: [&str; 14] = ["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "shadow", "normalMap", "boxProjection", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture", "alphaTest"];
/// 빛 묶음이 켜는 갈래 이름. (원본 TOON_LIGHT_FEATURE_LIST, 자리 i 가 빛 낱말의 비트 i, prewarm_draw_queue_with_options 의 light_feature_list 이름)
const TOON_LIGHT_FEATURE_LIST: [&str; 12] = ["rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit", "pointSpot", "pointDecay", "pointRange", "pointLights", "specular", "softShadow", "shadowCompare"];
const TOON_DRAW_FEATURE_BASE_TEXTURE: u32 = 1;
const TOON_DRAW_FEATURE_EMISSIVE_TEXTURE: u32 = 2;
const TOON_DRAW_FEATURE_DECAL_TEXTURE: u32 = 4;
const TOON_DRAW_FEATURE_MATCAP: u32 = 8;
const TOON_DRAW_FEATURE_ANGEL_RING: u32 = 16;
const TOON_DRAW_FEATURE_SHADOW: u32 = 32;
const TOON_DRAW_FEATURE_NORMAL_MAP: u32 = 64;
const TOON_DRAW_FEATURE_BOX_PROJECTION: u32 = 128;
const TOON_DRAW_FEATURE_MASK_TEXTURE: u32 = 256;
const TOON_DRAW_FEATURE_SHADE_COLOR_TEXTURE: u32 = 512;
const TOON_DRAW_FEATURE_FACE_SHADOW_TEXTURE: u32 = 1024;
const TOON_DRAW_FEATURE_HAIR_HIGHLIGHT: u32 = 2048;
const TOON_DRAW_FEATURE_HAIR_SHIFT_TEXTURE: u32 = 4096;
const TOON_DRAW_FEATURE_ALPHA_TEST: u32 = 8192;
/// 그리기 낱말의 모든 갈래. (원본 TOON_DRAW_FEATURE_ALL)
const TOON_DRAW_FEATURE_ALL: u32 = 16383;
/// 모프 타깃 비트. (그리기 낱말, 몸 조각 셰이더의 갈래가 아니라 세 정점 셰이더에 TOON_MORPH_GLSL 을 넣은 프로그램 칸을 고른다, 모형에 모프 타깃이 있고 쓰는 가중치가 있는 그리기만 켠다)
/// - 나머지 비트는 그 칸 안의 몸 기능 갈래를 고른다. 꺼진 그리기는 모프를 넣기 전과 같은 프로그램을 쓴다.
/// - 그리기 갈래 비트와 겹치지 않게 높은 자리에 둔다. (갈래가 늘어도 그대로, 원본처럼 32 비트 부호 칸은 쓰지 않는다)
const TOON_DRAW_FEATURE_MORPH: u32 = 1073741824;
const TOON_LIGHT_FEATURE_RAMP_TEXTURE: u32 = 1;
const TOON_LIGHT_FEATURE_SHADE_STOPS: u32 = 2;
const TOON_LIGHT_FEATURE_RIM: u32 = 4;
const TOON_LIGHT_FEATURE_SHADE_RIM: u32 = 8;
const TOON_LIGHT_FEATURE_INTENSITY_LIMIT: u32 = 16;
const TOON_LIGHT_FEATURE_POINT_SPOT: u32 = 32;
const TOON_LIGHT_FEATURE_POINT_DECAY: u32 = 64;
const TOON_LIGHT_FEATURE_POINT_RANGE: u32 = 128;
const TOON_LIGHT_FEATURE_POINT_LIGHTS: u32 = 256;
const TOON_LIGHT_FEATURE_SPECULAR: u32 = 512;
const TOON_LIGHT_FEATURE_SOFT_SHADOW: u32 = 1024;
const TOON_LIGHT_FEATURE_SHADOW_COMPARE: u32 = 2048;
/// 점광 갈래 비트 셋. (스포트라이트, 거리 감쇠, 반지름, 원본 TOON_LIGHT_FEATURE_POINT_BITS)
const TOON_LIGHT_FEATURE_POINT_BITS: u32 = TOON_LIGHT_FEATURE_POINT_SPOT | TOON_LIGHT_FEATURE_POINT_DECAY | TOON_LIGHT_FEATURE_POINT_RANGE;
/// 해 그림자 거르기 두 비트. (Pcf3x3 이 둘 다 켠 것, 원본 TOON_LIGHT_FEATURE_SHADOW_BITS)
const TOON_LIGHT_FEATURE_SHADOW_BITS: u32 = TOON_LIGHT_FEATURE_SOFT_SHADOW | TOON_LIGHT_FEATURE_SHADOW_COMPARE;
/// 빛 낱말의 모든 갈래. (원본 TOON_LIGHT_FEATURE_ALL)
const TOON_LIGHT_FEATURE_ALL: u32 = 4095;
/// 품질 항목 ToonFeatureMask 가 덜지 않는 그리기 갈래. (alphaTest 는 버리기 문이라 빼면 구멍이 메워져 화면 뜻이 바뀐다, 원본 TOON_QUALITY_KEPT_DRAW_FEATURES)
const TOON_QUALITY_KEPT_DRAW_FEATURES: u32 = TOON_DRAW_FEATURE_ALPHA_TEST;
/// 품질 항목 ToonFeatureMask 가 덜지 않는 빛 갈래. (해 그림자 거르기 두 비트는 품질 항목 ShadowFilter 와 묶은 그림자 샘플러가 정한다, 원본 TOON_QUALITY_KEPT_LIGHT_FEATURES)
const TOON_QUALITY_KEPT_LIGHT_FEATURES: u32 = TOON_LIGHT_FEATURE_SHADOW_BITS;
/// 품질 덜기 값에서 그리기 낱말을 가르는 배수. (값 = 그리기 낱말 비트 x 이 값 + 빛 낱말 비트, 몸 변형 열쇠와 같은 꼴, 원본 TOON_LIGHT_FEATURE_KEY_SCALE)
const TOON_FEATURE_QUALITY_KEY_SCALE: u64 = 65536;

//==============================================================================
/// 품질 항목 ToonFeatureMask 를 덜 그리기 낱말과 빛 낱말로 풀기. (원본 readQualityFeatureMasks)
/// - 모르는 비트와 덜지 않는 갈래(alphaTest, 해 그림자 거르기 두 비트)는 버린다.
///
/// # 돌려줌
/// (덜 그리기 낱말, 덜 빛 낱말).
//==============================================================================
fn read_quality_feature_masks(toon_feature_mask: u64) -> (u32, u32) {
	let draw_mask = ((toon_feature_mask / TOON_FEATURE_QUALITY_KEY_SCALE) as u32 & TOON_DRAW_FEATURE_ALL) & !TOON_QUALITY_KEPT_DRAW_FEATURES;
	let light_mask = ((toon_feature_mask % TOON_FEATURE_QUALITY_KEY_SCALE) as u32 & TOON_LIGHT_FEATURE_ALL) & !TOON_QUALITY_KEPT_LIGHT_FEATURES;
	(draw_mask, light_mask)
}

//==============================================================================
/// 장면 빛의 점광이 쓰는 갈래 비트. (원본 readPointFeatureMask, 셰이더에 넘기는 점광이 있으면 점광 고리 비트를 켜고, 그 수 안에서 스포트라이트, 거리 감쇠, 반지름 가운데 쓰는 빛이 하나라도 있으면 그 비트를 켠다)
/// - 점광이 하나도 없으면 점광 고리 비트를 끄고 세 비트는 모두 켠다. (고리를 통째로 빼니 세 비트는 글을 바꾸지 않는다, 열쇠를 하나로 모은다)
//==============================================================================
fn read_point_feature_mask(light_environment: &LightEnvironment) -> u32 {
	let point_lights = light_environment.get_point_lights();
	let point_light_count = light_environment.get_point_light_count();
	if point_light_count == 0 {
		return TOON_LIGHT_FEATURE_POINT_BITS;
	}
	let mut mask = TOON_LIGHT_FEATURE_POINT_LIGHTS;
	for point_light in point_lights.iter().take(point_light_count) {
		if point_light.direction.is_some() {
			mask |= TOON_LIGHT_FEATURE_POINT_SPOT;
		}
		if point_light.decay > 0.0 {
			mask |= TOON_LIGHT_FEATURE_POINT_DECAY;
		}
		if point_light.range > 0.0 {
			mask |= TOON_LIGHT_FEATURE_POINT_RANGE;
		}
	}
	mask
}

//==============================================================================
/// 해 그림자 거르기의 빛 낱말 비트 걸기. (softShadow, shadowCompare 두 비트를 거르기대로 바꾼다, 원본 applyShadowFilterFeatureBits)
/// - Hard 는 softShadow 를 끄고, PCSS 는 shadowCompare 를 끄고, Pcf3x3 은 둘 다 켠다.
//==============================================================================
fn apply_shadow_filter_feature_bits(light_feature_mask: u32, shadow_filter: ShadowFilter) -> u32 {
	let shared_mask = light_feature_mask | TOON_LIGHT_FEATURE_SHADOW_BITS;
	match shadow_filter {
		ShadowFilter::Hard => {
			shared_mask & !TOON_LIGHT_FEATURE_SOFT_SHADOW
		}
		ShadowFilter::Pcss16 | ShadowFilter::Pcss32 => {
			shared_mask & !TOON_LIGHT_FEATURE_SHADOW_COMPARE
		}
		ShadowFilter::Pcf3x3 => {
			shared_mask
		}
	}
}

//==============================================================================
/// 두 낱말이 모든 갈래를 켰는지. (원본 isFullFeatureMask, 그렇면 갈래를 지우지 않은 기본 몸 프로그램을 쓴다, 모프 비트는 보지 않는다)
//==============================================================================
fn is_full_feature_mask(feature_mask: u32, light_feature_mask: u32) -> bool {
	TOON_SHADER.with(|shader| shader.is_full_keyword_mask(feature_mask, light_feature_mask))
}

//==============================================================================
/// 점광 세 갈래(스포트라이트, 거리 감쇠, 반지름)를 모두 켠 빛 낱말. (원본 readWidePointFeatureMask, 점광 고리를 켠 낱말만 넓히고, 끈 낱말은 그대로)
/// - 넓힌 변형은 좁힌 변형과 같은 화면이다. (세 갈래는 빛마다의 값으로 다시 가른다) 좁힌 변형이 아직 없을 때 대신 그린다. (ensure_solid_variant)
//==============================================================================
fn read_wide_point_feature_mask(light_feature_mask: u32) -> u32 {
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_LIGHTS == 0 {
		return light_feature_mask;
	}
	light_feature_mask | TOON_LIGHT_FEATURE_POINT_BITS
}

//==============================================================================
/// 점광 고리 비트를 뒤집은 빛 낱말. (원본 readPointLightsTwinMask, 미리 짓기가 점광이 나타나거나 사라질 때의 몸을 함께 짓는다, 점광 세 갈래는 모두 켠다)
/// - 켜는 쪽은 넓힌 변형이라 점광이 나타난 첫 그리기가 그것으로 그린다. 끄는 쪽은 점광이 없는 빛 묶음의 낱말과 같다. (read_point_feature_mask)
//==============================================================================
fn read_point_lights_twin_mask(light_feature_mask: u32) -> u32 {
	(light_feature_mask ^ TOON_LIGHT_FEATURE_POINT_LIGHTS) | TOON_LIGHT_FEATURE_POINT_BITS
}

//==============================================================================
/// 미리 지을 변형 목록에 점광 고리 비트를 뒤집은 짝 더하기. (원본 expandPrewarmRequests 의 끝, 같은 열쇠는 한 번만)
/// - 점광이 처음 나타나거나 모두 사라지는 프레임의 첫 그리기에서 몸을 짓느라 끊기지 않게 한다. (유니티 ShaderVariantCollection 에 추가 빛 키워드를 켠 것과 끈 것을 같이 넣는 꼴)
/// - quality_light_feature_mask 는 품질 덜기가 덜어 낸 빛 갈래다. (짝에서도 끈다)
//==============================================================================
fn append_point_lights_twins(program_requests: &mut ToonProgramRequests, quality_light_feature_mask: u32) {
	let request_key = |request: &ToonProgramRequest| (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), request.feature_mask, request.light_feature_mask, request.is_morphed, request.is_shadow_alpha_tested);
	let mut key_set: std::collections::HashSet<(u32, u32, Option<u32>, u32, bool, bool)> = program_requests.request_list.iter().map(request_key).collect();
	let expanded_count = program_requests.request_list.len();
	for index in 0..expanded_count {
		let request = &program_requests.request_list[index];
		let Some(feature_mask) = request.feature_mask else {
			continue;
		};
		let twin = ToonProgramRequest { material: request.material, instance_layout: request.instance_layout, feature_mask: Some(feature_mask), light_feature_mask: read_point_lights_twin_mask(request.light_feature_mask) & !quality_light_feature_mask, is_morphed: request.is_morphed, is_shadow_alpha_tested: request.is_shadow_alpha_tested };
		if key_set.insert(request_key(&twin)) {
			program_requests.request_list.push(twin);
		}
	}
}

/// 몸 조각 셰이더의 내장 샘플러. (원본 TOON_BUILTIN_SAMPLER_LIST, keyword 갈래가 켜져 있으면 프로그램이 쓴다, requires 가 있으면 그 갈래도 켜져야 쓴다, 차례는 알림 글의 차례)
/// - 셰이더가 샘플러를 읽는 자리의 갈래 조건과 같아야 한다. (유니폼 한도 시험이 갈래 조합마다 이 셈과 링크한 프로그램의 활성 샘플러 수를 견준다)
const TOON_BUILTIN_SAMPLER_LIST: [ShaderSampler<'static>; 13] = [
	ShaderSampler { name: "rampTexture", keyword: "rampTexture", requires: None },
	ShaderSampler { name: "shadowTexture", keyword: "shadow", requires: None },
	ShaderSampler { name: "localShadowTexture", keyword: "shadow", requires: Some("pointLights") },
	ShaderSampler { name: "baseColorTexture", keyword: "baseTexture", requires: None },
	ShaderSampler { name: "emissiveTexture", keyword: "emissiveTexture", requires: None },
	ShaderSampler { name: "decalTexture", keyword: "decalTexture", requires: None },
	ShaderSampler { name: "matcapTexture", keyword: "matcap", requires: None },
	ShaderSampler { name: "angelRingTexture", keyword: "angelRing", requires: None },
	ShaderSampler { name: "normalMapTexture", keyword: "normalMap", requires: None },
	ShaderSampler { name: "surfaceMaskTexture", keyword: "maskTexture", requires: None },
	ShaderSampler { name: "shadeColorTexture", keyword: "shadeColorTexture", requires: None },
	ShaderSampler { name: "faceShadowTexture", keyword: "faceShadowTexture", requires: None },
	ShaderSampler { name: "hairShiftTexture", keyword: "hairShiftTexture", requires: Some("hairHighlight") },
];

thread_local! {
	/// 툰 셰이더. (원본 TOON_SHADER, ShaderLibrary 의 "vanilla/toon", 재질 키워드는 그리기 낱말, 장면 키워드는 빛 낱말, 패스는 몸, 바깥선 껍데기, 그림자 깊이)
	/// - 꺼진 키워드는 TOON_FEATURE_DEFINE_LIST 차례로 TOON_NO_ 정의가 된다. (compose_toon_program_sources 의 disabled_features)
	/// - shadow_caster 패스의 알파 시험(is_alpha_tested)은 alpha_cutoff 를 준 그리기의 그림자 깊이다. (유니티 URP ShadowCaster 의 _ALPHATEST_ON)
	static TOON_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/toon",
		pass_list: &[ShaderPass::Forward, ShaderPass::Outline, ShaderPass::ShadowCaster],
		material_keyword_list: &TOON_DRAW_FEATURE_LIST,
		scene_keyword_list: &TOON_LIGHT_FEATURE_LIST,
		keyword_order: &TOON_FEATURE_DEFINE_LIST,
		sampler_list: &TOON_BUILTIN_SAMPLER_LIST,
		compose_sources: Some(compose_toon_shader_sources),
		..ShaderDescription::default()
	}));
}

//==============================================================================
/// 툰 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때 부른다)
//==============================================================================
pub(crate) fn read_toon_shader() -> Rc<Shader> {
	TOON_SHADER.with(Rc::clone)
}

/// 모서리 어둠 몸 프로그램(TOON_AMBIENT_OCCLUSION)만 쓰는 샘플러. (원본 TOON_AMBIENT_OCCLUSION_SAMPLER_NAME)
const TOON_AMBIENT_OCCLUSION_SAMPLER_NAME: &str = "ambientOcclusionTexture";

//==============================================================================
/// 몸 조각 셰이더가 한 프로그램에서 쓸 수 있는 샘플러 수. (원본 TOON_MAXIMUM_SOLID_SAMPLERS)
/// - GL 3.3 의 GL_MAX_TEXTURE_IMAGE_UNITS 최솟값이 16 이다. (원본 WebGL2 의 MAX_TEXTURE_IMAGE_UNITS 최솟값도 16 이라 같은 한도)
///   데스크탑 GPU 는 32 라 넘어도 돌지만 16 인 기기(맥의 크롬, 모바일)는 링크에 실패한다. 렌더러는 기기와 상관없이 이 값으로 센다.
/// - 머티리얼 텍스처(ToonMaterial 유니폼 조각의 sampler)와 그 그리기가 켠 내장 샘플러를 더해 넘으면 그 그리기를 건너뛰고 알린다. (read_toon_solid_sampler_count)
//==============================================================================
pub const TOON_MAXIMUM_SOLID_SAMPLERS: usize = SHADER_MAXIMUM_SAMPLERS;

//==============================================================================
/// 두 낱말이 켠 내장 샘플러 수. (원본 readBuiltinSamplerCount, 모서리 어둠은 빼고, 툰 셰이더의 read_sampler_count)
//==============================================================================
fn read_builtin_sampler_count(feature_mask: u32, light_feature_mask: u32) -> usize {
	TOON_SHADER.with(|shader| shader.read_sampler_count(feature_mask, light_feature_mask))
}

//==============================================================================
/// 두 낱말이 켠 내장 샘플러 이름. (원본 readBuiltinSamplerNames, 알림 글, 모서리 어둠은 빼고)
//==============================================================================
fn read_builtin_sampler_names(feature_mask: u32, light_feature_mask: u32) -> Vec<String> {
	TOON_SHADER.with(|shader| shader.read_sampler_name_list(feature_mask, light_feature_mask).into_iter().map(String::from).collect())
}

/// 모든 갈래를 켠 몸 프로그램의 내장 샘플러 수. (원본 TOON_FULL_BUILTIN_SAMPLER_COUNT, 모서리 어둠은 빼고)
const TOON_FULL_BUILTIN_SAMPLER_COUNT: usize = TOON_BUILTIN_SAMPLER_LIST.len();

//==============================================================================
/// 머티리얼의 샘플러 수. (원본 readMaterialSamplerCount, None 이면 0)
//==============================================================================
fn read_material_sampler_count(material: Option<&ToonMaterial>) -> usize {
	material.map(|material| material.get_sampler_count()).unwrap_or(0)
}

//==============================================================================
/// 몸 조각 셰이더가 쓸 샘플러 수. (원본 readToonSolidSamplerCount, compose_toon_program_sources 와 같은 인자로 지은 몸 프로그램, 머티리얼 텍스처와 내장 샘플러를 더한 것)
/// - TOON_MAXIMUM_SOLID_SAMPLERS 를 넘는 조합은 렌더러가 짓지 않고 그 그리기를 건너뛰며 알린다. 게임이 머티리얼을 짤 때 미리 셀 수 있다.
/// - 머티리얼 텍스처는 유니폼 조각의 sampler 선언을 센다. (ToonMaterial::get_sampler_count, 쓰지 않는 선언도 센다)
/// - 내장 샘플러는 지우지 않은 갈래가 쓰는 것이다. 모든 갈래를 켠 몸은 13 개(모서리 어둠이면 14 개)라 머티리얼 텍스처는 셋(둘)까지 쓸 수 있고, 그리기가 켠 갈래가 적으면 그만큼 더 쓸 수 있다.
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `is_ambient_occlusion`: 모서리 어둠 몸 프로그램인지.
/// - `disabled_features`: 지울 기능 갈래. (compose_toon_program_sources 의 disabled_features, 모르는 이름은 패닉한다)
///
/// # 돌려줌
/// 몸 조각 셰이더가 쓰는 샘플러 수.
///
/// # 예제
/// 텍스처 넷을 쓰는 머티리얼이 몇 갈래까지 같이 켤 수 있는지 세기
/// ```rust
/// use vanilla::{read_toon_solid_sampler_count, ToonMaterial, ToonMaterialChunks, TOON_MAXIMUM_SOLID_SAMPLERS};
///
/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("layered"), uniform_chunk: String::from("uniform sampler2D layerTextures[4];\n"), ..ToonMaterialChunks::default() });
/// let all_features = read_toon_solid_sampler_count(Some(&material), false, &[]);
/// let plain = read_toon_solid_sampler_count(Some(&material), false, &["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "normalMap", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture"]);
/// assert_eq!(all_features, 17);
/// assert_eq!(plain, 7);
/// assert!(plain <= TOON_MAXIMUM_SOLID_SAMPLERS);
/// ```
//==============================================================================
pub fn read_toon_solid_sampler_count(material: Option<&ToonMaterial>, is_ambient_occlusion: bool, disabled_features: &[&str]) -> usize {
	let mut feature_mask = TOON_DRAW_FEATURE_ALL;
	let mut light_feature_mask = TOON_LIGHT_FEATURE_ALL;
	for feature in disabled_features {
		if let Some(index) = TOON_DRAW_FEATURE_LIST.iter().position(|name| name == feature) {
			feature_mask &= !(1 << index);
		}
		else if let Some(index) = TOON_LIGHT_FEATURE_LIST.iter().position(|name| name == feature) {
			light_feature_mask &= !(1 << index);
		}
		else {
			panic!("unknown toon shader feature: {}", feature);
		}
	}
	read_material_sampler_count(material) + read_builtin_sampler_count(feature_mask, light_feature_mask) + if is_ambient_occlusion { 1 } else { 0 }
}

/// 몸 조각 셰이더의 재질 블록. (그리기마다 값이 같은 블록 하나, 바인딩 MATERIAL_BLOCK_BINDING, 알파 시험 그림자 깊이 조각 셰이더도 같은 블록을 읽는다, 원본 MATERIAL_BLOCK_CHUNK)
macro_rules! material_block_chunk {
	() => {
		"layout(std140) uniform ToonDrawMaterial {
	vec4 tintColor;
	vec4 emissiveColor;
	vec4 uvTransform;
	vec4 decalUvTransform;
	vec4 decalColor;
	vec4 angelRingSettings;
	vec3 textureEnabled;
	float tintAmount;
	vec3 matcapSettings;
	float alpha;
	vec3 angelRingColor;
	float glowScale;
	vec2 highlightScale;
	float colorScale;
	float softEdge;
	float alphaCutoff;
	float premultipliedOutput;
	float receivesShadow;
	float shadeOffset;
	vec4 normalSettings;
	vec4 surfaceSettings;
	vec4 faceForwardSettings;
	vec4 faceRightSettings;
	vec4 hairHighlightColor;
	vec4 hairHighlightSecondaryColor;
	vec4 hairHighlightShape;
	vec4 hairHighlightSettings;
};
"
	};
}

/// 몸을 그리는 조각 셰이더의 머리. (유니폼, 표면과 빛 구조, 공용 함수)
const SOLID_FRAGMENT_HEAD: &str = concat!("#version 300 es
precision highp float;
precision highp sampler2DShadow;
", solid_feature_chunk!(), frame_block_chunk!(), "in vec3 worldPosition;
in vec3 localPosition;
in vec3 worldNormal;
in vec3 surfaceColor;
in vec2 surfaceMaterial;
in vec4 surfaceDetail;
in vec2 surfaceUv;
in vec2 surfaceUv1;
in vec4 surfaceTint;
in vec4 surfaceEmissive;
in vec4 lightSpacePosition;
uniform vec3 sunDirection;
uniform vec3 sunColor;
uniform vec3 skyColor;
uniform vec3 groundColor;
uniform vec3 fillDirection;
uniform vec3 fillColor;
uniform vec4 rimLight;
uniform vec2 rimShape;
uniform vec3 specularLight;
uniform vec3 specularColor;
uniform float energyNormalized;
uniform float lightIntensityLimit;
uniform int shadeStopCount;
uniform float shadeStopPositions[8];
uniform float shadeStopFeathers[8];
uniform vec3 shadeStopColors[8];
uniform float shadeHalfLambert;
uniform float rampTextureEnabled;
uniform sampler2D rampTexture;
uniform int pointLightCount;
uniform vec4 pointLightPositions[8];
uniform vec3 pointLightColors[8];
uniform vec3 pointLightShapes[8];
uniform vec4 pointLightSpots[8];
uniform vec2 pointLightCones[8];
uniform int pointLightCulledMask;
uniform sampler2DShadow localShadowTexture;
uniform vec4 lightColorUsage;
uniform vec3 lightColorUsageExtra;
uniform vec4 shadeRimLight;
#ifdef TOON_AMBIENT_OCCLUSION
uniform sampler2D ambientOcclusionTexture;
#endif
", material_block_chunk!(), "uniform sampler2D baseColorTexture;
uniform sampler2D emissiveTexture;
uniform sampler2D decalTexture;
uniform sampler2D matcapTexture;
uniform sampler2D angelRingTexture;
uniform sampler2D normalMapTexture;
uniform sampler2D surfaceMaskTexture;
uniform sampler2D shadeColorTexture;
uniform sampler2D faceShadowTexture;
uniform sampler2D hairShiftTexture;
#ifdef TOON_NO_SHADOW_COMPARE
uniform highp sampler2D shadowTexture;
", shadow_pcss_glsl!(), "#else
uniform sampler2DShadow shadowTexture;
#endif
out vec4 fragmentColor;
const float RECIPROCAL_PI = 0.3183098862;
struct ToonSurface {
	vec3 baseColor;
	float alpha;
	vec3 emission;
	vec3 normal;
	float glow;
	bool isUnlit;
	vec4 detail;
	vec2 uv;
	vec2 uv1;
	vec3 localPosition;
	vec3 worldPosition;
	vec3 viewDirection;
	float shadeOffset;
	float specularMask;
	float rimMask;
	float matcapMask;
};
struct ToonLighting {
	vec3 irradiance;
	vec3 specular;
	vec3 rim;
	float shadow;
	float sunLevel;
};
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toLinear(vec3 color) {
	vec3 value = max(color, vec3(0.0));
	return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}
vec3 toSurfaceColor(vec3 color) {
	return toLinear(color);
}
vec3 toOutput(vec3 color) {
	if (hdrOutput > 0.5) {
		return max(color, vec3(0.0));
	}
	vec3 value = clamp(color, 0.0, 1.0);
	return mix(value * 12.92, 1.055 * pow(value, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), value));
}
#else
vec3 toLinear(vec3 color) {
	return pow(color, vec3(2.2));
}
vec3 toSurfaceColor(vec3 color) {
	return color;
}
vec3 toOutput(vec3 color) {
	if (hdrOutput > 0.5) {
		return max(color, vec3(0.0));
	}
	return pow(clamp(color, 0.0, 1.0), vec3(1.0 / 2.2));
}
#endif
float readLuminance(vec3 color) {
	return dot(color, vec3(0.2126, 0.7152, 0.0722));
}
float readLightIntensity(vec3 color) {
	return dot(color, vec3(0.299, 0.587, 0.114));
}
vec3 readLimitedDirectionalColor(vec3 color) {
	float energyScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
	return TOON_USES_INTENSITY_LIMIT ? clamp(color * energyScale, 0.0, 1.0) / energyScale : color;
}
vec3 readLimitedLocalColor(vec3 color) {
	float energyScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
	return TOON_USES_INTENSITY_LIMIT ? color * min(1.0, 1.0 / max(0.001, readLightIntensity(color * energyScale))) : color;
}
float readShadow() {
	if (shadowEnabled < 0.5) {
		return 1.0;
	}
	vec3 projected = lightSpacePosition.xyz / lightSpacePosition.w * 0.5 + 0.5;
	if (projected.x < 0.0 || projected.x > 1.0 || projected.y < 0.0 || projected.y > 1.0 || projected.z > 1.0) {
		return 1.0;
	}
#ifdef TOON_NO_SHADOW_COMPARE
	return mix(1.0, readPercentageCloserSoftShadow(shadowTexture, projected, shadowTexelSize, shadowFilterSettings, gl_FragCoord.xy), shadowStrength);
#else
	if (!TOON_USES_SOFT_SHADOW) {
		return mix(1.0, texture(shadowTexture, projected), shadowStrength);
	}
	float lit = 0.0;
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			lit += texture(shadowTexture, vec3(projected.xy + vec2(float(offsetX), float(offsetY)) * shadowTexelSize, projected.z));
		}
	}
	return mix(1.0, lit / 9.0, shadowStrength);
#endif
}
float readLocalShadow(int slot, vec3 position, vec3 normal) {
	vec4 lightPosition = localShadowPositions[slot];
	vec4 forwardFar = localShadowForwards[slot];
	vec4 upTangent = localShadowUps[slot];
	float tile = localShadowTiles[slot];
	vec3 toPoint = position - lightPosition.xyz;
	vec3 forward = forwardFar.xyz;
	vec3 up = upTangent.xyz;
	float tangent = upTangent.w;
	if (tangent <= 0.0) {
		vec3 magnitude = abs(toPoint);
		if (magnitude.x >= magnitude.y && magnitude.x >= magnitude.z) {
			forward = vec3(toPoint.x >= 0.0 ? 1.0 : -1.0, 0.0, 0.0);
			up = vec3(0.0, 1.0, 0.0);
			tile += toPoint.x >= 0.0 ? 0.0 : 1.0;
		}
		else if (magnitude.y >= magnitude.z) {
			forward = vec3(0.0, toPoint.y >= 0.0 ? 1.0 : -1.0, 0.0);
			up = vec3(0.0, 0.0, 1.0);
			tile += toPoint.y >= 0.0 ? 2.0 : 3.0;
		}
		else {
			forward = vec3(0.0, 0.0, toPoint.z >= 0.0 ? 1.0 : -1.0);
			up = vec3(0.0, 1.0, 0.0);
			tile += toPoint.z >= 0.0 ? 4.0 : 5.0;
		}
		tangent = 1.0;
	}
	float near = lightPosition.w;
	float far = forwardFar.w;
	float tileSize = localShadowAtlas.y;
	float texel = localShadowAtlas.z;
	float along = dot(forward, toPoint);
	if (along <= near || along >= far) {
		return 1.0;
	}
	float slope = 1.0 - clamp(dot(normal, -normalize(toPoint)), 0.0, 1.0);
	vec3 offsetPoint = toPoint + normal * (2.0 * along * tangent * texel / tileSize) * (1.0 + 3.0 * slope);
	along = max(dot(forward, offsetPoint), near);
	vec3 right = cross(forward, up);
	vec2 projected = vec2(dot(right, offsetPoint), dot(up, offsetPoint)) / (along * tangent);
	if (abs(projected.x) > 1.0 || abs(projected.y) > 1.0) {
		return 1.0;
	}
	float depth = ((far + near) / (far - near) - 2.0 * far * near / ((far - near) * along)) * 0.5 + 0.5 - 0.0005;
	float grid = localShadowAtlas.x;
	vec2 origin = vec2(mod(tile, grid), floor(tile / grid)) * tileSize;
	vec2 center = origin + (projected * 0.5 + 0.5) * tileSize;
	vec2 low = origin + vec2(texel * 1.5);
	vec2 high = origin + vec2(tileSize - texel * 1.5);
	float lit = 0.0;
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			lit += texture(localShadowTexture, vec3(clamp(center + vec2(float(offsetX), float(offsetY)) * texel, low, high), depth));
		}
	}
	return mix(1.0, lit / 9.0, localShadowAtlas.w);
}
vec3 readLightColor(vec3 color, float usage) {
	return mix(vec3(readLightIntensity(color)), color, usage);
}
float readToonCoordinate(float cosine, float offset) {
	return (shadeHalfLambert > 0.5 ? cosine * 0.5 + 0.5 : max(cosine, 0.0)) + offset;
}
vec3 readShadeRamp(float coordinate) {
	if (TOON_USES_RAMP_TEXTURE) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
		return textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb;
#else
		return toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb);
#endif
	}
	if (!TOON_USES_SHADE_STOPS) {
		return vec3(clamp(coordinate, 0.0, 1.0));
	}
	float edgeWidth = max(fwidth(coordinate), 0.0001);
	vec3 color = shadeStopColors[0];
	for (int index = 1; index < 8; ++index) {
		if (index >= shadeStopCount) {
			break;
		}
		float feather = max(shadeStopFeathers[index], edgeWidth);
		color = mix(color, shadeStopColors[index], clamp((coordinate - shadeStopPositions[index] + feather) / feather, 0.0, 1.0));
	}
	return color;
}
vec3 readShadeRampWithWidth(float coordinate, float edgeWidth) {
	if (TOON_USES_RAMP_TEXTURE) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
		return textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb;
#else
		return toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb);
#endif
	}
	if (!TOON_USES_SHADE_STOPS) {
		return vec3(clamp(coordinate, 0.0, 1.0));
	}
	vec3 color = shadeStopColors[0];
	for (int index = 1; index < 8; ++index) {
		if (index >= shadeStopCount) {
			break;
		}
		float feather = max(shadeStopFeathers[index], edgeWidth);
		color = mix(color, shadeStopColors[index], clamp((coordinate - shadeStopPositions[index] + feather) / feather, 0.0, 1.0));
	}
	return color;
}
vec2 readShadeLevelRange() {
	float bottom = 0.0;
	float top = 0.0;
	if (TOON_USES_RAMP_TEXTURE) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
		bottom = readLuminance(textureLod(rampTexture, vec2(0.0, 0.5), 0.0).rgb);
		top = readLuminance(textureLod(rampTexture, vec2(1.0, 0.5), 0.0).rgb);
#else
		bottom = readLuminance(toLinear(textureLod(rampTexture, vec2(0.0, 0.5), 0.0).rgb));
		top = readLuminance(toLinear(textureLod(rampTexture, vec2(1.0, 0.5), 0.0).rgb));
#endif
	}
	else if (!TOON_USES_SHADE_STOPS) {
		return vec2(0.0);
	}
	else {
		bottom = readLuminance(shadeStopColors[0]);
		// 마지막 칸은 고리로 찾는다. (색 칸이 0 개일 때 동적 첨자 shadeStopColors[shadeStopCount - 1] 읽기가 아이폰 SE2 (A13) 의 GPU 프로세스를 죽였다)
		top = readLuminance(shadeStopColors[0]);
		for (int index = 1; index < 8; ++index) {
			if (index < shadeStopCount) {
				top = readLuminance(shadeStopColors[index]);
			}
		}
	}
	return vec2(bottom, top);
}
float readShadeLevelWithRange(vec3 rampColor, float cosine, vec2 range) {
	if (!TOON_USES_RAMP_TEXTURE && !TOON_USES_SHADE_STOPS) {
		return clamp(cosine, 0.0, 1.0);
	}
	return clamp((readLuminance(rampColor) - range.x) / max(range.y - range.x, 0.0001), 0.0, 1.0);
}
float readShadeLevel(vec3 rampColor, float cosine) {
	return readShadeLevelWithRange(rampColor, cosine, readShadeLevelRange());
}
float readToonSpecular(vec3 normal, vec3 toLight, vec3 viewDirection) {
	vec3 halfway = normalize(toLight + viewDirection);
	float blinn = pow(max(dot(normal, halfway), 0.0), specularLight.y);
	float edgeWidth = max(fwidth(blinn), 0.0001);
	return mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, blinn), blinn, specularLight.z);
}
float readToonSpecularWithWidth(float blinn, float edgeWidth) {
	return mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, blinn), blinn, specularLight.z);
}
vec3 readViewDirection() {
	if (cameraPosition.w > 0.5) {
		return normalize(cameraPosition.xyz - worldPosition);
	}
	return -cameraForward;
}
float readAmbientOcclusion() {
#ifdef TOON_AMBIENT_OCCLUSION
	if (alpha * tintColor.a < 1.0) {
		return 1.0;
	}
	vec4 occlusion = texelFetch(ambientOcclusionTexture, ivec2(gl_FragCoord.xy - ambientOcclusionOrigin), 0);
	float depth = dot(floor(occlusion.gba * 255.0 + 0.5), vec3(65536.0, 256.0, 1.0)) / 16777215.0;
	return abs(depth - gl_FragCoord.z) <= 0.0000153 ? occlusion.r : 1.0;
#else
	return 1.0;
#endif
}
");

/// 몸을 그리는 조각 셰이더의 몸통. (표면 → 표면 조각 → 틴트 → 빛 → 빛 조각 → 합치기)
/// - 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 결 접선과 이동 잡음은 readSurface 가 읽어 아래 칸에 두고 빛 셈과 합치기가 쓴다.
///   (텍스처 읽기와 화면 미분을 모든 화소가 함께 도는 표면 셈에 모은다. 빛 셈은 빛 받지 않음 갈래 안이라 쿼드 이웃이 건너뛸 수 있다)
const SOLID_FRAGMENT_BODY: &str = "vec3 shadeColorTexel;
float faceLitAmount;
vec3 hairStrandTangent;
float hairShiftNoise;
// 화면 미분 접선 틀. (모형에 접선 어트리뷰트가 없어도 됨, Mikkelsen \"Bump Mapping Unparametrized Surfaces on the GPU\", 노멀 맵과 머리카락 결이 같이 쓴다)
// 열은 u 쪽 접선, v 쪽 접선, 노멀이다. 두 접선은 긴 쪽을 1 로 맞춘 같은 배다.
mat3 readTangentFrame(vec3 normal, vec2 uv) {
	vec3 positionDx = dFdx(worldPosition);
	vec3 positionDy = dFdy(worldPosition);
	vec2 uvDx = dFdx(uv);
	vec2 uvDy = dFdy(uv);
	vec3 crossDy = cross(positionDy, normal);
	vec3 crossDx = cross(normal, positionDx);
	vec3 tangent = crossDy * uvDx.x + crossDx * uvDy.x;
	vec3 bitangent = crossDy * uvDx.y + crossDx * uvDy.y;
	float frameScale = inversesqrt(max(max(dot(tangent, tangent), dot(bitangent, bitangent)), 1e-12));
	return mat3(tangent * frameScale, bitangent * frameScale, normal);
}
// 머리카락 한 겹의 툰 하이라이트. (Scheuermann, ATI 2004 \"Hair Rendering and Shading\": 접선을 노멀 쪽으로 옮겨 Kajiya-Kay 셈, 문턱 0.5 의 띠로 끊는다)
float readHairStrand(vec3 tangent, vec3 normal, vec3 halfway, float shift, float exponent) {
	vec3 shiftedTangent = tangent + normal * shift;
	shiftedTangent *= inversesqrt(max(dot(shiftedTangent, shiftedTangent), 1e-12));
	float tangentHalfway = dot(shiftedTangent, halfway);
	float strand = smoothstep(-1.0, 0.0, tangentHalfway) * pow(sqrt(max(1.0 - tangentHalfway * tangentHalfway, 0.0)), exponent);
	return smoothstep(0.5 - hairHighlightSettings.x, 0.5 + hairHighlightSettings.x, strand);
}
ToonSurface readSurface() {
	ToonSurface surface;
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 color = toLinear(surfaceColor) * toLinear(surfaceTint.rgb);
#else
	vec3 color = surfaceColor * surfaceTint.rgb;
#endif
	float opacity = alpha * tintColor.a * surfaceTint.a;
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
	if (TOON_USES_BOX_PROJECTION) {
		// 상자 투영: UV 없는 모형을 모형 좌표의 면 노멀이 가장 큰 축의 나머지 두 좌표 x boxProjectionScale 로 읽는다. (유니티 Triplanar, 언리얼 WorldAlignedTexture 와 같은 뜻, 면마다 한 축)
		// 세 축이 비기는 면(팔면체처럼 45 도)은 화면 미분의 오차로 화소마다 축이 갈려 지글거리니, 합의 0.2 %, 0.1 % 를 x, y 에 더해 x, y, z 차례로 고른다.
		vec3 localFace = abs(cross(dFdx(localPosition), dFdy(localPosition)));
		localFace += vec3(0.002, 0.001, 0.0) * (localFace.x + localFace.y + localFace.z);
		vec2 boxUv = localFace.x >= localFace.y && localFace.x >= localFace.z ? localPosition.zy : (localFace.y >= localFace.z ? localPosition.xz : localPosition.xy);
		uv = boxUv * normalSettings.z * uvTransform.zw + uvTransform.xy;
	}
	if (TOON_USES_BASE_TEXTURE) {
		vec4 texel = texture(baseColorTexture, uv);
		color *= texel.rgb;
		opacity *= texel.a;
	}
	vec3 emission = toLinear(emissiveColor.rgb) * emissiveColor.a;
#ifdef VANILLA_COLOR_SPACE_LINEAR
	if (TOON_USES_EMISSIVE_TEXTURE) {
		emission *= texture(emissiveTexture, uv).rgb;
	}
	if (TOON_USES_DECAL_TEXTURE) {
		vec4 decal = texture(decalTexture, surfaceUv * decalUvTransform.zw + decalUvTransform.xy);
		vec3 decalTint = decal.rgb * toLinear(decalColor.rgb);
		color = mix(color, decalTint, decal.a);
		emission += decalTint * decal.a * decalColor.a;
	}
#else
	if (TOON_USES_EMISSIVE_TEXTURE) {
		emission *= toLinear(texture(emissiveTexture, uv).rgb);
	}
	if (TOON_USES_DECAL_TEXTURE) {
		vec4 decal = texture(decalTexture, surfaceUv * decalUvTransform.zw + decalUvTransform.xy);
		vec3 decalTint = decal.rgb * decalColor.rgb;
		color = mix(color, decalTint, decal.a);
		emission += toLinear(decalTint) * decal.a * decalColor.a;
	}
#endif
	surface.baseColor = color;
	surface.alpha = opacity;
	surface.emission = emission + toLinear(surfaceEmissive.rgb) * surfaceEmissive.a;
	surface.normal = normalize(worldNormal);
	if (TOON_USES_HAIR_HIGHLIGHT) {
		// 머리카락 결 접선: 노멀 맵과 같은 화면 미분 틀의 v 쪽(hairTangentAxis \"v\", 기본)이나 u 쪽(\"u\") 접선이다. (정점 꼴 그대로, 붕괴3rd \"Anisotropic lighting using Tangent\")
		// 이동 텍스처의 R 은 텍셀마다 두 겹의 이동에 더할 잡음이다. (0 ~ 1 을 -0.5 ~ 0.5 로)
		mat3 hairFrame = readTangentFrame(surface.normal, uv);
		vec3 strandTangent = hairHighlightSettings.y > 0.5 ? hairFrame[0] : hairFrame[1];
		hairStrandTangent = strandTangent * inversesqrt(max(dot(strandTangent, strandTangent), 1e-12));
		hairShiftNoise = 0.0;
		if (TOON_USES_HAIR_SHIFT_TEXTURE) {
			hairShiftNoise = texture(hairShiftTexture, uv).r - 0.5;
		}
	}
	if (TOON_USES_NORMAL_MAP) {
		// 노멀 맵: 접선 틀을 화면 미분으로 셈한다. (readTangentFrame)
		// normalSettings.y(normalScale) 는 맵 노멀의 xy 배다. (glTF normalTexture.scale, 유니티 노멀 맵 세기와 같은 셈)
		vec3 mapNormal = texture(normalMapTexture, uv).xyz * 2.0 - 1.0;
		surface.normal = normalize(readTangentFrame(surface.normal, uv) * vec3(mapNormal.xy * normalSettings.y, mapNormal.z));
	}
	surface.glow = surfaceMaterial.x;
	surface.isUnlit = surfaceMaterial.y > 0.5;
	surface.detail = surfaceDetail;
	surface.uv = surfaceUv;
	surface.uv1 = surfaceUv1;
	surface.localPosition = localPosition;
	surface.worldPosition = worldPosition;
	surface.viewDirection = readViewDirection();
	surface.shadeOffset = shadeOffset;
	surface.specularMask = highlightScale.x;
	surface.rimMask = highlightScale.y;
	surface.matcapMask = 1.0;
	if (TOON_USES_MASK_TEXTURE) {
		// 마스크 텍스처: R 은 하이라이트, G 는 림, B 는 매트캡 세기에 곱한다. A 는 뒤 판을 위해 비워 둔다. (유니티 툰 셰이더의 High Color Mask, Rim Light Mask, MatCap Mask 를 한 장에, UV 는 노멀 맵과 같다)
		vec3 mask = texture(surfaceMaskTexture, uv).rgb;
		surface.specularMask *= mask.r;
		surface.rimMask *= mask.g;
		surface.matcapMask = mask.b;
	}
	if (TOON_USES_SHADE_COLOR_TEXTURE) {
		// 그늘 색 텍스처: 합치기가 해를 받는 몫으로 그늘 쪽 바탕색을 섞는다. (UV 는 노멀 맵과 같다)
#ifdef VANILLA_COLOR_SPACE_LINEAR
		shadeColorTexel = texture(shadeColorTexture, uv).rgb;
#else
		shadeColorTexel = toLinear(texture(shadeColorTexture, uv).rgb);
#endif
	}
	if (TOON_USES_FACE_SHADOW_TEXTURE) {
		// 얼굴 그림자 맵: 해 방향을 머리의 수평면(faceForward, faceRight 가 펼친 면)에 내려 앞에서 얼마나 돌았는지를 텍스처 문턱(R)과 견준다.
		// 텍스처는 빛이 오른쪽(faceRight)에서 올 때를 그린 것이고 해가 왼쪽이면 u 를 뒤집어 읽는다. (하이파이 러시, 명조, 언리얼 툰의 거리장 램프 오프셋)
		vec3 faceForward = faceForwardSettings.xyz;
		vec3 faceRight = faceRightSettings.xyz;
		vec3 faceUp = normalize(cross(faceForward, faceRight));
		vec3 toSun = -normalize(sunDirection);
		vec3 sunFlat = toSun - faceUp * dot(toSun, faceUp);
		sunFlat *= inversesqrt(max(dot(sunFlat, sunFlat), 1e-12));
		float lightAmount = 1.0 - (dot(sunFlat, faceForward) * 0.5 + 0.5);
		vec2 faceUv = dot(sunFlat, faceRight) < 0.0 ? vec2(1.0 - uv.x, uv.y) : uv;
		faceLitAmount = smoothstep(-faceForwardSettings.w, faceForwardSettings.w, texture(faceShadowTexture, faceUv).r - lightAmount);
	}
	return surface;
}
ToonLighting readLighting(ToonSurface surface) {
	ToonLighting lighting;
	vec3 normal = surface.normal;
	vec3 viewDirection = surface.viewDirection;
	float shadow = TOON_USES_SHADOW ? readShadow() : 1.0;
	float specularNormalization = energyNormalized > 0.5 ? (specularLight.y + 8.0) * RECIPROCAL_PI / 8.0 : 1.0;
	bool hasSpecular = TOON_USES_SPECULAR;
	vec3 specularSum = vec3(0.0);
	vec3 sunLightColor = readLimitedDirectionalColor(sunColor);
	vec3 toSun = -normalize(sunDirection);
	float sunCosine = dot(normal, toSun);
	float sunCoordinate = readToonCoordinate(sunCosine, surface.shadeOffset) * shadow;
	float sunLevelCosine = sunCosine * shadow;
	if (TOON_USES_FACE_SHADOW_TEXTURE) {
		// 얼굴 그림자 맵: 해의 램프 자리와 받는 몫을 노멀 대신 얼굴 문턱으로 정한다. (채움빛, 점광, 그림자 맵은 그대로)
		sunCoordinate = faceLitAmount * shadow;
		sunLevelCosine = sunCoordinate;
	}
	vec3 sunRamp = readShadeRamp(sunCoordinate);
	vec2 shadeLevelRange = readShadeLevelRange();
	float sunLevel = readShadeLevelWithRange(sunRamp, sunLevelCosine, shadeLevelRange);
#ifdef TOON_AMBIENT_OCCLUSION
	// 직접 빛의 가림. (1 - 몫 x (1 - 보임), 칸을 고른 뒤 해, 채움빛, 점광의 확산과 반사광에 곱한다, 몫 0 이나 트인 곳은 정확히 1)
	float ambientOcclusion = readAmbientOcclusion();
	float directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - ambientOcclusion);
#else
	const float directOcclusion = 1.0;
#endif
	vec3 sunLight = sunRamp * directOcclusion * mix(readLightColor(sunLightColor, lightColorUsage.y), readLightColor(sunLightColor, lightColorUsage.x), sunLevel);
#ifdef TOON_AMBIENT_OCCLUSION
	vec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5) * ambientOcclusion;
#else
	vec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5);
#endif
	if (hasSpecular) {
		specularSum += readLightColor(sunLightColor, lightColorUsage.z) * directOcclusion * readToonSpecular(normal, toSun, viewDirection) * sunLevel;
	}
	vec3 toFill = -normalize(fillDirection);
	float fillCosine = dot(normal, toFill);
	irradiance += readLightColor(readLimitedDirectionalColor(fillColor), lightColorUsage.x) * directOcclusion * readShadeLevelWithRange(readShadeRamp(readToonCoordinate(fillCosine, surface.shadeOffset)), fillCosine, shadeLevelRange);
	// 물체별 빛 목록. (렌더러가 이 그리기의 경계에 반지름이 닿지 않는 점광의 비트를 pointLightCulledMask 에 켜 넘긴다, 그 빛은 어느 화소에서도 아래의 반지름 밖 건너뛰기에 걸려 기여가 0 이라 통째로 건너뛴다)
	// - 비트는 그리기마다 같아 모든 화소가 같은 갈래를 돈다. (도함수가 그대로 정해진다, 값을 올리지 않은 프로그램은 0 이라 모든 빛을 돈다)
	// - 점광이 없는 빛 묶음의 몸은 고리를 통째로 뺀다. (TOON_NO_POINT_LIGHTS, 유니티 URP 의 _ADDITIONAL_LIGHTS 키워드처럼 점광 그림자 샘플러도 빠진다)
#ifndef TOON_NO_POINT_LIGHTS
	int pointLightActiveMask = ~pointLightCulledMask & ((1 << pointLightCount) - 1);
	for (int index = 0; index < 8; ++index) {
		if (index >= pointLightCount) {
			break;
		}
		if ((pointLightActiveMask >> index) == 0) {
			break;
		}
		if (((pointLightActiveMask >> index) & 1) == 0) {
			continue;
		}
		vec3 toLight = pointLightPositions[index].xyz - surface.worldPosition;
		float lightDistance = length(toLight);
		vec3 lightDirection = toLight / max(lightDistance, 0.0001);
		float lightRange = pointLightPositions[index].w;
		vec3 shape = pointLightShapes[index];
		float lightShadow = 1.0;
		int shadowSlot = int(pointLightShadowSlots[index] + 0.5) - 1;
		// 갈래 조건만 따로 건다. (그림자 갈래를 끈 몸에서 셰이더 컴파일러가 상수 조건 갈래를 지워 localShadowTexture 가 활성 샘플러에서 빠진다, 크롬 158 ANGLE 은 && 의 상수를 접지 않아 남았다)
		if (TOON_USES_SHADOW) {
			if (shadowSlot >= 0) {
				lightShadow = readLocalShadow(shadowSlot, surface.worldPosition, normal);
			}
		}
		float cosine = (dot(normal, lightDirection) + shape.z) / (1.0 + shape.z);
		float rampCoordinate = readToonCoordinate(cosine, surface.shadeOffset) * lightShadow;
		// 도함수(fwidth)는 갈래 안에서 셈하면 쿼드 이웃이 건너뛴 화소에서 정해지지 않으니 모든 화소가 함께 도는 여기서 셈한다.
		float rampEdgeWidth = max(fwidth(rampCoordinate), 0.0001);
		float blinn = 0.0;
		float specularEdgeWidth = 1.0;
		if (hasSpecular) {
			blinn = pow(max(dot(normal, normalize(lightDirection + viewDirection)), 0.0), specularLight.y);
			specularEdgeWidth = max(fwidth(blinn), 0.0001);
		}
		// 반지름 밖(window 가 정확히 0)이면 이 빛의 기여가 0 이라 도함수 없는 무거운 셈을 건너뛴다.
		if (TOON_USES_POINT_RANGE && shape.y > 0.0 && lightDistance >= lightRange) {
			continue;
		}
		float window = 1.0;
		if (TOON_USES_POINT_RANGE) {
			window = clamp(1.0 - pow(lightDistance / lightRange, shape.y), 0.0, 1.0);
			window *= window;
		}
		float falloff = TOON_USES_POINT_DECAY ? window / max(pow(lightDistance, shape.x), 0.01) : window;
		vec4 spot = pointLightSpots[index];
		if (TOON_USES_POINT_SPOT) {
			vec2 cone = pointLightCones[index];
			float angular = clamp(dot(spot.xyz, -lightDirection) * cone.x + cone.y, 0.0, 1.0);
			falloff *= angular * angular;
		}
		float level = readShadeLevelWithRange(readShadeRampWithWidth(rampCoordinate, rampEdgeWidth), cosine * lightShadow, shadeLevelRange);
		vec3 pointColor = readLimitedLocalColor(pointLightColors[index] * falloff);
		irradiance += readLightColor(pointColor, lightColorUsage.x) * directOcclusion * level;
		if (hasSpecular) {
			specularSum += readLightColor(pointColor, lightColorUsage.z) * directOcclusion * readToonSpecularWithWidth(blinn, specularEdgeWidth) * level;
		}
	}
#endif
	lighting.irradiance = irradiance;
	lighting.specular = hasSpecular ? specularSum * specularColor * specularLight.x * specularNormalization : vec3(0.0);
	if (TOON_USES_HAIR_HIGHLIGHT) {
		// 머리카락 이방성 하이라이트: 두 겹(색, 지수, 이동)을 해의 받는 몫과 해 빛색에 곱해 반사광에 더한다. (합치기에서 specularMask, 마스크 텍스처 R 이 곱해짐)
		// 에너지 보존 셈이면 확산과 같은 1/π 를 곱해 해 세기에 대한 띠 밝기를 맞춘다.
		vec3 hairHalfway = normalize(toSun + viewDirection);
		vec3 hairPrimary = toLinear(hairHighlightColor.rgb) * (hairHighlightColor.w * readHairStrand(hairStrandTangent, normal, hairHalfway, hairHighlightShape.y + hairShiftNoise, hairHighlightShape.x));
		vec3 hairSecondary = toLinear(hairHighlightSecondaryColor.rgb) * (hairHighlightSecondaryColor.w * readHairStrand(hairStrandTangent, normal, hairHalfway, hairHighlightShape.w + hairShiftNoise, hairHighlightShape.z));
		float hairEnergyScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
		lighting.specular += (hairPrimary + hairSecondary) * readLightColor(sunLightColor, lightColorUsage.z) * directOcclusion * sunLevel * hairEnergyScale;
	}
	lighting.rim = vec3(0.0);
	if (TOON_USES_RIM) {
		float rimTerm = pow(1.0 - clamp(dot(normal, viewDirection), 0.0, 1.0), rimLight.a);
		float edgeWidth = max(fwidth(rimTerm), 0.0001);
		float rim = mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, rimTerm), rimTerm, rimShape.x);
		lighting.rim = rimLight.rgb * mix(vec3(1.0), sunLightColor, lightColorUsage.w) * rim * mix(1.0, sunLevel, rimShape.y);
	}
	if (TOON_USES_SHADE_RIM) {
		float shadeRimTerm = pow(1.0 - clamp(dot(normal, viewDirection), 0.0, 1.0), shadeRimLight.a);
		float edgeWidth = max(fwidth(shadeRimTerm), 0.0001);
		float shadeRim = mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, shadeRimTerm), shadeRimTerm, rimShape.x);
		lighting.rim += shadeRimLight.rgb * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.x) * clamp(shadeRim - (sunCosine * 0.5 + 0.5), 0.0, 1.0);
	}
	lighting.shadow = shadow;
	lighting.sunLevel = sunLevel;
	return lighting;
}
void main() {
	ToonSurface surface = readSurface();
	applySurface(surface);
	// 알파 시험. (alphaCutoff 를 준 그리기의 몸만 버리기 문을 가진다, 그 밖은 TOON_NO_ALPHA_TEST 로 문이 없어 이른 깊이 시험이 그대로 걸린다, 유니티 URP 의 _ALPHATEST_ON 변형)
#ifndef TOON_NO_ALPHA_TEST
	if (alphaCutoff > 0.0 && surface.alpha < alphaCutoff) {
		discard;
	}
#endif
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 tintLinear = toLinear(tintColor.rgb);
	vec3 albedo = tintAmount < 0.0 ? surface.baseColor * tintLinear : mix(surface.baseColor, tintLinear, tintAmount);
#else
	vec3 tintedColor = tintAmount < 0.0 ? surface.baseColor * tintColor.rgb : mix(surface.baseColor, tintColor.rgb, tintAmount);
	vec3 albedo = toLinear(tintedColor);
#endif
	vec3 emission = surface.emission + albedo * surface.glow * glowScale;
	vec3 color;
	if (surface.isUnlit) {
		color = albedo + emission;
	}
	else {
		ToonLighting lighting = readLighting(surface);
		applyLight(surface, lighting);
		if (TOON_USES_SHADE_COLOR_TEXTURE) {
			// 그늘 색 텍스처: 그늘 쪽 바탕색을 multiply 면 바탕색 x 텍셀, replace 면 텍셀로 두고 해를 받는 몫으로 섞는다. (유니티 툰 셰이더 Shade Map, 길티기어 Xrd 틴트 텍스처, lilToon 그늘 색 텍스처)
			// mix(그늘, 바탕, 몫) 과 같은 값을 바탕 쪽에서 섞어 몫이 1 인 밝은 면은 바탕색 그대로다.
			vec3 shadeAlbedo = surfaceSettings.w > 0.5 ? shadeColorTexel : albedo * shadeColorTexel;
			albedo = mix(albedo, shadeAlbedo, 1.0 - lighting.sunLevel);
		}
		float diffuseScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
		// 밝기 바닥: 확산 몫을 바탕색 x minimumBrightness 아래로 내리지 않는다. (lilToon 의 明るさの下限, 유니티 툰 셰이더의 최소 밝기와 같은 뜻, 0 이면 그대로)
		color = max(albedo * lighting.irradiance * diffuseScale, albedo * surfaceSettings.y) + lighting.specular * surface.specularMask + lighting.rim * surface.rimMask + emission;
	}
	// 보기 노멀과 해 빛색은 매캡과 천사 고리가 켜진 때만 쓰니 그 갈래 안에서 셈한다. (끄면 모든 화소가 셈하던 노멀 정규화와 빛 제한을 건너뜀, 값은 같다)
	if (TOON_USES_MATCAP) {
		vec3 viewNormal = normalize(viewRotation * surface.normal);
		vec3 sunLightColor = readLimitedDirectionalColor(sunColor);
#ifdef VANILLA_COLOR_SPACE_LINEAR
		vec3 matcap = texture(matcapTexture, vec2(viewNormal.x * 0.5 + 0.5, 0.5 - viewNormal.y * 0.5)).rgb * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);
#else
		vec3 matcap = toLinear(texture(matcapTexture, vec2(viewNormal.x * 0.5 + 0.5, 0.5 - viewNormal.y * 0.5)).rgb) * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);
#endif
		float matcapAmount = matcapSettings.y * surface.matcapMask;
		color = matcapSettings.z > 0.5 ? color + matcap * matcapAmount : color * mix(vec3(1.0), matcap, matcapAmount);
	}
	if (TOON_USES_ANGEL_RING) {
		vec3 viewNormal = normalize(viewRotation * surface.normal);
		vec3 sunLightColor = readLimitedDirectionalColor(sunColor);
		vec2 ringOffset = mix(viewNormal, vec3(0.0, 0.0, 1.0), angelRingSettings.y).xy * 0.5;
		vec2 ringNormal = vec2(ringOffset.x * cameraRoll.x + ringOffset.y * cameraRoll.y, ringOffset.y * cameraRoll.x - ringOffset.x * cameraRoll.y) + 0.5;
		vec2 ringUv = vec2(ringNormal.x, 1.0 - mix(1.0 - surface.uv1.y, ringNormal.y, angelRingSettings.z));
		vec4 ring = texture(angelRingTexture, ringUv);
#ifdef VANILLA_COLOR_SPACE_LINEAR
		vec3 ringColor = ring.rgb * angelRingColor * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.z);
#else
		vec3 ringColor = toLinear(ring.rgb) * angelRingColor * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.z);
#endif
		color = angelRingSettings.w > 0.5 ? color * (1.0 - ring.a) + ringColor * ring.a : color + ringColor;
	}
	float opacity = surface.alpha;
	if (softEdge > 0.0) {
		opacity *= pow(abs(dot(surface.normal, surface.viewDirection)), softEdge);
	}
	vec3 outputColor = toOutput(color * colorScale);
	if (premultipliedOutput > 0.5) {
		outputColor *= opacity;
	}
	fragmentColor = vec4(outputColor, opacity);
}
";

/// 바깥선 껍데기를 그리는 셰이더. (껍데기는 뒷면만 그려 몸 둘레에 테로 보인다)
const OUTLINE_VERTEX_BODY: &str = "layout(std140) uniform ToonDrawOutline {
	vec4 outlineColor;
	vec3 outlineLightColor;
	float outlineWidthScale;
	float outlineOffsetZ;
	float alpha;
	float premultipliedOutput;
};
out float outlineTint;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	mat4 objectMatrix = vertex.modelMatrix * readSkinMatrix();
	vec3 basePosition = (objectMatrix * vec4(vertex.localPosition, 1.0)).xyz;
	vec3 offset = mat3(objectMatrix) * vertex.localNormal;
	float scale = outlineWidthScale;
	if (outlineDistanceScale.x > 0.0 && cameraPosition.w > 0.5) {
		scale *= clamp(distance(cameraPosition.xyz, basePosition) / outlineDistanceScale.x, outlineDistanceScale.y, outlineDistanceScale.z);
	}
	if (outlineFadeDistance.y > outlineFadeDistance.x && cameraPosition.w > 0.5) {
		scale *= smoothstep(outlineFadeDistance.y, outlineFadeDistance.x, distance(cameraPosition.xyz, vertex.modelMatrix[3].xyz));
	}
	vec3 position = basePosition + offset * scale;
	vec3 awayFromCamera = cameraPosition.w > 0.5 ? normalize(position - cameraPosition.xyz) : cameraForward;
	outlineTint = vertex.tint.a;
	gl_Position = viewProjectionMatrix * vec4(position + awayFromCamera * outlineOffsetZ, 1.0);
}
";

const OUTLINE_FRAGMENT_SHADER: &str = concat!("#version 300 es
precision highp float;
", frame_block_chunk!(), "in float outlineTint;
layout(std140) uniform ToonDrawOutline {
	vec4 outlineColor;
	vec3 outlineLightColor;
	float outlineWidthScale;
	float outlineOffsetZ;
	float alpha;
	float premultipliedOutput;
};
out vec4 fragmentColor;
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toLinear(vec3 color) {
	vec3 value = max(color, vec3(0.0));
	return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}
#endif
void main() {
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 color = (hdrOutput > 0.5 ? toLinear(outlineColor.rgb) : outlineColor.rgb) * outlineLightColor;
#else
	vec3 color = (hdrOutput > 0.5 ? pow(outlineColor.rgb, vec3(2.2)) : outlineColor.rgb) * outlineLightColor;
#endif
	float outputAlpha = outlineColor.a * alpha * outlineTint;
	if (premultipliedOutput > 0.5) {
		color *= outputAlpha;
	}
	fragmentColor = vec4(color, outputAlpha);
}
");

/// 그림자 깊이를 그리는 셰이더.
const DEPTH_VERTEX_BODY: &str = "void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	gl_Position = viewProjectionMatrix * vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);
}
";

const DEPTH_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
void main() {
}
";

/// 알파 시험(alpha_cutoff > 0) 그리기의 그림자 깊이 셰이더. (유니티 URP ShadowCaster 의 _ALPHATEST_ON 변형 꼴, 렌더러가 그런 그리기를 처음 만날 때 짓는다, 원본 DEPTH_ALPHA_TEST_VERTEX_BODY)
/// - 몸 조각 셰이더의 readSurface 와 같은 불투명도(alpha x 틴트 알파 x 정점과 인스턴스 틴트 알파 x 바탕 텍스처 알파, 상자 투영이면 상자 UV)를 alphaCutoff 로 버린다.
/// - 머티리얼 표면 조각(applySurface)이 바꾼 알파는 들지 않는다. (조각은 몸의 표면 구조 전부를 읽어 그림자 깊이에서 돌리지 않는다)
const DEPTH_ALPHA_TEST_VERTEX_BODY: &str = "out vec3 localPosition;
out vec2 surfaceUv;
out float surfaceTintAlpha;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	localPosition = vertex.localPosition;
	surfaceUv = vertex.uv;
	surfaceTintAlpha = vertex.tint.a;
	gl_Position = viewProjectionMatrix * vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);
}
";

const DEPTH_ALPHA_TEST_FRAGMENT_SHADER: &str = concat!("#version 300 es
precision highp float;
in vec3 localPosition;
in vec2 surfaceUv;
in float surfaceTintAlpha;
", material_block_chunk!(), "uniform sampler2D baseColorTexture;
void main() {
	float opacity = alpha * tintColor.a * surfaceTintAlpha;
	if (textureEnabled.x > 0.5) {
		vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
		if (normalSettings.z > 0.0) {
			vec3 localFace = abs(cross(dFdx(localPosition), dFdy(localPosition)));
			localFace += vec3(0.002, 0.001, 0.0) * (localFace.x + localFace.y + localFace.z);
			vec2 boxUv = localFace.x >= localFace.y && localFace.x >= localFace.z ? localPosition.zy : (localFace.y >= localFace.z ? localPosition.xz : localPosition.xy);
			uv = boxUv * normalSettings.z * uvTransform.zw + uvTransform.xy;
		}
		opacity *= texture(baseColorTexture, uv).a;
	}
	if (opacity < alphaCutoff) {
		discard;
	}
}
");

//==============================================================================
/// 세 프로그램과 알파 시험 그림자 깊이의 소스와 어트리뷰트 자리. (compose_toon_program_sources 의 결과)
///
/// # 예제
/// 머티리얼 조각과 사용자 인스턴스 어트리뷰트가 든 소스 짓기
/// ```rust
/// use vanilla::{compose_toon_program_sources, ColorSpace, ToonInstanceLayout, ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks {
/// 	name: String::from("pulse"),
/// 	uniform_chunk: String::from("uniform float pulse;\n"),
/// 	surface_chunk: String::from("void applySurface(inout ToonSurface surface) {\n\tsurface.emission += vec3(pulse);\n}\n"),
/// 	..ToonMaterialChunks::default()
/// });
/// let instance_layout = ToonInstanceLayout::new(&[("instanceOffset", 3)]).unwrap();
/// let sources = compose_toon_program_sources(Some(&material), Some(&instance_layout), false, ColorSpace::Gamma, &[], false);
/// assert!(sources.solid_fragment_shader.contains("uniform float pulse;"));
/// let linear_sources = compose_toon_program_sources(Some(&material), Some(&instance_layout), true, ColorSpace::Linear, &[], false);
/// assert!(linear_sources.solid_fragment_shader.starts_with("#version 300 es\n#define VANILLA_COLOR_SPACE_LINEAR 1\n#define TOON_AMBIENT_OCCLUSION\n"));
/// assert!(sources.solid_vertex_shader.contains("in vec3 instanceOffset;"));
/// assert!(sources.attribute_locations.iter().any(|(name, _)| name == "instanceOffset"));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ToonProgramSources {
	/// 몸 정점 셰이더.
	pub solid_vertex_shader: String,
	/// 몸 조각 셰이더.
	pub solid_fragment_shader: String,
	/// 바깥선 껍데기 정점 셰이더.
	pub outline_vertex_shader: String,
	/// 바깥선 껍데기 조각 셰이더.
	pub outline_fragment_shader: String,
	/// 그림자 깊이 정점 셰이더.
	pub depth_vertex_shader: String,
	/// 그림자 깊이 조각 셰이더.
	pub depth_fragment_shader: String,
	/// 알파 시험 그림자 깊이 정점 셰이더. (alpha_cutoff 를 준 그리기의 그림자 깊이)
	pub depth_alpha_test_vertex_shader: String,
	/// 알파 시험 그림자 깊이 조각 셰이더.
	pub depth_alpha_test_fragment_shader: String,
	/// 어트리뷰트 이름과 자리. (TOON_ATTRIBUTE_LOCATIONS 에 인스턴스 꼴의 사용자 어트리뷰트를 더한 것)
	pub attribute_locations: Vec<(String, u32)>,
}

//==============================================================================
/// 머티리얼과 인스턴스 꼴로 세 프로그램의 소스 짓기. (둘 다 None 이면 기본 프로그램)
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `instance_layout`: 사용자 어트리뷰트를 선언할 인스턴스 꼴. (None 이면 없음)
/// - `is_ambient_occlusion`: 몸 조각 셰이더에 TOON_AMBIENT_OCCLUSION 을 정의해 모서리 어둠 텍스처를 바탕빛에 곱할지. (원본 기본 false)
/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, Linear 면 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다)
/// - `disabled_features`: 몸 조각 셰이더에서 컴파일 때 지울 기능 갈래. (baseTexture, emissiveTexture, decalTexture, matcap, angelRing, rampTexture, shadeStops, rim, shadeRim, shadow, intensityLimit, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, pointSpot, pointDecay, pointRange, alphaTest, pointLights, specular 가운데, 원본 기본은 없음, 지운 갈래를 그리기 때 켜면 그 갈래는 그려지지 않는다. 렌더러는 그리기가 쓰지 않는 갈래를 스스로 알아 넘긴다)
/// - `is_morphed`: 세 정점 셰이더에 모프 타깃(TOON_MORPH_GLSL)을 넣을지. (원본 기본 false 면 소스가 모프를 넣기 전과 바이트까지 같다, 렌더러는 모프 가중치를 쓰는 그리기만 참으로 짓는다)
///
/// # 돌려줌
/// 세 프로그램의 소스와 어트리뷰트 자리. (ToonProgramSources)
///
/// # Panics
/// disabled_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
pub fn compose_toon_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool) -> ToonProgramSources {
	compose_toon_base_program_sources(material.map(|material| material.get_material_base()), instance_layout, is_ambient_occlusion, color_space, disabled_features, is_morphed)
}

//==============================================================================
/// 툰 프로그램 소스 짓기의 몸. (재질 바탕의 셰이더 조각으로, compose_toon_program_sources 와 툰 셰이더가 같이 쓴다)
//==============================================================================
fn compose_toon_base_program_sources(material: Option<&MaterialBase>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool) -> ToonProgramSources {
	let mut fragment_defines = String::from(if is_ambient_occlusion { "#define TOON_AMBIENT_OCCLUSION\n" } else { "" });
	for feature in disabled_features {
		let Some((_, define_name)) = TOON_FEATURE_DEFINE_TABLE.iter().find(|(name, _)| name == feature) else {
			panic!("unknown toon shader feature: {}", feature);
		};
		fragment_defines.push_str(&format!("#define {}\n", define_name));
	}
	let pick = |chunk: Option<&str>, fallback: &'static str| -> String {
		match chunk {
			Some(chunk) if !chunk.is_empty() => {
				String::from(chunk)
			}
			_ => {
				String::from(fallback)
			}
		}
	};
	let vertex_chunk = pick(material.map(|material| material.get_vertex_chunk()), DEFAULT_VERTEX_CHUNK);
	let uniform_chunk = material.map(|material| String::from(material.get_uniform_chunk())).unwrap_or_default();
	let surface_chunk = pick(material.map(|material| material.get_surface_chunk()), DEFAULT_SURFACE_CHUNK);
	let light_chunk = pick(material.map(|material| material.get_light_chunk()), DEFAULT_LIGHT_CHUNK);
	let instance_chunk = instance_layout.map(|instance_layout| instance_layout.read_declaration_source()).unwrap_or_default();
	let vertex_struct_chunk = if is_morphed { format!("{}{}", TOON_MORPH_GLSL, MORPH_VERTEX_STRUCT_CHUNK) } else { String::from(VERTEX_STRUCT_CHUNK) };
	let vertex_head = format!("{}{}{}{}{}{}", VERTEX_HEAD_CHUNK, FRAME_BLOCK_CHUNK, VERTEX_COMMON_CHUNK, instance_chunk, vertex_struct_chunk, vertex_chunk);
	let mut attribute_locations: Vec<(String, u32)> = TOON_ATTRIBUTE_LOCATIONS.iter().map(|(name, location)| (String::from(*name), *location)).collect();
	if let Some(instance_layout) = instance_layout {
		for attribute in instance_layout.get_attributes() {
			if let Some(location) = attribute.location {
				attribute_locations.push((attribute.name.clone(), location));
			}
		}
	}
	let solid_fragment_head = if !fragment_defines.is_empty() { SOLID_FRAGMENT_HEAD.replacen("#version 300 es\n", &format!("#version 300 es\n{}", fragment_defines), 1) } else { String::from(SOLID_FRAGMENT_HEAD) };
	ToonProgramSources {
		solid_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, SOLID_VERTEX_BODY), color_space),
		solid_fragment_shader: add_color_space_define(&format!("{}{}{}{}{}", solid_fragment_head, uniform_chunk, surface_chunk, light_chunk, SOLID_FRAGMENT_BODY), color_space),
		outline_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, OUTLINE_VERTEX_BODY), color_space),
		outline_fragment_shader: add_color_space_define(OUTLINE_FRAGMENT_SHADER, color_space),
		depth_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, DEPTH_VERTEX_BODY), color_space),
		depth_fragment_shader: add_color_space_define(DEPTH_FRAGMENT_SHADER, color_space),
		depth_alpha_test_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, DEPTH_ALPHA_TEST_VERTEX_BODY), color_space),
		depth_alpha_test_fragment_shader: add_color_space_define(DEPTH_ALPHA_TEST_FRAGMENT_SHADER, color_space),
		attribute_locations,
	}
}

//==============================================================================
/// 툰 셰이더의 패스 하나 소스 짓기. (원본 composeToonShaderSources, TOON_SHADER 의 소스 짓기, Shader::read_program_sources 가 푼 요청)
/// - 몸 패스는 두 마스크가 모든 갈래를 켰으면 기본 몸이고, 아니면 꺼진 갈래를 지운 몸이다. 바깥선과 그림자 깊이는 갈래를 지우지 않는다.
//==============================================================================
fn compose_toon_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	let disabled_features: Vec<&str> = match (request.pass, request.material_keyword_mask) {
		(Some(ShaderPass::Forward), Some(material_keyword_mask)) => {
			let scene_keyword_mask = request.scene_keyword_mask.unwrap_or(TOON_LIGHT_FEATURE_ALL);
			if is_full_feature_mask(material_keyword_mask, scene_keyword_mask) { Vec::new() } else { ToonRenderer::read_disabled_features(material_keyword_mask, scene_keyword_mask) }
		}
		_ => {
			Vec::new()
		}
	};
	let color_space = request.color_space.unwrap_or_else(read_engine_color_space);
	let sources = compose_toon_base_program_sources(request.material, request.instance_layout, request.is_ambient_occlusion, color_space, &disabled_features, request.is_morphed);
	let (vertex_shader, fragment_shader) = match request.pass? {
		ShaderPass::Forward => {
			(sources.solid_vertex_shader, sources.solid_fragment_shader)
		}
		ShaderPass::Outline => {
			(sources.outline_vertex_shader, sources.outline_fragment_shader)
		}
		ShaderPass::ShadowCaster if request.is_alpha_tested => {
			(sources.depth_alpha_test_vertex_shader, sources.depth_alpha_test_fragment_shader)
		}
		ShaderPass::ShadowCaster => {
			(sources.depth_vertex_shader, sources.depth_fragment_shader)
		}
		_ => {
			return None;
		}
	};
	Some(ShaderPassSources { vertex_shader, fragment_shader, attribute_locations: sources.attribute_locations })
}

//==============================================================================
/// GPU 에 올린 모형.
///
/// # 예제
/// 부품 둘을 한 모형으로 올리고 다 쓰면 지우기
/// ```rust,no_run
/// use vanilla::{create_box_geometry, create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions, ToonRenderer};
///
/// fn upload_mesh(gl: &vanilla::GlContext, renderer: &ToonRenderer) {
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#d06060", ToonPartOptions::default());
/// 	builder.add_part(&create_sphere_geometry(0.4, 16, 12, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.9, 0.0), "#f0c8a0", ToonPartOptions::default());
/// 	if let Some(mesh) = renderer.create_mesh(gl, &builder.read_arrays()) {
/// 		let (center, radius) = mesh.get_bounding_sphere();
/// 		let (body_index_count, outline_index_count) = mesh.get_index_counts();
/// 		println!("{:?} {} {} {} {}", center, radius, body_index_count, outline_index_count, mesh.has_outline());
/// 		renderer.delete_mesh(gl, mesh);
/// 	}
/// }
/// ```
//==============================================================================
pub struct ToonMesh {
	mesh_id: u64,
	body_vertex_array: GlVertexArray,
	body_index_count: i32,
	outline_vertex_array: Option<GlVertexArray>,
	outline_index_count: i32,
	instance_buffer: GlBuffer,
	buffer_list: Vec<GlBuffer>,
	is_skinned: bool,
	has_uv: bool,
	has_second_uv: bool,
	bounding_center: [f64; 3],
	bounding_radius: f64,
	vertex_buffer: GlBuffer,
	/// 몸 꼭짓점 버퍼의 사본. (update_mesh_normals 를 처음 부를 때만 GPU 에서 한 번 읽어 둔다, 그 전에는 None, delete_mesh 가 모형과 함께 버린다)
	vertex_data_copy: RefCell<Option<Vec<f32>>>,
	skin_buffer: Option<GlBuffer>,
	uv_buffer: Option<GlBuffer>,
	body_index_buffer: GlBuffer,
	outline_buffer: Option<GlBuffer>,
	outline_skin_buffer: Option<GlBuffer>,
	outline_index_buffer: Option<GlBuffer>,
	/// 몸의 모프 타깃 텍스처. (모프 타깃이 없으면 None)
	morph: Option<ToonMorphTexture>,
	/// 바깥선 껍데기의 모프 타깃 텍스처. (같은 꼴, 타깃 차례는 몸과 같다, 없으면 None)
	outline_morph: Option<ToonMorphTexture>,
	/// 모프 타깃 이름. (타깃 차례, get_morph_target_index 가 찾는다)
	morph_target_names: Vec<String>,
	/// 꼴에 morph_weights 를 주지 않은 그리기의 가중치. (타깃 차례, GLB 의 mesh.weights, 고치면 그 뒤 그리기에 걸린다)
	morph_weights: Vec<f32>,
}

//==============================================================================
/// 모형의 모프 타깃 텍스처. (원본 mesh.morph 와 mesh.outlineMorph 의 { texture, textureWidth, rowsPerTarget, firstVertex, vertexCount, targetCount })
/// - SkinnedModel::build_morph_texel_data 의 꼴이다. (RGBA32F, 가까운 텍셀, 높이는 rows_per_target x 2 x target_count)
/// - 델타가 든 꼭짓점 범위(first_vertex 부터 vertex_count 개)만 담는다. 셰이더(TOON_MORPH_GLSL)가 그 밖의 꼭짓점은 건너뛴다.
///
/// # 예제
/// 모형의 모프 텍스처 크기 보기
/// ```rust,no_run
/// use vanilla::ToonMesh;
///
/// fn describe_morph(mesh: &ToonMesh) {
/// 	if let Some(morph) = mesh.get_morph() {
/// 		println!("{} targets, vertices {}..{}, {} x {}", morph.target_count, morph.first_vertex, morph.first_vertex + morph.vertex_count, morph.texture_width, morph.rows_per_target * 2 * morph.target_count);
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonMorphTexture {
	/// 실수 텍스처.
	pub texture: GlTexture,
	/// 텍스처 너비. (꼭짓점 수를 1 ~ 2048 로 자른 값)
	pub texture_width: usize,
	/// 타깃 하나의 위치(또는 노멀) 블록의 행 수.
	pub rows_per_target: usize,
	/// 델타가 든 첫 꼭짓점.
	pub first_vertex: usize,
	/// 델타가 든 꼭짓점 수.
	pub vertex_count: usize,
	/// 올린 타깃 수. (TOON_MAXIMUM_MORPH_TARGETS 까지)
	pub target_count: usize,
}

impl ToonMesh {
	//==============================================================================
	/// 뼈대로 움직이는 모형인지.
	///
	/// # 돌려줌
	/// 뼈대(skin_data)가 있으면 true.
	//==============================================================================
	pub fn is_skinned(&self) -> bool {
		self.is_skinned
	}

	//==============================================================================
	/// 텍스처 좌표가 있는지.
	///
	/// # 돌려줌
	/// 꼭짓점마다 UV 가 있으면 true.
	//==============================================================================
	pub fn has_uv(&self) -> bool {
		self.has_uv
	}

	//==============================================================================
	/// 경계 구. (모형 좌표의 가운데와 반지름, 뼈대 모형은 쉬는 자세의 1.5 배)
	///
	/// # 돌려줌
	/// (모형 좌표의 가운데 [x, y, z], 반지름)
	//==============================================================================
	pub fn get_bounding_sphere(&self) -> ([f64; 3], f64) {
		(self.bounding_center, self.bounding_radius)
	}

	//==============================================================================
	/// 몸과 바깥선 껍데기의 꼭짓점 번호 수.
	///
	/// # 돌려줌
	/// (몸의 꼭짓점 번호 수, 바깥선 껍데기의 꼭짓점 번호 수)
	//==============================================================================
	pub fn get_index_counts(&self) -> (usize, usize) {
		(self.body_index_count as usize, self.outline_index_count as usize)
	}

	//==============================================================================
	/// 바깥선 껍데기가 있는지.
	///
	/// # 돌려줌
	/// 바깥선 껍데기가 있으면 true.
	//==============================================================================
	pub fn has_outline(&self) -> bool {
		self.outline_vertex_array.is_some()
	}

	//==============================================================================
	/// 모프 타깃 이름. (원본 mesh.morphTargetNames, 타깃 차례, 모프 타깃이 없으면 빈 것)
	///
	/// # 돌려줌
	/// 타깃 차례의 이름. (TOON_MAXIMUM_MORPH_TARGETS 개까지)
	//==============================================================================
	pub fn get_morph_target_names(&self) -> &[String] {
		&self.morph_target_names
	}

	//==============================================================================
	/// 모형의 기본 모프 가중치. (원본 mesh.morphWeights, 꼴에 morph_weights 를 주지 않은 그리기가 쓴다, 처음은 GLB 의 mesh.weights)
	///
	/// # 돌려줌
	/// 타깃 차례의 가중치.
	//==============================================================================
	pub fn get_morph_weights(&self) -> &[f32] {
		&self.morph_weights
	}

	//==============================================================================
	/// 모형의 기본 모프 가중치 고치기. (원본 mesh.morphWeights 칸 쓰기, 고치면 그 뒤 그리기에 걸린다)
	///
	/// # 돌려줌
	/// 타깃 차례의 가중치. (고칠 수 있는 것)
	///
	/// # 예제
	/// 이름으로 찾은 타깃의 기본 가중치를 1 로
	/// ```rust,no_run
	/// use vanilla::{ToonMesh, ToonRenderer};
	///
	/// fn smile(renderer: &ToonRenderer, mesh: &mut ToonMesh) {
	/// 	if let Some(target_index) = renderer.get_morph_target_index(mesh, "happy") {
	/// 		mesh.get_morph_weights_mut()[target_index] = 1.0;
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn get_morph_weights_mut(&mut self) -> &mut [f32] {
		&mut self.morph_weights
	}

	//==============================================================================
	/// 몸의 모프 타깃 텍스처. (원본 mesh.morph)
	///
	/// # 돌려줌
	/// 모프 타깃 텍스처. (모프 타깃이 없거나 텍스처를 올리지 못했으면 None)
	//==============================================================================
	pub fn get_morph(&self) -> Option<&ToonMorphTexture> {
		self.morph.as_ref()
	}

	//==============================================================================
	/// 바깥선 껍데기의 모프 타깃 텍스처. (원본 mesh.outlineMorph)
	///
	/// # 돌려줌
	/// 모프 타깃 텍스처. (껍데기나 껍데기 모프 타깃이 없으면 None)
	//==============================================================================
	pub fn get_outline_morph(&self) -> Option<&ToonMorphTexture> {
		self.outline_morph.as_ref()
	}

	//==============================================================================
	/// 몸의 버텍스 어레이와 번호 수. (화면 공간 바깥선이 같은 모형을 한 번 더 그릴 때)
	//==============================================================================
	pub(crate) fn get_body(&self) -> (GlVertexArray, i32) {
		(self.body_vertex_array, self.body_index_count)
	}

	//==============================================================================
	/// 인스턴스 버퍼. (행렬 16, 틴트 4 씩)
	//==============================================================================
	pub(crate) fn get_instance_buffer(&self) -> GlBuffer {
		self.instance_buffer
	}

	//==============================================================================
	/// 모형 번호 반환. (지을 때마다 새 번호, 그림자 캐시가 드리우개의 모형을 견준다)
	//==============================================================================
	pub(crate) fn get_mesh_id(&self) -> u64 {
		self.mesh_id
	}
}

//==============================================================================
/// 영구 인스턴스 버퍼. (create_instance_buffer 의 결과, 모형마다 함께 묶은 버텍스 어레이를 처음 그릴 때 지어 둔다)
///
/// # 예제
/// 나무 아홉 그루의 행렬과 틴트를 한 번 올리기
/// ```rust,no_run
/// use vanilla::{Matrix4, ToonBufferUsage, ToonDrawOptions, ToonMesh, ToonRenderer};
///
/// fn draw_trees(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_projection_matrix: &Matrix4) -> Result<(), String> {
/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)])?;
/// 	let mut data: Vec<f32> = Vec::new();
/// 	for index in 0..9 {
/// 		let model_matrix = Matrix4::create_translation((index % 3) as f64 - 1.0, 0.0, (index / 3) as f64 - 1.0);
/// 		data.extend_from_slice(model_matrix.get_elements());
/// 		data.extend_from_slice(&[1.0, 1.0 - index as f32 * 0.05, 1.0, 1.0]);
/// 	}
/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static)?;
/// 	renderer.begin_frame(gl, view_projection_matrix);
/// 	renderer.draw_mesh_instance_buffer(gl, mesh, &instance_buffer, instance_buffer.get_instance_count(), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	renderer.delete_instance_buffer(gl, instance_buffer);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct ToonInstanceBuffer {
	layout: ToonInstanceLayout,
	buffer: GlBuffer,
	usage: u32,
	float_count: Cell<usize>,
	vertex_array_list: RefCell<Vec<(u64, GlVertexArray, Option<GlVertexArray>)>>,
	id: u64,
	generation: Cell<u64>,
	bounds: Cell<Option<ToonInstanceBounds>>,
	data: RefCell<Option<Vec<f32>>>,
}

// 인스턴스 버퍼마다 다른 번호를 주는 셈. (그림자 캐시가 버퍼를 알아본다, 지우고 다시 지은 것이 같은 주소에 와도 다르게 본다)
static NEXT_INSTANCE_BUFFER_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

//==============================================================================
/// 인스턴스 버퍼 전체의 경계. (꼴에 행렬이 있을 때만, 자리들의 상자 가운데와 가장 먼 자리까지의 거리, 가장 큰 크기, 원본 bounds)
/// - 어느 모형으로 그려도 쓰도록 모형의 경계 구는 그릴 때 더한다. (read_instance_buffer_sphere)
///
/// # 예제
/// 경계 값 만들기
/// ```rust
/// use vanilla::ToonInstanceBounds;
///
/// let bounds = ToonInstanceBounds { center: [0.0, 1.0, 0.0], radius: 5.0, scale: 2.0 };
/// assert_eq!(bounds.radius, 5.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]

pub struct ToonInstanceBounds {
	/// 자리들의 상자 가운데.
	pub center: [f64; 3],
	/// 가운데에서 가장 먼 자리까지의 거리.
	pub radius: f64,
	/// 인스턴스 행렬의 가장 큰 크기.
	pub scale: f64,
}

//==============================================================================
/// 인스턴스 버퍼 전체의 경계 셈. (원본 readInstanceBounds)
///
/// # 인자
/// - `instance_layout`: 버퍼의 인스턴스 꼴.
/// - `data`: 꼴의 수 개수씩 인스턴스를 이어 담은 수.
///
/// # 돌려줌
/// 경계. 행렬이 없거나 인스턴스가 없으면 None.
//==============================================================================
fn read_instance_bounds(instance_layout: &ToonInstanceLayout, data: &[f32]) -> Option<ToonInstanceBounds> {
	if !instance_layout.has_matrix() {
		return None;
	}
	let float_count = instance_layout.get_float_count();
	let instance_count = data.len() / float_count.max(1);
	if instance_count == 0 {
		return None;
	}
	let matrix_offset = instance_layout.get_attributes().iter().find(|attribute| attribute.name == TOON_INSTANCE_MATRIX_NAME).map(|attribute| attribute.offset).unwrap_or(0);
	let mut minimum = [f64::INFINITY; 3];
	let mut maximum = [f64::NEG_INFINITY; 3];
	let mut scale = 0.0f64;
	for instance_index in 0..instance_count {
		let offset = instance_index * float_count + matrix_offset;
		for axis in 0..3 {
			let value = data[offset + 12 + axis] as f64;
			minimum[axis] = minimum[axis].min(value);
			maximum[axis] = maximum[axis].max(value);
		}
		scale = scale.max(read_maximum_scale_of(&data[offset..offset + 16]));
	}
	let center = [(minimum[0] + maximum[0]) * 0.5, (minimum[1] + maximum[1]) * 0.5, (minimum[2] + maximum[2]) * 0.5];
	let mut radius = 0.0f64;
	for instance_index in 0..instance_count {
		let offset = instance_index * float_count + matrix_offset;
		radius = radius.max(crate::base::trigonometry::hypot_list(&[data[offset + 12] as f64 - center[0], data[offset + 13] as f64 - center[1], data[offset + 14] as f64 - center[2]]));
	}
	Some(ToonInstanceBounds { center, radius, scale })
}

//==============================================================================
/// 모형을 인스턴스 버퍼로 그릴 때의 월드 경계 구. (버퍼의 경계에 모형의 경계 구를 가장 큰 크기로 더한 것, 걸러도 빠지는 화소가 없다, 원본 readInstanceBufferSphere)
///
/// # 인자
/// - `mesh`: ToonRenderer::create_mesh 의 결과.
/// - `instance_buffer`: create_instance_buffer 의 결과.
///
/// # 돌려줌
/// [x, y, z, 반지름]. 꼴에 행렬이 없어 경계를 모르면 None.
//==============================================================================
pub fn read_instance_buffer_sphere(mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer) -> Option<[f64; 4]> {
	let bounds = instance_buffer.bounds.get()?;
	let (center, bounding_radius) = mesh.get_bounding_sphere();
	let mesh_reach = crate::base::trigonometry::hypot_list(&center) + bounding_radius;
	Some([bounds.center[0], bounds.center[1], bounds.center[2], bounds.radius + bounds.scale * mesh_reach])
}

//==============================================================================
/// 구가 절두체 안에 드는지. (extract_frustum_planes 의 면 여섯, 원본 isSphereInFrustum)
///
/// # 인자
/// - `frustum_planes`: extract_frustum_planes 의 결과.
/// - `sphere`: [x, y, z, 반지름].
///
/// # 돌려줌
/// 절두체 안에 들거나 걸치면 true.
//==============================================================================
pub fn is_sphere_in_frustum(frustum_planes: &[[f64; 4]; 6], sphere: &[f64; 4]) -> bool {
	frustum_planes.iter().all(|plane| plane[0] * sphere[0] + plane[1] * sphere[1] + plane[2] * sphere[2] + plane[3] >= -sphere[3])
}

impl ToonInstanceBuffer {
	//==============================================================================
	/// 인스턴스 꼴 반환.
	///
	/// # 돌려줌
	/// 버퍼의 인스턴스 꼴.
	//==============================================================================
	pub fn get_layout(&self) -> &ToonInstanceLayout {
		&self.layout
	}

	//==============================================================================
	/// 담은 수 개수.
	///
	/// # 돌려줌
	/// 담은 수 개수.
	//==============================================================================
	pub fn get_float_count(&self) -> usize {
		self.float_count.get()
	}

	//==============================================================================
	/// 담은 인스턴스 수. (수 개수를 꼴의 수 개수로 나눈 것)
	///
	/// # 돌려줌
	/// 담은 인스턴스 수.
	//==============================================================================
	pub fn get_instance_count(&self) -> usize {
		self.float_count.get() / self.layout.get_float_count().max(1)
	}

	//==============================================================================
	/// 버퍼 번호. (버퍼마다 다르다, 그림자 캐시가 버퍼를 알아본다)
	///
	/// # 돌려줌
	/// 버퍼 번호.
	//==============================================================================
	pub fn get_id(&self) -> u64 {
		self.id
	}

	//==============================================================================
	/// 고친 횟수. (update_instance_buffer 와 update_instance_buffer_range 마다 1 씩 는다, 그림자 캐시가 버퍼 바뀜을 안다)
	///
	/// # 돌려줌
	/// 고친 횟수.
	//==============================================================================
	pub fn get_generation(&self) -> u64 {
		self.generation.get()
	}

	//==============================================================================
	/// 버퍼 전체의 경계. (꼴에 행렬이 있을 때만)
	///
	/// # 돌려줌
	/// 경계. 행렬이 없거나 인스턴스가 없으면 None.
	//==============================================================================
	pub fn get_bounds(&self) -> Option<ToonInstanceBounds> {
		self.bounds.get()
	}

	//==============================================================================
	/// 경계를 다시 셀 사본. (꼴에 행렬이 있을 때만, 고치지 않는다)
	///
	/// # 돌려줌
	/// 수 사본. 행렬이 없으면 None.
	//==============================================================================
	pub fn get_data(&self) -> Option<std::cell::Ref<'_, [f32]>> {
		std::cell::Ref::filter_map(self.data.borrow(), |data| data.as_deref()).ok()
	}

	//==============================================================================
	/// 모형과 함께 묶은 버텍스 어레이. (몸, 바깥선, 처음 부를 때 지어 담아 둔다, 그리는 길이 모두 이것을 같이 쓰고 다시 올리지 않는다)
	//==============================================================================
	pub(crate) fn read_vertex_arrays(&self, gl: &crate::GlContext, mesh: &ToonMesh) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		if let Some((_, body_vertex_array, outline_vertex_array)) = self.vertex_array_list.borrow().iter().find(|entry| entry.0 == mesh.mesh_id) {
			return Some((*body_vertex_array, *outline_vertex_array));
		}
		unsafe {
			let body_vertex_array = crate::core::glstatecache::create_vertex_array(gl).ok()?;
			crate::core::glstatecache::bind_vertex_array(gl, Some(body_vertex_array));
			ToonRenderer::attach_body_attributes(gl, mesh);
			ToonRenderer::attach_layout_attributes(gl, &self.layout, self.buffer);
			let mut outline_vertex_array = None;
			if mesh.outline_vertex_array.is_some() {
				// 바깥선 쪽을 짓지 못하면 먼저 지은 몸 쪽을 지운다.
				let vertex_array = match crate::core::glstatecache::create_vertex_array(gl) {
					Ok(vertex_array) => {
						vertex_array
					}
					Err(_) => {
						crate::core::glstatecache::bind_vertex_array(gl, None);
						crate::core::glstatecache::delete_vertex_array(gl, body_vertex_array);
						return None;
					}
				};
				crate::core::glstatecache::bind_vertex_array(gl, Some(vertex_array));
				ToonRenderer::attach_outline_attributes(gl, mesh);
				ToonRenderer::attach_layout_attributes(gl, &self.layout, self.buffer);
				outline_vertex_array = Some(vertex_array);
			}
			crate::core::glstatecache::bind_vertex_array(gl, None);
			self.vertex_array_list.borrow_mut().push((mesh.mesh_id, body_vertex_array, outline_vertex_array));
			Some((body_vertex_array, outline_vertex_array))
		}
	}
}

//==============================================================================
/// 텍스처를 지을 때의 꼴. (밉맵, 되풀이, 고르게 읽기, 이방성)
/// - 이방성(anisotropy)은 이 텍스처의 이방성이다. (2 ~ 16, 기본 0 걸지 않음, 밉맵을 짓고 고르게 읽는 텍스처만, 바닥과 길처럼 비스듬히 보는 텍스처에 준다)
///   기기 한도로 자르고, 품질 항목 TextureAnisotropy 가 0(텍스처마다)이면 이 값을, 1(끔)이나 2 ~ 16 이면 품질 값을 쓴다.
///
/// # 예제
/// 2x2 매트캡을 밉맵 없이 가장자리 붙임으로 짓기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{ToonRenderer, ToonTextureOptions};
///
/// fn create_matcap_texture(gl: &vanilla::GlContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
/// 	let pixels = [60, 60, 70, 255, 255, 255, 255, 255, 60, 60, 70, 255, 160, 160, 180, 255];
/// 	renderer.create_texture(gl, 2, 2, &pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: false, ..ToonTextureOptions::default() })
/// }
/// ```
///
/// 바닥 텍스처에 이방성 8 주기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{ToonRenderer, ToonTextureOptions};
///
/// fn create_floor_texture(gl: &vanilla::GlContext, renderer: &ToonRenderer, pixels: &[u8]) -> Result<GlTexture, String> {
/// 	renderer.create_texture(gl, 256, 256, pixels, ToonTextureOptions { anisotropy: 8, ..ToonTextureOptions::default() })
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonTextureOptions {
	/// 밉맵을 지을지. (기본 true)
	pub is_mipmapped: bool,
	/// 되풀이할지. (기본 true, false 면 가장자리 붙임)
	pub is_repeated: bool,
	/// 고르게 읽을지. (기본 true, false 면 가까운 화소)
	pub is_filtered: bool,
	/// 색인지. (기본 true 면 색, false 면 노멀이나 마스크 같은 자료, 선형 색 공간에서만 가른다: 색은 SRGB8_ALPHA8, 자료는 RGBA8, 감마 색 공간은 늘 RGBA)
	pub is_color_data: bool,
	/// 이 텍스처의 이방성. (기본 0 걸지 않음, 2 ~ 16 이 흔하다, 1 이하는 걸지 않음, 기기 한도로 자른다, 원본 options.anisotropy)
	pub anisotropy: i32,
}

impl Default for ToonTextureOptions {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonTextureOptions { is_mipmapped: true, is_repeated: true, is_filtered: true, is_color_data: true, anisotropy: 0 }
	}
}

//==============================================================================
/// 그리기 전에 부르는 콜백. (프로그램, GL, 프로그램 종류, 머티리얼의 유니폼을 쓸 때)
//==============================================================================
pub type ToonBeforeDrawCallback<'a> = &'a dyn Fn(&ShaderProgram, &GlContext, ToonProgramKind);

//==============================================================================
/// 모형 하나를 그릴 때의 꼴.
///
/// # 예제
/// 틴트, 바깥선 색과 굵기, 반투명을 그리기마다 바꾸기
/// ```rust
/// use vanilla::{ToonBlendMode, ToonDrawOptions};
///
/// let options = ToonDrawOptions {
/// 	tint_color: [1.0, 0.6, 0.6, 1.0],
/// 	alpha: 0.5,
/// 	outline_color: Some([0.1, 0.06, 0.08, 1.0]),
/// 	outline_width_scale: 1.5,
/// 	..ToonDrawOptions::default()
/// };
/// assert!(options.has_outline && options.is_culled);
/// assert_eq!(options.blend_mode, ToonBlendMode::Alpha);
/// ```
//==============================================================================
#[derive(Clone, Copy)]
pub struct ToonDrawOptions<'a> {
	/// 틴트 색. ([r, g, b, a] sRGB, 기본 흰색, tint_amount 가 없으면 바탕색에 곱한다, 알파는 불투명도에 곱한다)
	pub tint_color: [f64; 4],
	/// 불투명도. (기본 1, 1 보다 작으면 비치는 것으로 그린다)
	pub alpha: f64,
	/// 본 행렬의 수. (write_skin_pose 가 셈한 것, 본마다 16, None 이면 뼈대로 움직이지 않는다)
	pub joint_matrices: Option<&'a [f32]>,
	/// 바깥선 껍데기를 그릴지. (기본 true)
	pub has_outline: bool,
	/// 화면 밖이면 거를지. (기본 true)
	pub is_culled: bool,
	/// 그림자를 드리울지. (기본 true, ToonDrawQueue::draw_shadows 만 읽는다)
	pub casts_shadow: bool,
	/// 몸을 그릴지. (기본 true, false 면 바깥선만 그린다)
	pub is_body_drawn: bool,
	/// 틴트를 섞는 몫. (0 ~ 1, 주면 틴트를 곱하지 않고 sRGB 로 섞는다, 맞은 번쩍임, 고장 빨강)
	pub tint_amount: Option<f64>,
	/// 꼭짓점 빛남의 배. (기본 1)
	pub glow_scale: f64,
	/// 마지막 선형 색의 배. (기본 1, 거울에 비친 모습을 어둡게)
	pub color_scale: f64,
	/// 빛남 색. ([r, g, b] sRGB, 기본 검정)
	pub emissive_color: [f64; 3],
	/// 빛남 색의 세기. (선형 배, 기본 1)
	pub emissive_intensity: f64,
	/// 바탕색 텍스처. (바탕색에 곱함, 알파는 불투명도에, None 이면 없음)
	pub base_color_texture: Option<GlTexture>,
	/// 빛남 텍스처. (빛남 색에 곱함, None 이면 없음)
	pub emissive_texture: Option<GlTexture>,
	/// UV 옮김과 배. ([u 옮김, v 옮김, u 배, v 배], KHR_texture_transform 의 offset, scale)
	pub uv_transform: [f64; 4],
	/// 데칼 텍스처. (바탕색 위에 알파로 덮는다, 색 = 텍스처 x decal_color, None 이면 없음)
	pub decal_texture: Option<GlTexture>,
	/// 데칼 색. (텍스처에 곱한다, 기본 흰색)
	pub decal_color: [f64; 3],
	/// 데칼이 그 색으로 빛나는 몫. (기본 0)
	pub decal_emission: f64,
	/// 데칼 UV 옮김과 배. ([u 옮김, v 옮김, u 배, v 배], 묶음 그림의 한 칸을 고를 때)
	pub decal_uv_transform: [f64; 4],
	/// 불투명도가 그보다 작은 화소를 버린다. (0 이면 끔, glTF MASK)
	pub alpha_cutoff: f64,
	/// 섞는 방식. (기본 ToonBlendMode::Alpha, Alpha 가 아니면 비치는 것으로 그린다)
	pub blend_mode: ToonBlendMode,
	/// 가장자리를 엷게 하는 지수. (pow(|dot(N, V)|, soft_edge) 를 불투명도에 곱한다, 0 이면 끔, 프레넬 꼴)
	pub soft_edge: f64,
	/// 감기를 뒤집어 그릴지. (None 이면 모형 행렬의 행렬식이 음수일 때 스스로 뒤집는다, 보기 행렬이 거울에 비쳤으면 그것도 더해 뒤집는다)
	pub is_mirrored: Option<bool>,
	/// 몸의 꼭짓점 번호 가운데 그릴 첫 자리. (GLB 재질 범위, 숨긴 부분)
	pub index_start: usize,
	/// 몸의 꼭짓점 번호 가운데 그릴 수. (0 이면 끝까지)
	pub index_count: usize,
	/// 바깥선 껍데기의 꼭짓점 번호 가운데 그릴 첫 자리.
	pub outline_index_start: usize,
	/// 바깥선 껍데기의 꼭짓점 번호 가운데 그릴 수. (0 이면 끝까지)
	pub outline_index_count: usize,
	/// 셰이더 조각을 끼울 머티리얼. (None 이면 기본 프로그램, toonmaterial.rs 머리말)
	pub material: Option<&'a ToonMaterial>,
	/// 머티리얼 텍스처. ([(유니폼 이름, 텍스처)], 유닛 8 부터 TOON_MAXIMUM_MATERIAL_TEXTURES 개까지)
	pub textures: &'a [(&'a str, GlTexture)],
	/// 그리기 전에 부르는 콜백. (프로그램, GL, 프로그램 종류, 머티리얼의 유니폼을 쓸 때)
	pub on_before_draw: Option<ToonBeforeDrawCallback<'a>>,
	/// 그 그리기의 빛 묶음. (None 이면 렌더러의 기본 묶음)
	pub light_set: Option<&'a ToonLightSet>,
	/// 비치는 것의 묶음 번호. (같은 번호는 한 덩어리로 정렬한다, ToonDrawQueue 만 읽는다)
	pub group: Option<u32>,
	/// 묶음의 깊이만 먼저 그릴지. (ToonDrawQueue 만 읽는다)
	pub is_depth_prepassed: bool,
	/// 후처리 뒤 그리기 자리로 보낼지. (기본 false, ToonDrawQueue 만 읽는다, 참이면 장면에서 빠지고 맡긴 ToonPostProcess 의 톤매핑, 블룸, 색 보정 뒤 FXAA 앞에 화면 색으로 그린다, 원본 isDrawnAfterPostProcess)
	pub is_drawn_after_post_process: bool,
	/// 그림자를 받을지. (false 면 해의 그림자를 보지 않는다)
	pub receives_shadow: bool,
	/// 빛을 받는 몫 x 에 더할 값. (그늘 경계를 옮긴다, 길티기어 Xrd 의 꼭짓점 색 문턱, 유니티 툰 셰이더의 Shading Grade Map 꼴, 표면 조각이 surface.shadeOffset 으로 더 고칠 수 있다)
	pub shade_offset: f64,
	/// 하이라이트 배. (0 이면 이 그리기는 하이라이트가 없다, 재질마다의 세기)
	pub specular_scale: f64,
	/// 림 빛 배. (0 이면 이 그리기는 림 빛이 없다)
	pub rim_scale: f64,
	/// 접선 공간 노멀 맵. (RGB = 노멀 x 0.5 + 0.5, 접선 틀은 화면 미분으로 셈하니 모형에 접선 어트리뷰트가 없어도 된다, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다, None 이면 없음)
	pub normal_texture: Option<GlTexture>,
	/// 맵 노멀의 xy 배. (기본 1, 0 이면 모형 노멀 그대로, glTF normalTexture.scale 과 같은 셈)
	pub normal_scale: f64,
	/// 상자 투영 배. (기본 0 이면 끔, 주면 바탕색과 노멀 맵을 모형 좌표의 상자 투영(면 노멀이 가장 큰 축의 나머지 두 좌표 x 값)으로 읽는다, UV 없는 모형용, 유니티 Triplanar, 언리얼 WorldAlignedTexture)
	pub box_projection_scale: f64,
	/// 밝기 바닥. (기본 0, 빛을 받는 몸 색의 확산 몫을 바탕색 x 이 값 아래로 내리지 않아 그늘이 새까맣게 가라앉지 않는다, 하이라이트, 림, 빛남은 그 위에 그대로 더한다, lilToon 의 明るさの下限, 유니티 툰 셰이더의 최소 밝기)
	pub minimum_brightness: f64,
	/// 마스크 텍스처. (텍셀마다 R 을 하이라이트, G 를 림, B 를 매트캡 세기에 곱한다, A 는 뒤 판을 위해 비워 둔다, UV 는 노멀 맵과 같다, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다, None 이면 없음, 유니티 툰 셰이더의 High Color Mask, Rim Light Mask, MatCap Mask)
	pub mask_texture: Option<GlTexture>,
	/// 그늘 색 텍스처. (sRGB 색 자료, UV 는 노멀 맵과 같다, shade_color_blend 로 그늘 쪽 바탕색을 정하고 해를 받는 몫으로 바탕색과 섞는다, 해를 다 받는 밝은 면은 그대로, None 이면 없음, 유니티 툰 셰이더의 1st Shade Map, 길티기어 Xrd 의 틴트 텍스처, lilToon 의 그늘 색 텍스처)
	pub shade_color_texture: Option<GlTexture>,
	/// 그늘 색 텍스처를 쓰는 방식. (기본 ToonShadeColorBlend::Multiply 면 그늘 쪽 바탕색 x 텍셀, Replace 면 텍셀)
	pub shade_color_blend: ToonShadeColorBlend,
	/// 얼굴 그림자 맵. (R 이 문턱, 빛이 face_right 쪽에서 올 때를 그린 것, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다, 해의 램프 자리와 받는 몫만 바꾼다, None 이면 없음, 하이파이 러시, 명조의 얼굴 그림자, 언리얼 툰의 거리장 램프 오프셋)
	pub face_shadow_texture: Option<GlTexture>,
	/// 얼굴 그림자 맵의 머리 앞. ([x, y, z] 월드, 기본 [0, 0, 1], 길이는 1 로 맞추고 0 이면 기본, 뼈대 캐릭터는 머리 뼈의 앞을 그리기마다 준다)
	pub face_forward: [f64; 3],
	/// 얼굴 그림자 맵의 머리 오른쪽. ([x, y, z] 월드, 기본 [1, 0, 0], 얼굴 UV 의 u 가 커지는 쪽, 길이는 1 로 맞추고 0 이면 기본)
	pub face_right: [f64; 3],
	/// 얼굴 그림자 맵 문턱 경계의 부드러움. (기본 0.02)
	pub face_shadow_softness: f64,
	/// 머리카락 하이라이트 첫째 겹 색. ([r, g, b] sRGB, 기본 흰색)
	pub hair_highlight_color: [f64; 3],
	/// 머리카락 하이라이트 첫째 겹 세기. (기본 0 이면 끔, 둘째 겹과 함께 0 이면 기능 비트로 셈이 빠진다)
	pub hair_highlight_strength: f64,
	/// 머리카락 하이라이트 첫째 겹 지수. (기본 80, 클수록 띠가 가늘다)
	pub hair_highlight_exponent: f64,
	/// 머리카락 하이라이트 첫째 겹 이동. (기본 0.1, 접선을 노멀 쪽으로 옮겨 띠를 결을 따라 옮긴다)
	pub hair_highlight_shift: f64,
	/// 머리카락 하이라이트 둘째 겹 색. ([r, g, b] sRGB, 기본 [1, 0.9, 0.8])
	pub hair_highlight_secondary_color: [f64; 3],
	/// 머리카락 하이라이트 둘째 겹 세기. (기본 0 이면 끔)
	pub hair_highlight_secondary_strength: f64,
	/// 머리카락 하이라이트 둘째 겹 지수. (기본 20)
	pub hair_highlight_secondary_exponent: f64,
	/// 머리카락 하이라이트 둘째 겹 이동. (기본 -0.1)
	pub hair_highlight_secondary_shift: f64,
	/// 머리카락 하이라이트 띠 경계의 부드러움. (기본 0.1)
	pub hair_highlight_feather: f64,
	/// 머리카락 결 접선의 UV 쪽. (기본 ToonHairTangentAxis::V, 원본 hairTangentAxis "v" 와 "u")
	pub hair_tangent_axis: ToonHairTangentAxis,
	/// 머리카락 이동 텍스처. (R 을 텍셀마다 두 겹의 이동에 더하는 잡음, 0 ~ 1 을 -0.5 ~ 0.5 로, 색 자료가 아니니 is_color_data 를 false 로, 하이라이트를 켠 그리기만 읽는다, None 이면 없음)
	pub hair_shift_texture: Option<GlTexture>,
	/// 매트캡 텍스처. (보기 공간 노멀로 읽는 공 그림, None 이면 없음)
	pub matcap_texture: Option<GlTexture>,
	/// 매트캡 세기.
	pub matcap_strength: f64,
	/// 매트캡 섞기. (곱하기나 더하기)
	pub matcap_blend: ToonMatcapBlend,
	/// 껍데기 바깥선 색. (sRGB 와 알파, None 이면 렌더러의 set_outline_color)
	pub outline_color: Option<[f64; 4]>,
	/// 껍데기 바깥선 굵기 배. (지은 굵기에 곱한다)
	pub outline_width_scale: f64,
	/// 껍데기 바깥선을 카메라에서 먼 쪽으로 밀 거리. (월드 길이, 몸 앞으로 비치지 않게, 유니티 툰 셰이더의 Offset Z 꼴)
	pub outline_offset_z: f64,
	/// 천사 고리 텍스처. (보기 공간 노멀의 x 와 2 번 UV 의 y 로 읽는 머리카락 반사 띠, None 이면 없음, 유니티 툰 셰이더의 Angel Ring)
	pub angel_ring_texture: Option<GlTexture>,
	/// 천사 고리 색. (선형 배)
	pub angel_ring_color: [f64; 3],
	/// 천사 고리 u 를 화면 가운데 쪽으로 당기는 몫. (0 ~ 0.5, AR_OffsetU)
	pub angel_ring_offset_u: f64,
	/// 천사 고리 v 를 2 번 UV 에서 보기 노멀 쪽으로 옮기는 몫. (0 ~ 1, AR_OffsetV, 기본 0.3)
	pub angel_ring_offset_v: f64,
	/// 천사 고리를 텍스처 알파로 덮을지. (false 면 더한다, ARSampler_AlphaOn)
	pub is_angel_ring_alpha: bool,
	/// 모프 타깃 가중치. (타깃 차례의 수 배열, None 이면 모형의 기본 가중치 ToonMesh::get_morph_weights, 원본 morphWeights)
	pub morph_weights: Option<&'a [f32]>,
	/// 화면 공간 바깥선의 선 번호. (ToonDrawQueue 가 선의 판에 그릴 때, None 이면 담은 차례 + 1)
	pub line_id: Option<u32>,
	/// 화면 공간 바깥선을 낼지. (false 면 선은 내지 않고 뒤의 선만 가린다)
	pub has_screen_outline: bool,
	/// 화면 공간 꺾임 선을 낼지.
	pub has_crease_line: bool,
	/// 모형 행렬 앞에 거는 f64 월드 옮김. ([x, y, z], None 이면 없음, 월드 = 옮김 x 모형 행렬, 큰 좌표의 자리를 f32 행렬 밖에 든다, 원본 worldOffset)
	pub world_offset: Option<[f64; 3]>,
}

impl Default for ToonDrawOptions<'_> {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonDrawOptions {
			tint_color: [1.0; 4],
			alpha: 1.0,
			joint_matrices: None,
			has_outline: true,
			is_culled: true,
			casts_shadow: true,
			is_body_drawn: true,
			tint_amount: None,
			glow_scale: 1.0,
			color_scale: 1.0,
			emissive_color: [0.0; 3],
			emissive_intensity: 1.0,
			base_color_texture: None,
			emissive_texture: None,
			uv_transform: [0.0, 0.0, 1.0, 1.0],
			decal_texture: None,
			decal_color: [1.0; 3],
			decal_emission: 0.0,
			decal_uv_transform: [0.0, 0.0, 1.0, 1.0],
			alpha_cutoff: 0.0,
			blend_mode: ToonBlendMode::Alpha,
			soft_edge: 0.0,
			is_mirrored: None,
			index_start: 0,
			index_count: 0,
			outline_index_start: 0,
			outline_index_count: 0,
			material: None,
			textures: &[],
			on_before_draw: None,
			light_set: None,
			group: None,
			is_depth_prepassed: false,
			is_drawn_after_post_process: false,
			receives_shadow: true,
			shade_offset: 0.0,
			specular_scale: 1.0,
			rim_scale: 1.0,
			normal_texture: None,
			normal_scale: 1.0,
			box_projection_scale: 0.0,
			minimum_brightness: 0.0,
			mask_texture: None,
			shade_color_texture: None,
			shade_color_blend: ToonShadeColorBlend::Multiply,
			face_shadow_texture: None,
			face_forward: FACE_FORWARD,
			face_right: FACE_RIGHT,
			face_shadow_softness: 0.02,
			hair_highlight_color: [1.0; 3],
			hair_highlight_strength: 0.0,
			hair_highlight_exponent: 80.0,
			hair_highlight_shift: 0.1,
			hair_highlight_secondary_color: [1.0, 0.9, 0.8],
			hair_highlight_secondary_strength: 0.0,
			hair_highlight_secondary_exponent: 20.0,
			hair_highlight_secondary_shift: -0.1,
			hair_highlight_feather: 0.1,
			hair_tangent_axis: ToonHairTangentAxis::V,
			hair_shift_texture: None,
			matcap_texture: None,
			matcap_strength: 1.0,
			matcap_blend: ToonMatcapBlend::Multiply,
			outline_color: None,
			outline_width_scale: 1.0,
			outline_offset_z: 0.0,
			angel_ring_texture: None,
			angel_ring_color: [1.0; 3],
			angel_ring_offset_u: 0.0,
			angel_ring_offset_v: 0.3,
			is_angel_ring_alpha: false,
			morph_weights: None,
			line_id: None,
			has_screen_outline: true,
			has_crease_line: true,
			world_offset: None,
		}
	}
}

//==============================================================================
/// 꼴 글로 보이기. (콜백은 있는지만)
//==============================================================================
impl std::fmt::Debug for ToonDrawOptions<'_> {
	//==============================================================================
	/// 디버그 출력. (GL 객체는 이름만)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("ToonDrawOptions")
			.field("tint_color", &self.tint_color)
			.field("alpha", &self.alpha)
			.field("has_joint_matrices", &self.joint_matrices.is_some())
			.field("has_morph_weights", &self.morph_weights.is_some())
			.field("has_outline", &self.has_outline)
			.field("is_culled", &self.is_culled)
			.field("casts_shadow", &self.casts_shadow)
			.field("is_body_drawn", &self.is_body_drawn)
			.field("tint_amount", &self.tint_amount)
			.field("glow_scale", &self.glow_scale)
			.field("color_scale", &self.color_scale)
			.field("emissive_color", &self.emissive_color)
			.field("emissive_intensity", &self.emissive_intensity)
			.field("blend_mode", &self.blend_mode)
			.field("soft_edge", &self.soft_edge)
			.field("is_mirrored", &self.is_mirrored)
			.field("index_start", &self.index_start)
			.field("index_count", &self.index_count)
			.field("material", &self.material.map(|material| material.get_id()))
			.field("texture_count", &self.textures.len())
			.field("has_on_before_draw", &self.on_before_draw.is_some())
			.field("light_set", &self.light_set.map(|light_set| light_set.get_id()))
			.field("group", &self.group)
			.field("is_depth_prepassed", &self.is_depth_prepassed)
			.field("is_drawn_after_post_process", &self.is_drawn_after_post_process)
			.field("world_offset", &self.world_offset)
			.finish()
	}
}

//==============================================================================
/// 인스턴스 하나. (모형 행렬과 틴트, 틴트의 알파는 바깥선에도 곱한다)
/// - emissive_color 는 그 인스턴스에 더하는 빛남 sRGB(None 이면 없음, 명암과 무늬 위에 더해 그 인스턴스만 밝힌다), emissive_intensity 는 빛남의 선형 배(원본 기본 1)다.
///   모형 행렬은 아핀으로 읽는다. (TOON_INSTANCE_FLOAT_COUNT 머리말, 빛남은 행렬의 아래 줄에 싣는다)
/// - line_id 는 ToonScreenOutline::draw_mesh_instanced 가 읽는 이 인스턴스의 선 번호다. (원본 lineId, None 이면 공통 번호, ToonRenderer 는 읽지 않는다)
/// - world_offset 은 이 인스턴스의 f64 월드 옮김이다. (원본 worldOffset, None 이면 그리기 꼴의 ToonDrawOptions::world_offset)
///
/// # 예제
/// 같은 바위 스무 개를 인스턴스마다 다른 틴트로
/// ```rust,no_run
/// use vanilla::{Matrix4, ToonDrawOptions, ToonInstance, ToonMesh, ToonRenderer};
///
/// fn draw_rocks(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_projection_matrix: &Matrix4) {
/// 	let instance_list: Vec<ToonInstance> = (0..20).map(|index| {
/// 		let shade = 0.6 + (index % 5) as f64 * 0.1;
/// 		ToonInstance {
/// 			model_matrix: Matrix4::create_translation((index % 5) as f64 * 1.5, 0.0, (index / 5) as f64 * 1.5),
/// 			tint_color: [shade, shade, shade, 1.0],
/// 			..ToonInstance::default()
/// 		}
/// 	}).collect();
/// 	renderer.begin_frame(gl, view_projection_matrix);
/// 	renderer.draw_mesh_instanced(gl, mesh, &instance_list, ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonInstance {
	/// 모형 행렬.
	pub model_matrix: Matrix4,
	/// 틴트 색. ([r, g, b, a] sRGB, 알파는 바깥선에도 곱한다)
	pub tint_color: [f64; 4],
	/// 화면 공간 바깥선의 선 번호. (None 이면 공통 번호, ToonRenderer 는 읽지 않는다)
	pub line_id: Option<u32>,
	/// 더하는 빛남 색. ([r, g, b] sRGB, None 이면 빛남 없음)
	pub emissive_color: Option<[f64; 3]>,
	/// 빛남의 선형 배. (원본 기본 1, emissive_color 가 None 이면 읽지 않는다)
	pub emissive_intensity: f64,
	/// 모형 행렬 앞에 거는 f64 월드 옮김. ([x, y, z], None 이면 그리기 꼴의 world_offset)
	pub world_offset: Option<[f64; 3]>,
}

impl Default for ToonInstance {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonInstance { model_matrix: Matrix4::create_identity(), tint_color: [1.0, 1.0, 1.0, 1.0], line_id: None, emissive_color: None, emissive_intensity: 1.0, world_offset: None }
	}
}

//==============================================================================
/// 받을 그림자. (깊이 텍스처, 빛의 보기와 투영, 해상도, 세기 0 ~ 1)
//==============================================================================
#[derive(Clone, Debug)]
struct ToonShadowInput {
	/// 받은 맵의 판. (맵과 나눠 들어 해상도를 바꿔 다시 지은 것을 begin_frame 이 알아본다, 원본은 받은 객체를 든다)
	target: Rc<Cell<ShadowTarget>>,
	depth_texture: GlTexture,
	light_view_projection_matrix: Matrix4,
	/// f64 로 든 광원 행렬의 바탕. (카메라 상대 렌더링의 그림자 행렬)
	light_basis: LightBasis,
	resolution: i32,
	strength: f64,
	/// 맵의 깊이와 노멀 치우침. (텍셀 단위, 거르기가 바뀌면 bias 를 다시 셈한다)
	depth_bias: f64,
	normal_bias: f64,
	/// PCSS 빛 각반지름. (라디안, ShadowMap::get_light_angular_radius)
	light_angular_radius: f64,
	/// 셰이더 shadowBias 의 값. (read_shadow_bias, 반지름은 거르기를 따른다)
	bias: [f64; 4],
	/// 셰이더 shadowFilterSettings 의 값. (read_shadow_filter_settings)
	filter_settings: [f64; 4],
}

//==============================================================================
/// 그린 수와 거른 수. (한 프레임, begin_frame 이 비운다)
///
/// # 예제
/// 한 프레임을 그린 뒤 드로우콜과 거른 수 찍기
/// ```rust,no_run
/// use vanilla::{ToonFrameStatistics, ToonRenderer};
///
/// fn print_statistics(renderer: &ToonRenderer) {
/// 	let statistics: ToonFrameStatistics = renderer.get_frame_statistics();
/// 	println!("draw calls {}, drawn {}, culled {}", statistics.draw_call_count, statistics.drawn_object_count, statistics.culled_object_count);
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub struct ToonFrameStatistics {
	/// 드로우콜 수.
	pub draw_call_count: u32,
	/// 그린 모형 수. (인스턴스는 하나씩 센다)
	pub drawn_object_count: u32,
	/// 화면 밖이라 거른 모형 수. (인스턴스는 하나씩 센다)
	pub culled_object_count: u32,
	/// 몸 그리기마다 물체별 빛 목록이 걸러 건너뛴 점광 수의 합. (원본 culledPointLightCount)
	pub culled_point_light_count: u32,
	/// 머티리얼 샘플러가 많아 모서리 어둠 없이 그린 몸 그리기 수. (원본 ambientOcclusionSkippedDrawCount)
	pub ambient_occlusion_skipped_draw_count: u32,
}

//==============================================================================
/// 보기와 투영에서 읽은 카메라. (position 은 원근이면 [x, y, z, 1], 직교면 [0, 0, 0, 0], forward 는 보는 방향, is_mirrored 는 보기 행렬이 거울에 비쳤는지)
///
/// # 예제
/// 보기와 투영 행렬에서 눈의 자리와 보는 방향 읽기
/// ```rust
/// use vanilla::{read_frame_camera, Matrix4, Vector3};
///
/// let mut view_projection_matrix = Matrix4::create_perspective(0.8, 16.0 / 9.0, 0.1, 100.0);
/// view_projection_matrix.multiply(&Matrix4::create_look_at(Vector3::create(0.0, 2.0, 5.0), Vector3::create(0.0, 2.0, 0.0), Vector3::create(0.0, 1.0, 0.0)));
/// let frame_camera = read_frame_camera(&view_projection_matrix);
/// assert_eq!(frame_camera.position[3], 1.0);
/// assert!((frame_camera.position[2] - 5.0).abs() < 0.001);
/// assert!(frame_camera.forward[2] < -0.999);
/// assert!(!frame_camera.is_mirrored);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonFrameCamera {
	/// 눈의 자리. ([x, y, z, 1] 원근, [0, 0, 0, 0] 직교)
	pub position: [f64; 4],
	/// 보는 방향. ([x, y, z], 단위)
	pub forward: [f64; 3],
	/// 보기 행렬이 거울에 비쳤는지.
	pub is_mirrored: bool,
}

//==============================================================================
/// begin_frame 앞의 그리기 상태.
//==============================================================================
struct SavedState {
	is_blend_enabled: bool,
	is_depth_test_enabled: bool,
	is_cull_face_enabled: bool,
	depth_mask: bool,
	blend_source_rgb: i32,
	blend_destination_rgb: i32,
	blend_source_alpha: i32,
	blend_destination_alpha: i32,
	program: Option<GlProgram>,
	vertex_array: Option<GlVertexArray>,
	viewport: [i32; 4],
	framebuffer: Option<GlFramebuffer>,
	/// 고른 텍스처 유닛.
	active_texture: i32,
	/// 유닛 0 에 묶인 텍스처. (엔진 2D 가 기억하는 유닛)
	first_unit_texture: Option<GlTexture>,
}

//==============================================================================
/// 받을 점광과 스포트라이트 그림자. (ShadowAtlas 에서 읽은 값)
//==============================================================================
struct ToonLocalShadowInput {
	/// 받은 아틀라스의 판. (아틀라스와 나눠 들어 해상도나 칸 나눔이 바뀐 것을 begin_frame 이 알아본다, 원본은 받은 객체를 든다)
	target: Rc<Cell<ShadowTarget>>,
	depth_texture: GlTexture,
	light_list: Vec<ShadowAtlasLight>,
	grid_size: f64,
	tile_size: f64,
	texel_size: f64,
	strength: f64,
}

//==============================================================================
/// 재질 블록 값의 해시. (원본 readMaterialBlockHash, FNV-1a, float 의 비트로)
//==============================================================================
fn read_block_hash(bits: &[u32]) -> u32 {
	let mut hash: u32 = 2166136261;
	for bit in bits {
		hash = (hash ^ bit).wrapping_mul(16777619);
	}
	hash
}

// 시험이 세는 올림. (묶음 자리 올림, 블록 버퍼 올림(짓기와 내보낸 자리 다시 쓰기), 블록 bind_buffer_base, 선의 판 묶음 자리 올림, 선의 판 드로 콜)
#[cfg(test)]
thread_local! {
	pub(crate) static UPLOAD_COUNTS: Cell<[u32; 5]> = const { Cell::new([0; 5]) };
}

// 시험이 세는 인스턴스 올림. (인스턴스 배열을 걸러 올린 것, 인스턴스 버퍼를 고친 것)
#[cfg(test)]
thread_local! {
	pub(crate) static INSTANCE_UPLOAD_COUNT: Cell<u32> = const { Cell::new(0) };
}

//==============================================================================
/// 인스턴스 올리기 횟수를 센다. (시험용)
//==============================================================================
#[cfg(test)]
pub(crate) fn count_instance_upload() {
	INSTANCE_UPLOAD_COUNT.with(|count| count.set(count.get() + 1));
}

// 시험이 기능 갈래 변형을 끄고(true) 기본 몸 프로그램으로만 그려 변형 쪽 화면과 견줄 때, 시험이 지은 변형 수를 셀 때.
#[cfg(test)]
thread_local! {
	pub(crate) static DISABLE_FEATURE_VARIANTS: Cell<bool> = const { Cell::new(false) };
	/// 시험이 병렬 컴파일 확장 없이도 맡기는 길로 미리 짓게 할 때.
	pub(crate) static FORCE_DEFERRED_PREWARM: Cell<bool> = const { Cell::new(false) };
	/// 시험이 alpha_cutoff 를 주지 않은 몸에도 버리기 문(alphaTest 갈래)을 둔 채 그릴 때.
	/// - 맥 GL 드라이버는 버리기 문이 없는 몸(이른 깊이 시험)을 프로그램 꼴마다 조금씩 다르게 셈해, 묶음과 낱개, 기본 몸과 변형처럼 프로그램 꼴끼리 화면을 견주는 시험에서 몇 화소가 1 씩 다를 수 있다. 그 시험은 버리기 문을 둔 채 견준다.
	pub(crate) static KEEP_ALPHA_TEST_BRANCH: Cell<bool> = const { Cell::new(false) };
	pub(crate) static BUILT_FEATURE_VARIANTS: Cell<u32> = const { Cell::new(0) };
	/// 시험이 미리 짓기가 GPU 로 명령을 보낸(flush) 횟수를 셀 때.
	pub(crate) static PREWARM_FLUSH_COUNT: Cell<u32> = const { Cell::new(0) };
}

// 시험이 세는 올림 하나 더하기.
#[cfg(test)]
pub(crate) fn count_upload(kind: usize) {
	UPLOAD_COUNTS.with(|counts| {
		let mut list = counts.get();
		list[kind] += 1;
		counts.set(list);
	});
}

//==============================================================================
/// 유니폼 블록 하나. (값이 같은 블록은 하나, serial 은 지을 때마다 새로 주는 번호라 내보낸 자리에 새 값이 와도 같지 않다)
//==============================================================================
struct UniformBlock {
	buffer: GlBuffer,
	bits: Vec<u32>,
	hash: u32,
	serial: u64,
	is_used: bool,
}

//==============================================================================
/// 블록 갈래. (원본 createBlockCache, 같은 꼴의 유니폼 블록을 값으로 하나씩 기억하는 칸)
//==============================================================================
struct BlockCache {
	binding: u32,
	/// 이번에 쓴 값. (read_uniform_block 이 해시로 찾는다)
	values: Vec<f32>,
	table: HashMap<u32, Vec<usize>>,
	/// 지은 차례. (내보낼 것을 고르는 고리)
	blocks: Vec<UniformBlock>,
	hand: usize,
	/// 묶었다고 아는 블록의 serial. (같으면 bind_buffer_base 를 건너뛴다)
	bound_serial: u64,
	next_serial: u64,
}

impl BlockCache {
	//==============================================================================
	/// 새로 만든다.
	//==============================================================================
	fn new(binding: u32, float_count: usize) -> BlockCache {
		BlockCache { binding, values: vec![0.0; float_count], table: HashMap::new(), blocks: Vec::new(), hand: 0, bound_serial: 0, next_serial: 1 }
	}
}

//==============================================================================
/// 자동 인스턴싱 묶음 자리. (원본 #batchSlots 의 칸, 값이 같으면 다시 올리지 않는다)
//==============================================================================
struct BatchSlot {
	buffer: GlBuffer,
	values: Vec<f32>,
	count: usize,
	/// 모형 번호마다 (몸, 바깥선) 버텍스 어레이.
	vertex_arrays: Vec<(u64, GlVertexArray, Option<GlVertexArray>)>,
}

//==============================================================================
/// 모형과 인스턴스 버퍼를 함께 묶은 몸 버텍스 어레이 짓기. (원본 createMeshInstanceVertexArray, 20 float 걸음의 행렬과 틴트 칸, 선의 판 묶음 자리가 쓴다)
//==============================================================================
pub(crate) fn create_mesh_instance_vertex_array(gl: &crate::GlContext, mesh: &ToonMesh, buffer: GlBuffer) -> Option<GlVertexArray> {
	unsafe {
		let vertex_array = crate::core::glstatecache::create_vertex_array(gl).ok()?;
		crate::core::glstatecache::bind_vertex_array(gl, Some(vertex_array));
		ToonRenderer::attach_body_attributes(gl, mesh);
		ToonRenderer::attach_instance_attributes(gl, buffer);
		crate::core::glstatecache::bind_vertex_array(gl, None);
		Some(vertex_array)
	}
}

//==============================================================================
/// 자동 인스턴싱으로 묶을 수 있는 꼴인지. (원본 isSameBatchState, 그리기 줄이 같은 모형, 같은 재질 블록의 이어진 것을 draw_mesh_batch 한 번으로 그린다)
/// - 선 번호, 묶음, 깊이 먼저, 그림자 드리우기, 거르기 말고 모든 칸이 같아야 한다. (거르기는 그리기 줄이 하나씩 먼저 한다)
/// - 뼈대 행렬, 모프 가중치, 그리기 앞 함수가 있거나 비치는 것은 묶지 않는다. (그리기마다 다를 수 있다)
///   모프 가중치를 주지 않은 그리기는 같은 모형의 기본 가중치로 그리니 묶는다. (인스턴스가 모두 같은 표정)
//==============================================================================
pub(crate) fn is_same_batch_state(options: &ToonDrawOptions, other: &ToonDrawOptions) -> bool {
	if options.joint_matrices.is_some() || options.morph_weights.is_some() || options.on_before_draw.is_some() || options.alpha < 1.0 || options.tint_color[3] < 1.0 || options.blend_mode != ToonBlendMode::Alpha {
		return false;
	}
	if other.joint_matrices.is_some() || other.morph_weights.is_some() || other.on_before_draw.is_some() {
		return false;
	}
	let is_same_reference = |first: Option<*const ()>, second: Option<*const ()>| first == second;
	is_same_reference(options.material.map(|material| material as *const ToonMaterial as *const ()), other.material.map(|material| material as *const ToonMaterial as *const ()))
		&& is_same_reference(options.light_set.map(|light_set| light_set as *const ToonLightSet as *const ()), other.light_set.map(|light_set| light_set as *const ToonLightSet as *const ()))
		&& options.tint_color == other.tint_color
		&& options.alpha == other.alpha
		&& options.has_outline == other.has_outline
		&& options.is_body_drawn == other.is_body_drawn
		&& options.tint_amount == other.tint_amount
		&& options.glow_scale == other.glow_scale
		&& options.color_scale == other.color_scale
		&& options.emissive_color == other.emissive_color
		&& options.emissive_intensity == other.emissive_intensity
		&& options.base_color_texture == other.base_color_texture
		&& options.emissive_texture == other.emissive_texture
		&& options.uv_transform == other.uv_transform
		&& options.decal_texture == other.decal_texture
		&& options.decal_color == other.decal_color
		&& options.decal_emission == other.decal_emission
		&& options.decal_uv_transform == other.decal_uv_transform
		&& options.alpha_cutoff == other.alpha_cutoff
		&& options.blend_mode == other.blend_mode
		&& options.soft_edge == other.soft_edge
		&& options.is_mirrored == other.is_mirrored
		&& options.index_start == other.index_start
		&& options.index_count == other.index_count
		&& options.outline_index_start == other.outline_index_start
		&& options.outline_index_count == other.outline_index_count
		&& options.textures == other.textures
		&& options.receives_shadow == other.receives_shadow
		&& options.shade_offset == other.shade_offset
		&& options.specular_scale == other.specular_scale
		&& options.rim_scale == other.rim_scale
		&& options.normal_texture == other.normal_texture
		&& options.normal_scale == other.normal_scale
		&& options.box_projection_scale == other.box_projection_scale
		&& options.minimum_brightness == other.minimum_brightness
		&& options.mask_texture == other.mask_texture
		&& options.shade_color_texture == other.shade_color_texture
		&& options.shade_color_blend == other.shade_color_blend
		&& options.face_shadow_texture == other.face_shadow_texture
		&& options.face_forward == other.face_forward
		&& options.face_right == other.face_right
		&& options.face_shadow_softness == other.face_shadow_softness
		&& options.hair_highlight_color == other.hair_highlight_color
		&& options.hair_highlight_strength == other.hair_highlight_strength
		&& options.hair_highlight_exponent == other.hair_highlight_exponent
		&& options.hair_highlight_shift == other.hair_highlight_shift
		&& options.hair_highlight_secondary_color == other.hair_highlight_secondary_color
		&& options.hair_highlight_secondary_strength == other.hair_highlight_secondary_strength
		&& options.hair_highlight_secondary_exponent == other.hair_highlight_secondary_exponent
		&& options.hair_highlight_secondary_shift == other.hair_highlight_secondary_shift
		&& options.hair_highlight_feather == other.hair_highlight_feather
		&& options.hair_tangent_axis == other.hair_tangent_axis
		&& options.hair_shift_texture == other.hair_shift_texture
		&& options.matcap_texture == other.matcap_texture
		&& options.matcap_strength == other.matcap_strength
		&& options.matcap_blend == other.matcap_blend
		&& options.outline_color == other.outline_color
		&& options.outline_width_scale == other.outline_width_scale
		&& options.outline_offset_z == other.outline_offset_z
		&& options.angel_ring_texture == other.angel_ring_texture
		&& options.angel_ring_color == other.angel_ring_color
		&& options.angel_ring_offset_u == other.angel_ring_offset_u
		&& options.angel_ring_offset_v == other.angel_ring_offset_v
		&& options.is_angel_ring_alpha == other.is_angel_ring_alpha
		&& options.has_screen_outline == other.has_screen_outline
		&& options.has_crease_line == other.has_crease_line
}

//==============================================================================
/// 얼굴 그림자 맵의 머리 앞 기본값. (월드)
const FACE_FORWARD: [f64; 3] = [0.0, 0.0, 1.0];
/// 얼굴 그림자 맵의 머리 오른쪽 기본값. (월드)
const FACE_RIGHT: [f64; 3] = [1.0, 0.0, 0.0];

//==============================================================================
/// draw_with_count 가 물체별 빛 목록에 쓸 경계. (원본 DRAW_BOUNDS_*, 부르는 쪽이 정하고 draw_with_count 가 읽자마자 모름으로 되돌린다)
/// - 원본은 인스턴스 그리기와 묶음 그리기가 같은 칸(#instanceData)에 행렬을 담는다. 여기서는 칸이 둘(instance_data, batch_data)이라 갈래도 둘이다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawBounds {
	/// 모름. (모든 점광을 돈다, 원본 DRAW_BOUNDS_UNKNOWN)
	Unknown,
	/// 모형의 경계 구를 모형 행렬로 옮긴 것. (원본 DRAW_BOUNDS_MODEL)
	Model,
	/// 인스턴스 올리기 칸(instance_data)의 앞 instance_count 개 행렬마다 모형의 경계 구. (draw_mesh_instanced, 원본 DRAW_BOUNDS_INSTANCE_DATA)
	InstanceData,
	/// 묶음 칸(batch_data)의 앞 instance_count 개 행렬마다 모형의 경계 구. (draw_mesh_batch, 원본 DRAW_BOUNDS_INSTANCE_DATA)
	BatchData,
	/// 영구 인스턴스 버퍼 전체의 경계 구. (read_instance_buffer_sphere, 꼴에 행렬이 없으면 모름, 원본 DRAW_BOUNDS_INSTANCE_BUFFER)
	InstanceBuffer,
}
/// 물체별 빛 목록이 빛을 거를 때 반지름과 경계 구 반지름의 합에 곱할 여유. (float32 로 셈한 화소 자리의 오차를 덮는다, 원본 POINT_LIGHT_CULL_SCALE)
const POINT_LIGHT_CULL_SCALE: f64 = 1.001;
/// 더할 여유. (월드 단위, 원본 POINT_LIGHT_CULL_MARGIN)
const POINT_LIGHT_CULL_MARGIN: f64 = 0.001;

//==============================================================================
/// 모형 좌표의 경계 구를 아핀 행렬로 옮기기. (원본 writeTransformedSphere, 가운데는 행렬로, 반지름은 가장 큰 크기를 곱한다, is_visible 과 같은 셈)
///
/// # 인자
/// - `center`: 모형 좌표의 가운데.
/// - `radius`: 모형 좌표의 반지름.
/// - `elements`: 행렬의 수를 담은 배열. (열 우선 16 개, 맨 아래 줄은 읽지 않는다)
///
/// # 돌려줌
/// [x, y, z, 반지름].
//==============================================================================
fn read_transformed_sphere(center: [f64; 3], radius: f64, elements: &[f32]) -> [f64; 4] {
	let element = |index: usize| elements[index] as f64;
	[
		element(0) * center[0] + element(4) * center[1] + element(8) * center[2] + element(12),
		element(1) * center[0] + element(5) * center[1] + element(9) * center[2] + element(13),
		element(2) * center[0] + element(6) * center[1] + element(10) * center[2] + element(14),
		radius * read_maximum_scale_of(elements),
	]
}

//==============================================================================
/// 모형 행렬을 월드에서 옮긴 행렬. (옮김 x 모형 행렬, f64 로 셈한 뒤 f32 칸에 담는다, 원본 writeShiftedModelElements)
/// - 아핀 행렬이면 이동 칸만 바뀐다. (아래 줄 w 를 곱해 더하므로 다른 칸은 0 을 더한 그대로)
///
/// # 인자
/// - `model_matrix`: 모형 행렬.
/// - `shift`: 월드 옮김. [x, y, z]
///
/// # 돌려줌
/// 옮긴 행렬.
//==============================================================================
pub(crate) fn create_shifted_matrix(model_matrix: &Matrix4, shift: [f64; 3]) -> Matrix4 {
	let mut shifted_matrix = *model_matrix;
	let elements = &mut shifted_matrix.elements;
	for column in 0..4 {
		let offset = column * 4;
		let w = elements[offset + 3] as f64;
		elements[offset] = (elements[offset] as f64 + shift[0] * w) as f32;
		elements[offset + 1] = (elements[offset + 1] as f64 + shift[1] * w) as f32;
		elements[offset + 2] = (elements[offset + 2] as f64 + shift[2] * w) as f32;
	}
	shifted_matrix
}

//==============================================================================
/// 보기 행렬의 카메라 상대 꼴 읽기. (눈을 원점에 둔 보기와 눈의 자리, 원 행렬 길, 원본 readRelativeView)
/// - 눈은 보기 행렬의 이동과 돌림으로 셈한다. (Camera3D::set_matrices 와 같은 셈, f32 행렬이라 이동 칸의 걸음만큼 정밀하다)
///   상대 보기는 받은 행렬의 이동 칸을 0 으로 둔 것이다.
///
/// # 인자
/// - `view_matrix`: 보기 행렬. (월드 → 카메라 강체 변환)
///
/// # 돌려줌
/// (눈을 원점에 둔 보기, 눈의 자리 [x, y, z])
//==============================================================================
pub(crate) fn read_relative_view(view_matrix: &Matrix4) -> (Matrix4, [f64; 3]) {
	let view_elements = view_matrix.read_elements();
	let translation_x = view_elements[12];
	let translation_y = view_elements[13];
	let translation_z = view_elements[14];
	let eye_x = -(view_elements[0] * translation_x + view_elements[1] * translation_y + view_elements[2] * translation_z);
	let eye_y = -(view_elements[4] * translation_x + view_elements[5] * translation_y + view_elements[6] * translation_z);
	let eye_z = -(view_elements[8] * translation_x + view_elements[9] * translation_y + view_elements[10] * translation_z);
	let mut relative_view_matrix = *view_matrix;
	relative_view_matrix.elements[12] = 0.0;
	relative_view_matrix.elements[13] = 0.0;
	relative_view_matrix.elements[14] = 0.0;
	(relative_view_matrix, [eye_x, eye_y, eye_z])
}

//==============================================================================
/// 물체별 빛 목록에 쓸 점광 자리. (원본 #cullLightSet, #cullLightVersion, #cullLightBits, #cullLightValues)
//==============================================================================
struct PointLightCullCache {
	/// 점광 자리를 담은 빛 묶음 번호와 판 번호.
	light_set_key: (u32, u64),
	/// 반지름이 있어 거를 수 있는 점광의 비트.
	cullable_bits: u32,
	/// 점광마다 [x, y, z, 반지름]. (반지름이 있는 빛만 채운다, 자리는 origin 에서 잰 것)
	values: [f64; TOON_MAXIMUM_POINT_LIGHTS * 4],
	/// 점광 자리를 잰 렌더 원점. (원본 #cullLightOrigin)
	origin: [f64; 3],
}

impl PointLightCullCache {
	//==============================================================================
	/// 반지름이 있어 거를 수 있는 점광의 비트. (빛 묶음이나 그 판이 바뀌었으면 점광 자리를 다시 담는다)
	//==============================================================================
	fn read_cullable_bits(&mut self, light_set: &ToonLightSet, render_origin: [f64; 3]) -> u32 {
		let light_set_key = (light_set.get_id(), light_set.get_version());
		if self.light_set_key != light_set_key || self.origin != render_origin {
			self.origin = render_origin;
			let mut bits = 0;
			let light_environment = light_set.get_light_environment();
			for (light_index, point_light) in light_environment.get_point_lights().iter().take(light_environment.get_point_light_count()).enumerate() {
				if point_light.range > 0.0 {
					bits |= 1 << light_index;
					self.values[light_index * 4] = point_light.position[0] - render_origin[0];
					self.values[light_index * 4 + 1] = point_light.position[1] - render_origin[1];
					self.values[light_index * 4 + 2] = point_light.position[2] - render_origin[2];
					self.values[light_index * 4 + 3] = point_light.range;
				}
			}
			self.light_set_key = light_set_key;
			self.cullable_bits = bits;
		}
		self.cullable_bits
	}

	//==============================================================================
	/// 경계 구 하나에 반지름이 닿지 않는 점광의 비트. (원본 readSphereCulledMask, candidate_mask 가운데에서만 본다)
	///
	/// # 인자
	/// - `sphere`: [x, y, z, 반지름].
	/// - `candidate_mask`: 아직 걸러질 수 있는 비트.
	///
	/// # 돌려줌
	/// candidate_mask 가운데 이 구에 닿지 않는 비트.
	//==============================================================================
	fn read_sphere_culled_mask(&self, sphere: &[f64; 4], candidate_mask: u32) -> u32 {
		let mut culled_mask = 0;
		for light_index in 0..TOON_MAXIMUM_POINT_LIGHTS {
			let bit = 1 << light_index;
			if candidate_mask & bit == 0 || self.cullable_bits & bit == 0 {
				continue;
			}
			let offset = light_index * 4;
			let reach = (self.values[offset + 3] + sphere[3]) * POINT_LIGHT_CULL_SCALE + POINT_LIGHT_CULL_MARGIN;
			let delta_x = self.values[offset] - sphere[0];
			let delta_y = self.values[offset + 1] - sphere[1];
			let delta_z = self.values[offset + 2] - sphere[2];
			if delta_x * delta_x + delta_y * delta_y + delta_z * delta_z >= reach * reach {
				culled_mask |= bit;
			}
		}
		culled_mask
	}
}

//==============================================================================
/// 물체별 빛 목록. (원본 readPointLightCulledMask, 이 그리기의 경계에 반지름이 닿지 않는 점광의 비트, 몸 셰이더가 그 빛을 통째로 건너뛴다)
/// - 정석: 유니티 URP 포워드가 물체(렌더러)의 경계마다 닿는 추가 빛의 번호 목록(unity_LightData, unity_LightIndices)을 넘기고 셰이더가 그 빛만 도는 것,
///   언리얼 포워드 셰이딩이 빛을 미리 걸러 닿는 빛만 셈하는 것과 같다. 여기서는 점광 여덟을 비트 하나로 넘긴다.
/// - 화면은 그대로다. 반지름이 있는 빛(range > 0)만 거르고, 경계 구의 모든 자리가 반지름 밖일 때만 거른다(여유 POINT_LIGHT_CULL_SCALE, POINT_LIGHT_CULL_MARGIN).
///   그 빛은 셰이더의 반지름 밖 건너뛰기(거리 >= 반지름)에 모든 화소가 걸려 기여가 0 이던 빛이다.
/// - 경계는 화면 거르기(is_visible, is_sphere_in_frustum)와 같은 것을 쓴다. 경계를 모르면(그림 꼴에 행렬이 없는 인스턴스 버퍼, 정점 조각으로 자리를 옮기는 머티리얼, is_culled 가 false) 거르지 않는다.
///
/// # 인자
/// - `cache`: 점광 자리.
/// - `light_set`: 이 그리기의 빛 묶음.
/// - `draw_bounds`: 경계의 갈래.
/// - `mesh`: create_mesh 의 결과.
/// - `model_matrix`: 모형 행렬.
/// - `instance_count`: 인스턴스 수.
/// - `instance_buffer`: create_instance_buffer 의 결과.
/// - `options`: 그리기 꼴.
/// - `instance_data`: 인스턴스마다의 행렬을 담은 칸. (DrawBounds::InstanceData 와 DrawBounds::BatchData 에서 읽는다, TOON_INSTANCE_FLOAT_COUNT 개씩)
/// - `render_origin`: 지금 패스의 렌더 원점. (점광 자리를 이 원점에서 잰다, 카메라 상대가 아니면 원점)
/// - `instance_buffer_shift`: 영구 인스턴스 버퍼 그리기의 월드 옮김. (경계 구에 더한다, None 이면 없음)
///
/// # 돌려줌
/// 거른 점광의 비트. (비트 i 가 켜지면 i 번 점광을 건너뛴다, 0 이면 모두 돈다)
//==============================================================================
#[allow(clippy::too_many_arguments)]
fn read_point_light_culled_mask(cache: &mut PointLightCullCache, light_set: &ToonLightSet, draw_bounds: DrawBounds, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, instance_buffer: Option<&ToonInstanceBuffer>, options: &ToonDrawOptions, instance_data: &[f32], render_origin: [f64; 3], instance_buffer_shift: Option<[f64; 3]>) -> u32 {
	if draw_bounds == DrawBounds::Unknown || !options.is_culled {
		return 0;
	}
	let cullable_bits = cache.read_cullable_bits(light_set, render_origin);
	if cullable_bits == 0 {
		return 0;
	}
	if options.material.is_some_and(|material| !material.get_vertex_chunk().is_empty()) {
		return 0;
	}
	match draw_bounds {
		DrawBounds::InstanceBuffer => {
			let Some(mut sphere) = instance_buffer.and_then(|instance_buffer| read_instance_buffer_sphere(mesh, instance_buffer)) else {
				return 0;
			};
			if let Some(shift) = instance_buffer_shift {
				sphere[0] += shift[0];
				sphere[1] += shift[1];
				sphere[2] += shift[2];
			}
			cache.read_sphere_culled_mask(&sphere, cullable_bits)
		}
		DrawBounds::Model => {
			cache.read_sphere_culled_mask(&read_transformed_sphere(mesh.bounding_center, mesh.bounding_radius, &model_matrix.elements), cullable_bits)
		}
		_ => {
			// 인스턴스마다 경계 구를 따로 견준다. (모든 인스턴스에서 반지름 밖인 빛만 남긴다, 합친 구 하나보다 덜 놓친다)
			let mut culled_mask = cullable_bits;
			for index in 0..instance_count.max(0) as usize {
				if culled_mask == 0 {
					break;
				}
				let offset = index * TOON_INSTANCE_FLOAT_COUNT;
				culled_mask = cache.read_sphere_culled_mask(&read_transformed_sphere(mesh.bounding_center, mesh.bounding_radius, &instance_data[offset..offset + 16]), culled_mask);
			}
			culled_mask
		}
	}
}

//==============================================================================
/// 단위 벡터. (원본 writeUnitVector, 길이로 나누고 길이가 0 이면 기본 방향)
//==============================================================================
fn read_unit_vector(vector: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
	let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
	let source = if length > 0.0 { vector } else { fallback };
	let scale = if length > 0.0 { 1.0 / length } else { 1.0 };
	[source[0] * scale, source[1] * scale, source[2] * scale]
}

//==============================================================================
/// 모프 타깃이 꼭짓점을 옮길 수 있는 가장 긴 길이. (타깃마다 가장 긴 위치 델타의 합, 가중치를 1 까지로 보고 경계 구에 더한다, 타깃이 없으면 0)
//==============================================================================
fn read_morph_extent(morph_targets: &[MorphTarget]) -> f64 {
	let mut extent = 0.0;
	for morph_target in morph_targets {
		let position_deltas = &morph_target.position_deltas;
		let mut longest_square: f64 = 0.0;
		let mut index = 0;
		while index + 2 < position_deltas.len() {
			longest_square = longest_square.max(position_deltas[index] * position_deltas[index] + position_deltas[index + 1] * position_deltas[index + 1] + position_deltas[index + 2] * position_deltas[index + 2]);
			index += 3;
		}
		extent += longest_square.sqrt();
	}
	extent
}

//==============================================================================
/// 엔진 시각을 렌더러의 프레임 시각으로 넘기기. (원본 applyEngineFrameTime, ToonDrawQueue 와 ToonView3D 가 그리기 전에 부른다, 엔진이 없으면 렌더러 값 그대로)
//==============================================================================
pub(crate) fn apply_engine_frame_time(renderer: &mut ToonRenderer) {
	let Ok(engine) = crate::core::globalengine::get_global_engine() else {
		return;
	};
	let time = engine.get_time_manager().get_time();
	renderer.set_frame_time(time);
}

//==============================================================================
/// 그리기가 쓸 모프 가중치. (모형에 모프 타깃이 없거나 가중치가 모두 0 에 가까우면 None, 그 그리기는 모프 없는 프로그램으로 그린다)
/// - 꼴의 morph_weights 를 주지 않으면 모형의 기본 가중치(GLB 의 mesh.weights)를 쓴다.
/// - ToonRenderer, ToonScreenOutline, ToonDrawQueue(그림자 캐시의 드리우개 기록, 미리 짓기)가 같은 것으로 가린다. 가중치는 그릴 때마다 읽는다.
//==============================================================================
pub(crate) fn read_active_morph_weights<'w>(mesh: &'w ToonMesh, morph_weights: Option<&'w [f32]>) -> Option<&'w [f32]> {
	let morph = mesh.morph.as_ref()?;
	let weights = morph_weights.unwrap_or(&mesh.morph_weights);
	let count = weights.len().min(morph.target_count);
	if weights[..count].iter().any(|weight| (weight.abs() as f64) >= MORPH_WEIGHT_EPSILON) {
		return Some(weights);
	}
	None
}

//==============================================================================
/// 머리카락 하이라이트를 켰는지. (원본 isHairHighlightGiven, 두 겹의 세기 가운데 하나라도 0 보다 크면 참)
//==============================================================================
fn is_hair_highlight_given(options: &ToonDrawOptions) -> bool {
	options.hair_highlight_strength > 0.0 || options.hair_highlight_secondary_strength > 0.0
}

//==============================================================================
/// 재질 블록 값 쓰기. (원본 writeMaterialBlockValues, 그리기 꼴을 ToonDrawMaterial 의 float 76 으로 푼다, 차례는 셰이더의 블록 선언과 같다)
//==============================================================================
fn write_material_block_values(values: &mut [f32], options: &ToonDrawOptions) {
	let is_given = |texture: Option<GlTexture>| if texture.is_some() { 1.0 } else { 0.0 };
	let tint_color = options.tint_color;
	let emissive_color = options.emissive_color;
	let uv_transform = options.uv_transform;
	let decal_uv_transform = options.decal_uv_transform;
	let decal_color = options.decal_color;
	let angel_ring_color = options.angel_ring_color;
	let face_forward = read_unit_vector(options.face_forward, FACE_FORWARD);
	let face_right = read_unit_vector(options.face_right, FACE_RIGHT);
	let hair_highlight_color = options.hair_highlight_color;
	let hair_highlight_secondary_color = options.hair_highlight_secondary_color;
	let list: [f64; MATERIAL_BLOCK_FLOAT_COUNT] = [
		tint_color[0], tint_color[1], tint_color[2], tint_color[3],
		emissive_color[0], emissive_color[1], emissive_color[2], options.emissive_intensity,
		uv_transform[0], uv_transform[1], uv_transform[2], uv_transform[3],
		decal_uv_transform[0], decal_uv_transform[1], decal_uv_transform[2], decal_uv_transform[3],
		decal_color[0], decal_color[1], decal_color[2], options.decal_emission,
		is_given(options.angel_ring_texture), options.angel_ring_offset_u, options.angel_ring_offset_v, if options.is_angel_ring_alpha { 1.0 } else { 0.0 },
		is_given(options.base_color_texture), is_given(options.emissive_texture), is_given(options.decal_texture),
		options.tint_amount.map(|tint_amount| tint_amount.clamp(0.0, 1.0)).unwrap_or(-1.0),
		is_given(options.matcap_texture), options.matcap_strength, if options.matcap_blend == ToonMatcapBlend::Add { 1.0 } else { 0.0 },
		options.alpha,
		angel_ring_color[0], angel_ring_color[1], angel_ring_color[2],
		options.glow_scale,
		options.specular_scale.max(0.0), options.rim_scale.max(0.0),
		options.color_scale,
		options.soft_edge,
		options.alpha_cutoff,
		if options.blend_mode != ToonBlendMode::Alpha { 1.0 } else { 0.0 },
		if options.receives_shadow { 1.0 } else { 0.0 },
		options.shade_offset,
		is_given(options.normal_texture), options.normal_scale, options.box_projection_scale.max(0.0), 0.0,
		is_given(options.mask_texture), options.minimum_brightness.max(0.0), is_given(options.shade_color_texture), if options.shade_color_blend == ToonShadeColorBlend::Replace { 1.0 } else { 0.0 },
		face_forward[0], face_forward[1], face_forward[2], options.face_shadow_softness.max(0.0001),
		face_right[0], face_right[1], face_right[2], is_given(options.face_shadow_texture),
		hair_highlight_color[0], hair_highlight_color[1], hair_highlight_color[2], options.hair_highlight_strength.max(0.0),
		hair_highlight_secondary_color[0], hair_highlight_secondary_color[1], hair_highlight_secondary_color[2], options.hair_highlight_secondary_strength.max(0.0),
		options.hair_highlight_exponent.max(0.0001), options.hair_highlight_shift, options.hair_highlight_secondary_exponent.max(0.0001), options.hair_highlight_secondary_shift,
		options.hair_highlight_feather.max(0.0001), if options.hair_tangent_axis == ToonHairTangentAxis::U { 1.0 } else { 0.0 }, if is_hair_highlight_given(options) && options.hair_shift_texture.is_some() { 1.0 } else { 0.0 }, 0.0,
	];
	for (value, source) in values.iter_mut().zip(list.iter()) {
		*value = *source as f32;
	}
}

//==============================================================================
/// 프레임 블록 장 하나. (원본 createFrameRing 의 pages 칸, 유니폼 버퍼 하나)
//==============================================================================
struct FramePage {
	buffer: GlBuffer,
	/// 칸마다 쓴 값의 비트. (칸마다 FRAME_BLOCK_FLOAT_COUNT)
	bits: Vec<u32>,
	hashes: Vec<u32>,
	count: usize,
	use_frame: u64,
	write_frame: u64,
}

//==============================================================================
/// 프레임 블록 고리. (원본 createFrameRing 의 결과와 #frameBlock, #frameBlockOffset, #frameBlockSerial)
//==============================================================================
struct FrameRing {
	values: [f32; FRAME_BLOCK_FLOAT_COUNT],
	stride: usize,
	pages: Vec<FramePage>,
	write_page: Option<usize>,
	bound_buffer: Option<GlBuffer>,
	bound_offset: i64,
	/// 지금 frame_serial 의 프레임 블록이 든 장의 번호와 그 안의 칸 자리. (바이트)
	block_page: Option<usize>,
	block_offset: usize,
	/// block_page 를 고른 frame_serial. (같으면 다시 고르지 않는다)
	block_serial: u64,
}

impl FrameRing {
	//==============================================================================
	/// 새로 만든다.
	//==============================================================================
	fn new() -> FrameRing {
		let stride = (FRAME_BLOCK_FLOAT_COUNT * 4).div_ceil(FRAME_RING_ALIGNMENT) * FRAME_RING_ALIGNMENT;
		FrameRing { values: [0.0; FRAME_BLOCK_FLOAT_COUNT], stride, pages: Vec::new(), write_page: None, bound_buffer: None, bound_offset: -1, block_page: None, block_offset: 0, block_serial: 0 }
	}
}

//==============================================================================
/// 프로그램 하나와 마지막으로 올린 빛 묶음. (Cell 이라 빌린 채 고친다)
//==============================================================================
struct ToonProgramEntry {
	program: ShaderProgram,
	light_set_id: Cell<u32>,
	light_version: Cell<u64>,
	/// 점광 자리를 올린 렌더 원점. (원본 entry.lightOrigin)
	light_origin: Cell<[f64; 3]>,
	/// 해 그림자를 날 깊이로 읽는 몸인지. (빛 낱말의 shadowCompare 를 끈 PCSS 변형, 원본 entry.isShadowDepthRead, 그릴 때 비교를 끈 샘플러 객체를 묶는다)
	is_shadow_depth_read: bool,
}

impl ToonProgramEntry {
	//==============================================================================
	/// 프로그램 칸 짓기. (올린 프레임 번호와 빛 묶음은 비운 채로)
	//==============================================================================
	fn new(program: ShaderProgram) -> ToonProgramEntry {
		ToonProgramEntry { program, light_set_id: Cell::new(0), light_version: Cell::new(u64::MAX), light_origin: Cell::new([0.0; 3]), is_shadow_depth_read: false }
	}
}

//==============================================================================
/// 미리 짓기가 맡긴 칸의 열쇠. (원본 #pendingBuilds 의 열쇠 "번호/번호", "번호/번호/ao", "번호/번호/v비트")
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum PendingKey {
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모프 칸인지) 의 세 프로그램.
	Set((u32, u32, bool)),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모프 칸인지) 의 모서리 어둠 몸 프로그램.
	AmbientOcclusion((u32, u32, bool)),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모프 칸인지) 의 알파 시험 그림자 깊이 프로그램. (원본 열쇠 "번호/번호/depthAlphaTest")
	DepthAlphaTest((u32, u32, bool)),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모서리 어둠인지, 그리기 낱말, 빛 낱말) 의 기능 갈래 몸 프로그램.
	Variant((u32, u32, bool, u32, u32)),
}

impl PendingKey {
	//==============================================================================
	/// 프로그램 캐시 열쇠. (칸의 열쇠는 패스 묶음, 모서리 어둠 칸도 패스 묶음에 모서리 어둠, 기능 갈래 몸은 몸 패스와 두 낱말, 알파 시험은 그림자 깊이 패스)
	//==============================================================================
	fn to_program_key(self, shader_id: u32) -> ShaderProgramKey {
		let (material_id, instance_layout_id, is_morphed) = match self {
			PendingKey::Set(key) | PendingKey::AmbientOcclusion(key) | PendingKey::DepthAlphaTest(key) => key,
			PendingKey::Variant(key) => (key.0, key.1, key.3 & TOON_DRAW_FEATURE_MORPH != 0),
		};
		let mut program_key = ShaderProgramKey { material_id, instance_layout_id, shader_id, pass: None, is_ambient_occlusion: false, is_morphed, is_alpha_tested: false, material_keyword_mask: None, scene_keyword_mask: 0, indirect_mode: crate::graphics3d::shader::IndirectMode::Hemisphere };
		match self {
			PendingKey::Set(_) => {}
			PendingKey::AmbientOcclusion(_) => {
				program_key.is_ambient_occlusion = true;
			}
			PendingKey::DepthAlphaTest(_) => {
				program_key.pass = Some(ShaderPass::ShadowCaster);
				program_key.is_alpha_tested = true;
			}
			PendingKey::Variant(key) => {
				program_key.pass = Some(ShaderPass::Forward);
				program_key.is_ambient_occlusion = key.2;
				program_key.material_keyword_mask = Some(key.3);
				program_key.scene_keyword_mask = key.4;
			}
		}
		program_key
	}

	//==============================================================================
	/// 프로그램 캐시 열쇠에서 되돌리기. (to_program_key 의 거꾸로)
	//==============================================================================
	fn from_program_key(program_key: &ShaderProgramKey) -> PendingKey {
		let set_key = (program_key.material_id, program_key.instance_layout_id, program_key.is_morphed);
		match (program_key.pass, program_key.material_keyword_mask) {
			(Some(ShaderPass::ShadowCaster), _) => {
				PendingKey::DepthAlphaTest(set_key)
			}
			(Some(_), Some(material_keyword_mask)) => {
				PendingKey::Variant((program_key.material_id, program_key.instance_layout_id, program_key.is_ambient_occlusion, material_keyword_mask, program_key.scene_keyword_mask))
			}
			_ if program_key.is_ambient_occlusion => {
				PendingKey::AmbientOcclusion(set_key)
			}
			_ => {
				PendingKey::Set(set_key)
			}
		}
	}
}

//==============================================================================
/// 그리기 줄이 그릴 때 쓸 프로그램 변형 하나. (ToonDrawQueue::read_program_requests 의 결과, 원본 { material, instanceLayout, featureMask, lightFeatureMask, isBodyDrawn, isMorphed })
//==============================================================================
pub(crate) struct ToonProgramRequest<'a> {
	pub(crate) material: Option<&'a ToonMaterial>,
	/// 담은 것이 쓰는 인스턴스 꼴. (그리기 줄이 인스턴스 버퍼를 담는 길이 생기면 그 꼴, 지금은 늘 None)
	pub(crate) instance_layout: Option<&'a ToonInstanceLayout>,
	/// 몸 기능 비트의 그리기 낱말. (몸을 그리지 않으면 None, 모프 칸이면 모프 비트가 든다)
	pub(crate) feature_mask: Option<u32>,
	/// 몸 기능 비트의 빛 낱말. (몸을 그리지 않으면 0, 원본 lightFeatureMask)
	pub(crate) light_feature_mask: u32,
	/// 모프 타깃을 넣은 프로그램 칸인지. (몸을 그리지 않는 것도 모프 칸의 바깥선과 그림자 깊이를 짓게 가른다, 원본 isMorphed)
	pub(crate) is_morphed: bool,
	/// alpha_cutoff 를 준 그림자 드리우개라 알파 시험 그림자 깊이를 쓰는지. (원본 isShadowAlphaTested, 그림자 그리기가 고르는 것과 같은 조건)
	pub(crate) is_shadow_alpha_tested: bool,
}

//==============================================================================
/// 그리기 줄이 쓸 프로그램 변형 목록. (같은 변형은 한 번만)
//==============================================================================
pub(crate) struct ToonProgramRequests<'a> {
	/// 줄이 모서리 어둠을 켠 것.
	pub(crate) is_ambient_occlusion: bool,
	pub(crate) request_list: Vec<ToonProgramRequest<'a>>,
	/// 선의 판에 그려질 불투명한 모형에 모프 타깃이 있고 선의 판 주인이 있는지. (원본 morphLineSource, 그 주인의 모프 선의 판 프로그램을 미리 짓는다)
	pub(crate) has_morph_line_source: bool,
}

//==============================================================================
/// 미리 짓기에 더할 조합 목록. (원본 prewarmDrawQueue 의 options, 기본값은 아무것도 더하지 않음)
///
/// # 예제
/// ```rust
/// use vanilla::ToonProgramPrewarmOptions;
///
/// let options = ToonProgramPrewarmOptions::default();
/// assert!(options.light_feature_list.is_empty());
/// ```
//==============================================================================
#[derive(Clone, Copy, Default)]
pub struct ToonProgramPrewarmOptions<'a, 'q> {
	/// 더 읽을 그리기 줄. (나중에 나올 재질이나 인스턴스 꼴을 담은 줄, 원본 queueList)
	pub queue_list: &'a [&'a ToonDrawQueue<'q>],
	/// 그리기 줄의 모든 그리기에 더 맞춰 볼 빛 묶음. (지금 값의 기능 비트를 쓴다, 원본 lightSetList)
	pub light_set_list: &'a [&'a ToonLightSet],
	/// 더 맞춰 볼 빛 묶음 쪽 기능 조합. (조합마다 "rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit", "pointSpot", "pointDecay", "pointRange", "pointLights", "specular" 중 더 켜질 것의 이름, pointSpot, pointDecay, pointRange 는 점광 가운데 스포트라이트, 거리 감쇠, 반지름을 쓰는 빛이 생길 때, specular 는 하이라이트 세기를 0 보다 크게 할 때, 점광이 나타나거나 사라질 때의 짝(pointLights)은 주지 않아도 늘 짓는다, 원본 lightFeatureList)
	pub light_feature_list: &'a [&'a [&'a str]],
	/// 해 그림자를 받는 그리기에 더 맞춰 볼 거르기. (품질 단계를 바꿀 때 쓸 거르기의 변형을 미리 짓는다, 지금 거르기는 주지 않아도 짓는다, 원본 shadowFilterList)
	pub shadow_filter_list: &'a [ShadowFilter],
}

//==============================================================================
/// 프로그램 변형 미리 짓기의 진행. (ToonRenderer::prewarm_draw_queue 의 결과, 원본 ToonProgramPrewarm)
/// - 병렬 컴파일 확장이 없으면 만들어질 때 이미 끝나 있다. 있으면 맡긴 컴파일을 step 으로 프레임마다 나눠 끝낸다.
///
/// # 예제
/// 불러오는 동안 프레임마다 한 걸음씩 끝내고 끝나면 시작하기
/// ```rust,no_run
/// use vanilla::{ToonDrawQueue, ToonRenderer};
///
/// fn update_loading(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, queue: &ToonDrawQueue) -> bool {
/// 	let mut prewarm = renderer.prewarm_draw_queue(gl, queue);
/// 	while !prewarm.step(gl, renderer) {
/// 		// Call again each frame.
/// 	}
/// 	prewarm.is_ready()
/// }
/// ```
//==============================================================================
pub struct ToonProgramPrewarm {
	prewarm: ShaderProgramPrewarm,
}

impl ToonProgramPrewarm {
	//==============================================================================
	/// 한 걸음. (끝난 컴파일을 끝내 프로그램 칸에 넣는다, 한 걸음에 몇 개까지만, 프레임마다 부른다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `renderer`: prewarm_draw_queue 를 부른 렌더러.
	///
	/// # 돌려줌
	/// 모두 끝났으면 true.
	//==============================================================================
	pub fn step(&mut self, gl: &crate::GlContext, renderer: &mut ToonRenderer) -> bool {
		self.prewarm.step(gl, renderer)
	}

	//==============================================================================
	/// 다 지었는지. (그려도 되지만 안 지은 것은 그 자리에서 짓는다)
	///
	/// # 돌려줌
	/// 모두 지었으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.prewarm.is_ready()
	}

	//==============================================================================
	/// 다 지을 때까지 기다리기. (남은 컴파일을 이 호출 안에서 모두 끝낸다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `renderer`: prewarm_draw_queue 를 부른 렌더러.
	//==============================================================================
	pub fn wait(&mut self, gl: &crate::GlContext, renderer: &mut ToonRenderer) {
		self.prewarm.wait(gl, renderer);
	}
}

impl ShaderProgramPrewarmSource for ToonRenderer {
	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 맡긴 칸의 열쇠를 툰 칸으로 풀어 끝낸다)
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &crate::GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool {
		let mut pending_list: Vec<PendingKey> = unit_list.iter().map(PendingKey::from_program_key).collect();
		let is_done = self.advance_prewarm_units(gl, &mut pending_list, finish_budget);
		*unit_list = pending_list.into_iter().map(|pending_key| self.read_pending_program_key(pending_key)).collect();
		is_done
	}
}

//==============================================================================
/// 머티리얼과 인스턴스 꼴 하나의 세 프로그램.
//==============================================================================
struct ToonProgramSet {
	/// 모든 갈래를 켠 몸. (머티리얼 텍스처와 모든 갈래의 내장 샘플러를 더해 샘플러 한도를 넘으면 None 이고, 그리기마다 켠 갈래만 지은 몸으로 그린다, 원본 solid 가 null)
	solid: Option<ToonProgramEntry>,
	outline: ToonProgramEntry,
	depth: ToonProgramEntry,
}

//==============================================================================
/// 모서리 어둠 몸 칸. (원본 readProgramSetVariant 의 "/ao" 칸, 바깥선과 그림자 깊이는 기본 칸 것을 같이 쓴다)
//==============================================================================
struct ToonAmbientOcclusionSet {
	/// 모든 갈래를 켠 모서리 어둠 몸. (머티리얼 텍스처와 모든 갈래의 내장 샘플러에 모서리 어둠 샘플러를 더해 한도를 넘으면 None 이고, 그리기마다 켠 갈래만 지은 몸으로 그린다)
	solid: Option<ToonProgramEntry>,
}

//==============================================================================
/// 툰 렌더러. (머리말 참고)
///
/// # 예제
/// 해와 바깥선 색을 정해 그린 뒤 통계를 읽고 치우기
/// ```rust,no_run
/// use vanilla::{create_capsule_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_once(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	renderer.set_light([-0.4, -1.0, -0.3], [1.0, 0.96, 0.9], [0.45, 0.5, 0.6], [0.25, 0.22, 0.2]);
/// 	renderer.set_outline_color([0.1, 0.06, 0.08, 1.0]);
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_capsule_geometry(0.3, 0.6, 8, 16), &Matrix4::create_identity(), "#a0d0a0", ToonPartOptions { outline_width: 0.02, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	let projection_matrix = Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0);
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.0, 0.0, 50.0), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	let statistics = renderer.get_frame_statistics();
/// 	assert_eq!((statistics.drawn_object_count, statistics.culled_object_count), (1, 1));
/// 	renderer.delete_mesh(gl, mesh);
/// 	renderer.destroy(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct ToonRenderer {
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모프 칸인지) → 세 프로그램. (원본 열쇠 "번호/번호" 와 "번호/번호/morph", 짓지 못했으면 None, 다시 짓지 않는다)
	program_set_table: HashMap<(u32, u32, bool), Option<ToonProgramSet>>,
	/// 그림자를 받지 않을 때 그림자 유닛에 묶는 1x1 비교 깊이 텍스처. (깊이 1 이라 늘 빛을 받음)
	empty_shadow_texture: GlTexture,
	/// 텍스처를 주지 않은 바탕색, 빛남, 데칼 유닛에 묶는 1x1 흰 텍스처.
	white_texture: GlTexture,
	view_projection_matrix: Matrix4,
	frustum_planes: [[f64; 4]; 6],
	camera_position: [f64; 4],
	camera_forward: [f64; 3],
	is_frame_mirrored: bool,
	light_set: ToonLightSet,
	outline_color: [f64; 4],
	is_hdr_output: bool,
	/// 셰이더 시간 애니메이션이 읽는 프레임 시각. (초, 원본 #frameTime, set_frame_time)
	frame_time: f64,
	shadow_input: Option<ToonShadowInput>,
	is_shadow_pass: bool,
	/// 프레임 값이 바뀔 때마다 오르는 번호. (프로그램마다 마지막으로 올린 번호와 견준다)
	frame_serial: u64,
	/// begin_frame 마다 오르는 번호. (프레임 블록 장을 다시 쓸 수 있는지 가른다)
	frame_number: u64,
	/// 프레임 블록(ToonFrame) 고리. (장의 칸마다 한 패스의 값, GPU 가 읽는 장은 고치지 않는다)
	frame_ring: RefCell<FrameRing>,
	/// 뼈 행렬 유니폼 블록의 버퍼. (뼈 행렬 96 개는 기본 블록 정점 유니폼 한도를 넘어 블록으로 올린다)
	joint_block_buffer: JointBlockBuffer,
	/// 재질 블록(ToonDrawMaterial)과 바깥선 블록(ToonDrawOutline)의 갈래. (값이 같은 블록은 하나)
	material_blocks: RefCell<BlockCache>,
	outline_blocks: RefCell<BlockCache>,
	/// 자동 인스턴싱 묶음 자리. (색 패스와 그림자 패스가 따로 센다)
	batch_slots: RefCell<Vec<BatchSlot>>,
	shadow_batch_slots: RefCell<Vec<BatchSlot>>,
	/// 자동 인스턴싱 행렬을 담는 칸. (다시 쓴다)
	batch_data: RefCell<Vec<f32>>,
	saved_state: Option<SavedState>,
	instance_data: Vec<f32>,
	frame_statistics: ToonFrameStatistics,
	/// 프로그램마다 유니폼 이름별 마지막에 올린 값. (원본 uniformSlotTable, 같은 값이면 GL 에 다시 올리지 않는다)
	uniform_slot_table: RefCell<HashMap<GlProgram, HashMap<String, ToonUniformSlot>>>,
	/// 유니폼 기억의 판 번호. (원본 uniformSerial, 올리면 모든 프로그램의 기억을 잊는다)
	uniform_serial: Cell<u64>,
	screen_rect: Option<Rect>,
	is_scissor_applied: bool,
	/// 이번 프레임의 보기 돌림 3x3. (열 차례, 매트캡의 보기 공간 노멀)
	view_rotation: [f32; 9],
	/// 이번 프레임의 카메라 기울임을 되돌리는 각. (라디안, 천사 고리)
	camera_roll: f64,
	/// 껍데기 바깥선의 거리 배. ([기준 거리 (0 이면 끔), 가장 작은 배, 가장 큰 배])
	outline_distance_scale: [f64; 3],
	/// 껍데기 바깥선이 사라지는 거리. ([가까운 거리, 먼 거리], 먼 거리가 가까운 거리 이하면 끔)
	outline_fade_distance: [f64; 2],
	/// 받을 점광과 스포트라이트 그림자.
	local_shadow_input: Option<ToonLocalShadowInput>,
	/// 해 그림자 거르기. (원본 #shadowFilter, 처음 Pcf3x3)
	shadow_filter: ShadowFilter,
	/// 해 그림자를 받는지. (품질 항목 ShadowEnabled, 꺼지면 set_shadow 로 받은 그림자를 읽지 않는다)
	is_shadow_enabled: bool,
	/// 점광과 스포트라이트 그림자를 받는지. (품질 항목 LocalShadowEnabled)
	is_local_shadow_enabled: bool,
	/// 거르기가 품질 항목 ShadowFilter 를 따르는지. (처음 따름, set_shadow_filter 를 부르면 끈다)
	is_shadow_filter_quality_following: bool,
	/// 해 그림자 받기가 품질 항목 ShadowEnabled 를 따르는지.
	is_shadow_enabled_quality_following: bool,
	/// 점광 그림자 받기가 품질 항목 LocalShadowEnabled 를 따르는지.
	is_local_shadow_enabled_quality_following: bool,
	/// 덜어 낼 기능 비트. (품질 항목 ToonFeatureMask 꼴, 그리기 낱말 비트 x 65536 + 빛 낱말 비트, 0 이면 덜지 않음)
	feature_quality_mask: u64,
	/// 덜어 낼 그리기 낱말. (read_quality_feature_masks)
	quality_draw_feature_mask: u32,
	/// 덜어 낼 빛 낱말. (read_quality_feature_masks)
	quality_light_feature_mask: u32,
	/// 덜 기능이 품질 항목 ToonFeatureMask 를 따르는지.
	is_feature_mask_quality_following: bool,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Option<u64>,
	/// PCSS 가 해 그림자 유닛을 날 깊이로 읽을 때 묶는 샘플러 객체. (처음 쓸 때 짓는다, 그리기가 &self 로 지어 Cell)
	shadow_depth_sampler: Cell<Option<glow::Sampler>>,
	/// 색 공간. (원본 #colorSpace, 생성 때 정함, 프로그램의 정의와 색 텍스처 형식을 가른다)
	color_space: ColorSpace,
	/// create_texture, create_texture_async 로 지은 밉맵 텍스처의 품질(이방성, 해상도 한계) 다시 걸기. (원본 #textureQualityTracker, delete_texture 가 뺀다, 비동기 퓨처가 같이 쥔다)
	texture_quality_tracker: std::rc::Rc<TextureQualityTracker>,
	/// 모서리 어둠. (원본 #ambientOcclusionInput, None 이면 기본 몸 프로그램)
	ambient_occlusion_input: Option<ToonAmbientOcclusionInput>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모프 칸인지) → 모서리 어둠 몸 칸. (원본 열쇠 "번호/번호/ao" 의 칸, 바깥선과 그림자 깊이는 기본 칸 것을 같이 쓴다, 짓지 못했으면 None 이라 기본 칸으로 그린다)
	ambient_occlusion_program_table: HashMap<(u32, u32, bool), Option<ToonAmbientOcclusionSet>>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모서리 어둠인지, 그리기 낱말, 빛 낱말) → 쓰는 기능 갈래만 남긴 몸 프로그램. (원본 programSet.variants, 짓지 못했으면 None 이고 기본 몸 칸으로 그린다)
	solid_variant_table: HashMap<(u32, u32, bool, u32, u32), Option<ToonProgramEntry>>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모프 칸인지) → 알파 시험 그림자 깊이 칸. (원본 programSet.depthAlphaTest, 처음 쓸 때 짓고, 짓지 못했으면 None 이라 알파 시험 없는 그림자 깊이 칸으로 그린다, 모서리 어둠 칸과 상관없이 기본 칸의 것)
	depth_alpha_test_table: HashMap<(u32, u32, bool), Option<ToonProgramEntry>>,
	/// 툰 셰이더(vanilla/toon) 프로그램의 맡긴 짓기, 비동기 짓기, 샘플러 한도 알림. (원본 #programCache, 맡긴 짓기는 칸의 열쇠 → 프로그램, 그릴 때 꺼내 끝내 쓴다)
	program_cache: ShaderProgramCache,
	/// 툰 셰이더. (원본 TOON_SHADER, 프로그램 캐시 열쇠의 셰이더 자리)
	shader: Rc<Shader>,
	/// 빛 낱말을 셈한 빛 묶음 번호와 판 번호와 빛 낱말. (원본 #featureLightSet, #featureLightVersion, #featureLightMask)
	feature_light_cache: Cell<(u32, u64, u32)>,
	/// 다음 draw_with_count 가 물체별 빛 목록에 쓸 경계. (원본 #drawBoundsKind, 부르는 쪽이 정하고 draw_with_count 가 읽자마자 모름으로 되돌린다)
	draw_bounds: DrawBounds,
	/// 물체별 빛 목록에 쓸 점광 자리. (원본 #cullLightSet, #cullLightVersion, #cullLightBits, #cullLightValues)
	point_light_cull: PointLightCullCache,
	/// 카메라 상대 렌더링을 켰는지. (원본 #isCameraRelativeRendering, set_camera_relative_rendering)
	is_camera_relative_rendering: bool,
	/// 지금 패스가 렌더 원점을 뺀 값으로 그리는지. (원본 #isRelativePass)
	is_relative_pass: bool,
	/// 지금 패스의 렌더 원점. (f64, 카메라 상대가 아니면 원점)
	render_origin: [f64; 3],
	/// 영구 인스턴스 버퍼 그리기의 월드 옮김. (draw_mesh_instance_buffer 가 정하고 draw_with_count 가 읽는다, None 이면 없음)
	instance_buffer_shift: Option<[f64; 3]>,
	/// instanceOrigin 유니폼에 0 아닌 값을 쓴 적이 있는지. (쓴 뒤로는 다른 인스턴스 그리기에서 0 으로 되돌린다)
	is_instance_origin_written: Cell<bool>,
}

//==============================================================================
/// 모서리 어둠 입력. (원본 { texture, origin, directLightingStrength })
//==============================================================================
struct ToonAmbientOcclusionInput {
	texture: GlTexture,
	/// 이번 프레임 뷰포트의 왼쪽 아래. (begin_frame 이 적는다)
	origin: [f64; 2],
	/// 직접 빛에 미치는 몫. (0 ~ 1)
	direct_lighting_strength: f64,
}

//==============================================================================
/// 툰 렌더러를 지을 때의 꼴. (원본 생성 options)
///
/// # 예제
/// 선형 색 공간 렌더러 짓기
/// ```rust,no_run
/// use vanilla::{ColorSpace, ToonRenderer, ToonRendererOptions};
///
/// fn create_linear_renderer(gl: &vanilla::GlContext) -> Result<ToonRenderer, String> {
/// 	let renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear })?;
/// 	assert_eq!(renderer.get_color_space(), ColorSpace::Linear);
/// 	Ok(renderer)
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonRendererOptions {
	/// 색 공간. (원본 colorSpace, 기본은 엔진의 색 공간 EngineConfiguration::color_space, 엔진이 없으면 Gamma)
	pub color_space: ColorSpace,
}

impl Default for ToonRendererOptions {
	//==============================================================================
	/// 기본값. (색 공간은 엔진의 것)
	//==============================================================================
	fn default() -> Self {
		ToonRendererOptions { color_space: read_engine_color_space() }
	}
}

//==============================================================================
/// f64, u32 배열을 바이트로 본다. (GL 버퍼 업로드용)
//==============================================================================
fn float_slice_to_bytes(values: &[f32]) -> &[u8] {
	unsafe {
		std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
	}
}

//==============================================================================
/// u32 배열을 바이트로 본다. (번호 버퍼 업로드용)
//==============================================================================
fn index_slice_to_bytes(values: &[u32]) -> &[u8] {
	unsafe {
		std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
	}
}

//==============================================================================
/// 보기와 투영 행렬에서 절두체의 면 여섯. (ax + by + cz + d >= 0 이 안쪽, 정규화)
///
/// # 인자
/// - `matrix`: 보기와 투영 행렬. (투영 x 보기)
///
/// # 돌려줌
/// 면 여섯의 [a, b, c, d]. (왼쪽, 오른쪽, 아래, 위, 가까운 면, 먼 면)
//==============================================================================
pub fn extract_frustum_planes(matrix: &Matrix4) -> [[f64; 4]; 6] {
	let elements = matrix.read_elements();
	let row = |row_index: usize| [elements[row_index], elements[4 + row_index], elements[8 + row_index], elements[12 + row_index]];
	let row0 = row(0);
	let row1 = row(1);
	let row2 = row(2);
	let row3 = row(3);
	let combine = |first: [f64; 4], second: [f64; 4], sign: f64| [first[0] + second[0] * sign, first[1] + second[1] * sign, first[2] + second[2] * sign, first[3] + second[3] * sign];
	let mut planes = [combine(row3, row0, 1.0), combine(row3, row0, -1.0), combine(row3, row1, 1.0), combine(row3, row1, -1.0), combine(row3, row2, 1.0), combine(row3, row2, -1.0)];
	for plane in planes.iter_mut() {
		let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
		if length > 0.0 {
			for value in plane.iter_mut() {
				*value /= length;
			}
		}
	}
	planes
}

//==============================================================================
/// 세 벡터를 행으로 둔 3x3 의 행렬식.
//==============================================================================
fn read_determinant(first: [f64; 3], second: [f64; 3], third: [f64; 3]) -> f64 {
	first[0] * (second[1] * third[2] - second[2] * third[1]) - first[1] * (second[0] * third[2] - second[2] * third[0]) + first[2] * (second[0] * third[1] - second[1] * third[0])
}

//==============================================================================
/// 모형 행렬 왼쪽 위 3x3 의 행렬식. (음수면 거울에 비친 행렬, 감기가 뒤집힌다)
///
/// # 인자
/// - `matrix`: 모형 행렬.
///
/// # 돌려줌
/// 왼쪽 위 3x3 의 행렬식. (음수면 거울에 비친 행렬)
//==============================================================================
pub fn read_matrix_determinant(matrix: &Matrix4) -> f64 {
	let elements = matrix.read_elements();
	read_determinant([(elements[0]), (elements[1]), (elements[2])], [(elements[4]), (elements[5]), (elements[6])], [(elements[8]), (elements[9]), (elements[10])])
}

//==============================================================================
/// 보기와 투영 행렬에서 카메라 읽기. (원근이면 눈의 자리, 직교면 보는 방향, 행렬이 거울에 비친 것인지)
/// - 원근: 클립 x, y, w 가 모두 0 이 되는 점이 눈이다. (행 0, 1, 3 의 연립 방정식)
/// - 직교: 행 3 의 xyz 가 0 이라 눈이 무한히 멀다. 보는 방향은 행 0, 1 의 외적을 깊이가 느는 쪽으로 둔다.
/// - 보통의 투영(가까운 면 < 먼 면)은 왼쪽 위 3x3 의 행렬식이 음수다. 양수면 보기 행렬이 거울에 비친 것이다.
///
/// # 인자
/// - `matrix`: 보기와 투영 행렬.
///
/// # 돌려줌
/// 읽은 카메라. (position [x, y, z, w(1 원근, 0 직교)], forward [x, y, z], is_mirrored)
//==============================================================================
pub fn read_frame_camera(matrix: &Matrix4) -> ToonFrameCamera {
	let elements = matrix.read_elements();
	let row = |row_index: usize| [elements[row_index], elements[4 + row_index], elements[8 + row_index], elements[12 + row_index]];
	let row0 = row(0);
	let row1 = row(1);
	let row2 = row(2);
	let row3 = row(3);
	let xyz = |value: [f64; 4]| [value[0], value[1], value[2]];
	let is_mirrored = read_determinant(xyz(row0), xyz(row1), xyz(row2)) > 0.0;
	let mut forward = [row0[1] * row1[2] - row0[2] * row1[1], row0[2] * row1[0] - row0[0] * row1[2], row0[0] * row1[1] - row0[1] * row1[0]];
	let forward_length = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2]).sqrt();
	if forward_length > 0.0 {
		forward = [forward[0] / forward_length, forward[1] / forward_length, forward[2] / forward_length];
	}
	if forward[0] * row2[0] + forward[1] * row2[1] + forward[2] * row2[2] < 0.0 {
		forward = [-forward[0], -forward[1], -forward[2]];
	}
	let determinant = read_determinant(xyz(row0), xyz(row1), xyz(row3));
	if determinant.abs() < 1e-12 {
		return ToonFrameCamera { position: [0.0; 4], forward, is_mirrored };
	}
	let constant = [-row0[3], -row1[3], -row3[3]];
	let position_x = read_determinant([(constant[0]), (row0[1]), (row0[2])], [(constant[1]), (row1[1]), (row1[2])], [(constant[2]), (row3[1]), (row3[2])]) / determinant;
	let position_y = read_determinant([(row0[0]), (constant[0]), (row0[2])], [(row1[0]), (constant[1]), (row1[2])], [(row3[0]), (constant[2]), (row3[2])]) / determinant;
	let position_z = read_determinant([(row0[0]), (row0[1]), (constant[0])], [(row1[0]), (row1[1]), (constant[1])], [(row3[0]), (row3[1]), (constant[2])]) / determinant;
	ToonFrameCamera { position: [position_x, position_y, position_z, 1.0], forward, is_mirrored }
}

//==============================================================================
/// 보기와 투영 행렬에서 보기 돌림 3x3 읽기. (열 차례, 행이 오른쪽, 위, 뒤, 매트캡의 보기 공간 노멀을 셀 때)
/// - 오른쪽은 행 0 의 xyz 에서 보는 방향 몫을 뺀 것이다. (대칭 원근과 직교, 화면 사각형으로 옮긴 투영 모두)
///
/// # 인자
/// - `view_projection_matrix`: 보기와 투영 행렬.
/// - `forward`: 보는 방향. (read_frame_camera 의 forward)
///
/// # 돌려줌
/// mat3 의 수 9. (열 차례)
//==============================================================================
pub fn read_view_rotation(view_projection_matrix: &Matrix4, forward: [f64; 3]) -> [f64; 9] {
	let elements = view_projection_matrix.read_elements();
	let row_x = [elements[0], elements[4], elements[8]];
	let along = row_x[0] * forward[0] + row_x[1] * forward[1] + row_x[2] * forward[2];
	let mut right = [row_x[0] - forward[0] * along, row_x[1] - forward[1] * along, row_x[2] - forward[2] * along];
	let right_length = crate::base::trigonometry::hypot_list(&right);
	right = if right_length > 0.000001 { [right[0] / right_length, right[1] / right_length, right[2] / right_length] } else { [1.0, 0.0, 0.0] };
	let up = [right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2], right[0] * forward[1] - right[1] * forward[0]];
	[right[0], up[0], -forward[0], right[1], up[1], -forward[1], right[2], up[2], -forward[2]]
}

//==============================================================================
/// 카메라 기울임을 되돌리는 각 읽기. (유니티 툰 셰이더의 천사 고리 Camera Rolling Stabilizer 와 같은 셈, 원본 readCameraRoll)
/// - 카메라 오른쪽(보기 돌림의 행 0)과 수평 오른쪽 축이 이루는 각 roll, 오른쪽의 y 가 음수면 쪽 dir 이 -1, 돌려주는 각은 -(dir x roll) 이다.
/// - 유니티는 왼손 좌표라 수평 오른쪽 축이 cross(뒤, 위) 이고, 엔진은 오른손 좌표라 같은 쪽이 cross(앞, 위) 다. 거울에 비친 프레임이면 축을 뒤집는다. (유니티 툰 셰이더의 mirrorFlag)
/// - 바로 위나 아래를 보면 수평 축이 없어 0 이다.
///
/// # 인자
/// - `view_rotation`: mat3 의 수 9. (read_view_rotation 의 결과, 열 차례)
/// - `is_mirrored`: 보기 행렬이 거울에 비쳤는지. (read_frame_camera 의 is_mirrored)
///
/// # 돌려줌
/// 천사 고리 UV 를 (0.5, 0.5) 둘레로 돌릴 각. (라디안)
//==============================================================================
pub fn read_camera_roll(view_rotation: &[f32; 9], is_mirrored: bool) -> f64 {
	let right = [view_rotation[0], view_rotation[3], view_rotation[6]];
	let forward = [-view_rotation[2], -view_rotation[5], -view_rotation[8]];
	let axis_sign = if is_mirrored { -1.0 } else { 1.0 };
	let right_axis = [-forward[2] * axis_sign, 0.0, forward[0] * axis_sign];
	let axis_length = (right_axis[0] * right_axis[0] + right_axis[1] * right_axis[1] + right_axis[2] * right_axis[2]).sqrt();
	let right_length = (right[0] * right[0] + right[1] * right[1] + right[2] * right[2]).sqrt();
	if axis_length < 0.000001 || right_length < 0.000001 {
		return 0.0;
	}
	let cosine = (right_axis[0] * right[0] + right_axis[1] * right[1] + right_axis[2] * right[2]) / (axis_length * right_length);
	let roll = cosine.clamp(-1.0, 1.0).acos();
	let direction = if right[1] < 0.0 { -1.0 } else { 1.0 };
	(-(direction * roll)) as f64
}

//==============================================================================
/// 해 그림자 치우침 셈하기. (ShadowMap 의 텍셀 단위 치우침을 셰이더가 쓰는 깊이와 월드 거리로, 원본 readShadowBias)
/// - 텍셀 하나의 월드 크기는 2 / (빛 행렬 첫 줄의 길이 x 해상도), 월드 1 의 깊이(0 ~ 1)는 셋째 줄의 길이 / 2. (직교 빛 행렬, 보기 부분은 강체)
///   유니티 URP 가 방향광의 텍셀 크기를 2 / 투영 m00 / 해상도로 셈하는 것과 같다.
///
/// # 인자
/// - `light_view_projection_matrix`: 빛 보기 투영 행렬.
/// - `resolution`: 그림자 판 한 변의 텍셀 수.
/// - `depth_bias`: 깊이 치우침. (텍셀 단위)
/// - `normal_bias`: 노멀 치우침. (텍셀 단위)
/// - `filter_radius`: 거르기 반지름. (텍셀, 3x3 PCF 는 1.5, read_shadow_filter_radius, 원본은 기본값 인자 SHADOW_FILTER_RADIUS)
///
/// # 돌려줌
/// [깊이 치우침 (0 ~ 1 깊이), 노멀 치우침 (월드 거리), 기울기 1 의 치우침 (0 ~ 1 깊이), 기울기 상한]
//==============================================================================
fn read_shadow_bias(light_view_projection_matrix: &Matrix4, resolution: i32, depth_bias: f64, normal_bias: f64, filter_radius: f64) -> [f64; 4] {
	let elements = light_view_projection_matrix.read_elements();
	let width_scale = crate::base::trigonometry::hypot_list(&[elements[0], elements[4], elements[8]]);
	let depth_scale = crate::base::trigonometry::hypot_list(&[elements[2], elements[6], elements[10]]) * 0.5;
	let texel_world_size = 2.0 / (width_scale.max(1e-6) * resolution.max(1) as f64);
	[depth_bias * filter_radius * texel_world_size * depth_scale, normal_bias * filter_radius * texel_world_size, SHADOW_SLOPE_BIAS * texel_world_size * depth_scale, SHADOW_MAXIMUM_SLOPE]
}

//==============================================================================
/// 껍데기 바깥선에 곱할 해의 색 읽기. (유니티 툰 셰이더 바깥선과 같이 세기가 1 이상이면 세기로 나눈다, 세기는 0.299 R + 0.587 G + 0.114 B)
//==============================================================================
fn read_outline_light_color(sun_color: [f64; 3]) -> [f64; 3] {
	let intensity = 0.299 * sun_color[0] + 0.587 * sun_color[1] + 0.114 * sun_color[2];
	if intensity < 1.0 {
		sun_color
	}
	else {
		[sun_color[0] / intensity, sun_color[1] / intensity, sun_color[2] / intensity]
	}
}

//==============================================================================
/// UV 꼭짓점 배열 짓기. (2 번 UV 가 없으면 점마다 UV 2, 있으면 UV 와 2 번 UV 를 섞어 4, 셰이더의 vertexUv 는 vec4 라 2 개만 올리면 zw 는 (0, 1))
///
/// # 인자
/// - `uv_data`: UV. (점마다 2)
/// - `uv1_data`: 2 번 UV. (점마다 2, 없으면 None)
/// - `vertex_count`: 점 수.
///
/// # 돌려줌
/// 점마다 2 나 4.
//==============================================================================
pub fn read_uv_data(uv_data: &[f32], uv1_data: Option<&[f32]>, vertex_count: usize) -> Vec<f32> {
	match uv1_data {
		None => {
			uv_data[..vertex_count * 2].to_vec()
		}
		Some(uv1_data) => {
			let mut data = vec![0.0f32; vertex_count * 4];
			for vertex_index in 0..vertex_count {
				data[vertex_index * 4] = uv_data[vertex_index * 2];
				data[vertex_index * 4 + 1] = uv_data[vertex_index * 2 + 1];
				data[vertex_index * 4 + 2] = uv1_data[vertex_index * 2];
				data[vertex_index * 4 + 3] = uv1_data[vertex_index * 2 + 1];
			}
			data
		}
	}
}

//==============================================================================
/// 껍데기 꼭짓점 배열 짓기. (점마다 바탕 자리 3 과 미는 쪽 3, 미는 쪽은 사본 자리 - 바탕 자리)
/// - 바탕 자리가 없거나 길이가 다르면(GLB 에 지어 둔 껍데기) 사본 자리를 바탕으로 두고 미는 쪽은 0 이다. (굵기 배를 걸지 않는다)
///
/// # 인자
/// - `outline_vertex_data`: 지은 굵기로 민 사본 자리. (3 씩)
/// - `outline_base_data`: 밀기 전 바탕 자리. (3 씩, 길이가 다르면 사본 자리를 바탕으로 둔다)
///
/// # 돌려줌
/// 점마다 6 개.
//==============================================================================
pub fn read_outline_vertex_data(outline_vertex_data: &[f32], outline_base_data: &[f32]) -> Vec<f32> {
	let point_count = outline_vertex_data.len() / 3;
	let has_base = outline_base_data.len() == outline_vertex_data.len();
	let mut data = vec![0.0f32; point_count * 6];
	for point_index in 0..point_count {
		for axis in 0..3 {
			let outline_value = outline_vertex_data[point_index * 3 + axis];
			let base_value = if has_base { outline_base_data[point_index * 3 + axis] } else { outline_value };
			data[point_index * 6 + axis] = base_value;
			data[point_index * 6 + 3 + axis] = outline_value - base_value;
		}
	}
	data
}

//==============================================================================
/// 스포트라이트 원뿔의 각 감쇠 배와 덧셈. (glTF KHR_lights_punctual, 각 감쇠는 clamp(cos 각 x 배 + 덧셈, 0, 1) 의 제곱)
//==============================================================================
fn read_spot_cone(inner_cone_angle: f64, outer_cone_angle: f64) -> (f64, f64) {
	let outer_cosine = outer_cone_angle.cos();
	let cone_scale = 1.0 / (inner_cone_angle.min(outer_cone_angle).cos() - outer_cosine).max(0.001);
	(cone_scale, -outer_cosine * cone_scale)
}

//==============================================================================
/// 평면에 비친 행렬 짓기. (평면 위 한 점과 노멀, 평면 거울의 모형이나 보기 행렬에 곱한다)
/// - 비친 행렬로 그리면 감기가 뒤집힌다. ToonRenderer 는 모형 행렬의 행렬식이 음수면 스스로 앞면을 뒤집는다. (is_mirrored 로 정할 수도 있다)
///
/// # 인자
/// - `plane_point`: 평면 위 한 점. ([x, y, z])
/// - `plane_normal`: 평면의 노멀. ([x, y, z], 길이는 상관없다)
///
/// # 돌려줌
/// 평면에 비친 행렬.
//==============================================================================
pub fn create_reflection_matrix(plane_point: [f64; 3], plane_normal: [f64; 3]) -> Matrix4 {
	let length = (plane_normal[0] * plane_normal[0] + plane_normal[1] * plane_normal[1] + plane_normal[2] * plane_normal[2]).sqrt();
	let (normal_x, normal_y, normal_z) = if length > 0.0 { (plane_normal[0] / length, plane_normal[1] / length, plane_normal[2] / length) } else { (0.0, 1.0, 0.0) };
	let distance = normal_x * plane_point[0] + normal_y * plane_point[1] + normal_z * plane_point[2];
	let mut matrix = Matrix4::create_identity();
	let elements = &mut matrix.elements;
	elements[0] = (1.0 - 2.0 * normal_x * normal_x) as f32;
	elements[1] = (-2.0 * normal_x * normal_y) as f32;
	elements[2] = (-2.0 * normal_x * normal_z) as f32;
	elements[4] = (-2.0 * normal_y * normal_x) as f32;
	elements[5] = (1.0 - 2.0 * normal_y * normal_y) as f32;
	elements[6] = (-2.0 * normal_y * normal_z) as f32;
	elements[8] = (-2.0 * normal_z * normal_x) as f32;
	elements[9] = (-2.0 * normal_z * normal_y) as f32;
	elements[10] = (1.0 - 2.0 * normal_z * normal_z) as f32;
	elements[12] = (2.0 * distance * normal_x) as f32;
	elements[13] = (2.0 * distance * normal_y) as f32;
	elements[14] = (2.0 * distance * normal_z) as f32;
	matrix
}

//==============================================================================
/// 행렬의 가장 큰 크기. (세 축 길이 가운데 큰 것, 원본 readMaximumScale 의 Math.hypot 과 같은 hypot_list)
//==============================================================================
fn read_maximum_scale(matrix: &Matrix4) -> f64 {
	read_maximum_scale_of(&matrix.elements)
}

//==============================================================================
/// 행렬 수 16 개의 가장 큰 크기. (원본 readMaximumScale)
//==============================================================================
fn read_maximum_scale_of(elements: &[f32]) -> f64 {
	let elements: Vec<f64> = elements[..16].iter().map(|&element| element as f64).collect();
	let scale_x = crate::base::trigonometry::hypot_list(&[elements[0], elements[1], elements[2]]);
	let scale_y = crate::base::trigonometry::hypot_list(&[elements[4], elements[5], elements[6]]);
	let scale_z = crate::base::trigonometry::hypot_list(&[elements[8], elements[9], elements[10]]);
	scale_x.max(scale_y).max(scale_z)
}

//==============================================================================
/// 꼭짓점 배열의 경계 구. (자리 셋씩, 가운데는 상자의 가운데)
//==============================================================================
fn read_bounding_sphere(positions: &[f32], stride: usize) -> ([f64; 3], f64) {
	let mut minimum = [f64::MAX; 3];
	let mut maximum = [f64::MIN; 3];
	for point in positions.chunks(stride) {
		if point.len() < 3 {
			continue;
		}
		for axis in 0..3 {
			minimum[axis] = minimum[axis].min(point[axis] as f64);
			maximum[axis] = maximum[axis].max(point[axis] as f64);
		}
	}
	if minimum[0] > maximum[0] {
		return ([0.0; 3], 0.0);
	}
	let center = [(minimum[0] + maximum[0]) * 0.5, (minimum[1] + maximum[1]) * 0.5, (minimum[2] + maximum[2]) * 0.5];
	// 원본처럼 double 로 빼고 Math.hypot 으로 잰다.
	let mut radius: f64 = 0.0;
	for point in positions.chunks(stride) {
		if point.len() < 3 {
			continue;
		}
		let delta = [point[0] as f64 - center[0], point[1] as f64 - center[1], point[2] as f64 - center[2]];
		radius = radius.max(crate::base::trigonometry::hypot_list(&delta));
	}
	(center, radius)
}

//==============================================================================
/// RGBA 텍스처 올리기. (create_texture 와 흰 텍스처가 함께 쓴다, 선형 색 공간의 색 텍스처는 SRGB8_ALPHA8)
//==============================================================================
fn upload_texture(gl: &crate::GlContext, width: u32, height: u32, pixels: &[u8], options: ToonTextureOptions, color_space: ColorSpace) -> Result<GlTexture, String> {
	let byte_count = width as usize * height as usize * 4;
	if width == 0 || height == 0 || pixels.len() < byte_count {
		return Err(format!("텍스처 바이트가 모자란다: {} x {} 에 {} 바이트", width, height, pixels.len()));
	}
	unsafe {
		let texture = crate::core::glstatecache::create_texture(gl)?;
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + BASE_COLOR_TEXTURE_UNIT);
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		// 선형 색 공간의 색 텍스처는 sRGB 형식으로 올려 GPU 가 선형으로 풀어 읽게 한다. (감마 색 공간은 지금까지처럼 RGBA)
		let internal_format = read_texture_internal_format(options, color_space);
		gl.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, width as i32, height as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&pixels[..byte_count])));
		apply_texture_parameters(gl, options);
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		Ok(texture)
	}
}

//==============================================================================
/// 다 올린 밉맵 텍스처에 품질(이방성, 해상도 한계)을 걸고 다시 걸기 목록에 넣기. (create_texture 와 ToonTextureFuture 가 같이 쓴다, 밉맵이 아니면 하지 않는다)
/// - 원본은 올리는 자리에서 건다. 처음 값이면 아무것도 걸지 않아 GL 호출이 같다.
//==============================================================================
fn apply_uploaded_texture_quality(gl: &crate::GlContext, texture_quality_tracker: &TextureQualityTracker, texture: GlTexture, width: u32, height: u32, options: ToonTextureOptions) {
	if !options.is_mipmapped {
		return;
	}
	let requested_anisotropy = crate::graphics3d::texturequality::read_requested_texture_anisotropy(options.is_filtered, options.anisotropy);
	let level_count = read_texture_level_count(width, height);
	let texture_quality = read_texture_quality();
	let base_level = texture_quality.mipmap_limit.min(level_count as i32 - 1).max(0);
	let anisotropy = crate::graphics3d::texturequality::read_texture_anisotropy(requested_anisotropy, texture_quality.anisotropy_quality);
	if anisotropy > 0.0 || base_level > 0 {
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + BASE_COLOR_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			apply_bound_texture_quality(gl, requested_anisotropy, level_count, texture_quality.anisotropy_quality, texture_quality.mipmap_limit, false);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}
	texture_quality_tracker.add(texture, requested_anisotropy, level_count, texture_quality.change_serial);
}

//==============================================================================
/// 묶인 텍스처에 밉맵과 거르기, 감싸기 걸기. (upload_texture 와 ToonTextureFuture 가 다 올린 뒤 부른다)
///
/// # 인자
/// - `gl`: GL 컨텍스트. (TEXTURE_2D 에 텍스처가 묶여 있다)
/// - `options`: 밉맵, 되풀이, 고르게 읽기.
//==============================================================================
unsafe fn apply_texture_parameters(gl: &crate::GlContext, options: ToonTextureOptions) {
	unsafe {
		let wrap = if options.is_repeated { glow::REPEAT } else { glow::CLAMP_TO_EDGE };
		let magnify_filter = if options.is_filtered { glow::LINEAR } else { glow::NEAREST };
		let mut minify_filter = magnify_filter;
		if options.is_mipmapped {
			gl.generate_mipmap(glow::TEXTURE_2D);
			minify_filter = if options.is_filtered { glow::LINEAR_MIPMAP_LINEAR } else { glow::NEAREST_MIPMAP_NEAREST };
		}
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, minify_filter as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, magnify_filter as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, wrap as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, wrap as i32);
	}
}

//==============================================================================
/// 텍스처 내부 형식 고르기. (선형 색 공간의 색 텍스처는 SRGB8_ALPHA8, 선형의 자료는 RGBA8, 감마는 RGBA, upload_texture 와 같다)
//==============================================================================
fn read_texture_internal_format(options: ToonTextureOptions, color_space: ColorSpace) -> u32 {
	if color_space == ColorSpace::Linear {
		return if options.is_color_data { glow::SRGB8_ALPHA8 } else { glow::RGBA8 };
	}
	glow::RGBA
}

/// create_texture_async 가 한 프레임에 올리는 바이트의 기본값. (넘는 그림은 줄 띠로 나눠 프레임마다 올린다, 4 MiB 는 1024 x 1024 RGBA 한 장, 원본과 같다)
const TOON_TEXTURE_UPLOAD_BYTES_PER_FRAME: usize = 4 * 1024 * 1024;

//==============================================================================
/// 풀린 텍스처 그림. (데스크탑은 곧은 알파 RGBA 픽셀, 웹은 브라우저가 푼 ImageBitmap)
//==============================================================================
enum ToonTextureSource {
	#[cfg(not(target_arch = "wasm32"))]
	Pixels(Vec<u8>),
	#[cfg(target_arch = "wasm32")]
	Bitmap(web_sys::ImageBitmap),
}

//==============================================================================
/// 올리는 중인 텍스처. (줄 띠로 나눠 올릴 때 다음 줄을 기억한다)
//==============================================================================
struct ToonTextureUpload {
	width: u32,
	height: u32,
	source: ToonTextureSource,
	/// 지어 둔 텍스처. (나눠 올리는 첫 띠에서 짓는다)
	texture: Option<GlTexture>,
	/// 다음에 올릴 줄.
	next_row: u32,
}

/// 웹에서 애셋 주소를 받는 퓨처. (엔진의 공용 받기 fetch_bytes, 바이트와 응답의 content-type)
#[cfg(target_arch = "wasm32")]
type ToonTextureFetchFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Result<(Vec<u8>, Option<String>), String>>>>;

//==============================================================================
/// 맡긴 그림 풀기. (데스크탑은 그림 풀기 일꾼 스레드, 웹은 주소 받기와 createImageBitmap 의 프로미스)
//==============================================================================
enum ToonTextureDecode {
	#[cfg(not(target_arch = "wasm32"))]
	Worker(crate::core::imagedecodepool::ImageDecodeJob),
	#[cfg(target_arch = "wasm32")]
	Fetch(ToonTextureFetchFuture),
	#[cfg(target_arch = "wasm32")]
	Browser(std::pin::Pin<Box<wasm_bindgen_futures::JsFuture>>),
}

//==============================================================================
/// 비동기로 짓는 텍스처를 기다리는 퓨처. (ToonRenderer::create_texture_async 와 create_texture_async_from_path 가 돌려준다, 원본 createTextureAsync 의 프로미스)
/// - 엔진 작업 안에서 await 한다. 그림 풀기가 끝날 때까지와 나눠 올리는 띠 사이에는 스스로 깨워 다음 프레임에 다시 본다.
/// - GL 은 텍스처를 지을 때 받은 컨텍스트를 약한 참조로 들고 프레임마다 다시 잡는다. (그사이 그래픽이 사라지면 실패로 끝난다)
/// - 다 끝나기 전에 놓으면 나눠 올리던 텍스처는 지운다.
///
/// # 예제
/// 엔진 작업 안에서 그림 파일을 뒤에서 풀어 텍스처로 짓기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{EngineContext, ToonRenderer, ToonTextureOptions};
///
/// async fn load_base_color(engine_context: &mut EngineContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
/// 	let bytes = engine_context.with(|engine| engine.request_asset_bytes("examples/assets/atlas/icons.png")).await?;
/// 	let texture_future = engine_context.with_graphic(|_, graphic| renderer.create_texture_async(graphic.get_gl(), bytes.to_vec(), ToonTextureOptions::default()));
/// 	texture_future.ok_or_else(|| String::from("no graphic"))?.await
/// }
/// ```
//==============================================================================
pub struct ToonTextureFuture {
	/// 텍스처를 지을 GL 컨텍스트. (Graphic 이 지은 것의 약한 참조)
	gl_owner: Option<std::rc::Weak<glow::Context>>,
	options: ToonTextureOptions,
	color_space: ColorSpace,
	upload_bytes_per_frame: usize,
	decode: Option<ToonTextureDecode>,
	upload: Option<ToonTextureUpload>,
	/// 이미 정해진 결과. (그 자리에서 끝난 것)
	result: Option<Result<GlTexture, String>>,
	/// 다 올린 밉맵 텍스처를 넣을 품질 다시 걸기 목록. (지은 툰 렌더러의 것)
	texture_quality_tracker: std::rc::Rc<TextureQualityTracker>,
}

impl ToonTextureFuture {
	//==============================================================================
	/// 한 프레임에 올릴 바이트 정하기. (원본 createTextureAsync 의 uploadBytesPerFrame, 기다리기 전에 부른다)
	///
	/// # 인자
	/// - `upload_bytes_per_frame`: 한 프레임에 올릴 바이트. (기본 4194304 곧 4 MiB, 0 이나 usize::MAX 면 나누지 않는다)
	///
	/// # 돌려줌
	/// 바꾼 퓨처.
	///
	/// # 예제
	/// 256 KiB 씩 나눠 올리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ToonRenderer, ToonTextureFuture, ToonTextureOptions};
	///
	/// fn start_upload(gl: &GlContext, renderer: &ToonRenderer, bytes: Vec<u8>) -> ToonTextureFuture {
	/// 	renderer.create_texture_async(gl, bytes, ToonTextureOptions::default()).with_upload_bytes_per_frame(256 * 1024)
	/// }
	/// ```
	//==============================================================================
	pub fn with_upload_bytes_per_frame(mut self, upload_bytes_per_frame: usize) -> ToonTextureFuture {
		self.upload_bytes_per_frame = upload_bytes_per_frame;
		self
	}

	//==============================================================================
	/// 풀기가 끝났는지 보기. (끝났으면 올릴 그림, 실패면 까닭, 아직이면 Pending)
	//==============================================================================
	fn poll_decode(&mut self, context: &mut std::task::Context<'_>) -> std::task::Poll<Result<ToonTextureUpload, String>> {
		let Some(decode) = self.decode.as_mut() else {
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 이미 끝난 퓨처를 다시 기다렸다")));
		};
		match decode {
			#[cfg(not(target_arch = "wasm32"))]
			ToonTextureDecode::Worker(image_decode_job) => {
				if image_decode_job.has_worker() && !image_decode_job.is_finished() {
					context.waker().wake_by_ref();
					return std::task::Poll::Pending;
				}
				let (_, result) = image_decode_job.take_result();
				self.decode = None;
				std::task::Poll::Ready(result.map(|(width, height, pixels)| ToonTextureUpload { width, height, source: ToonTextureSource::Pixels(pixels), texture: None, next_row: 0 }))
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureDecode::Fetch(fetch_future) => {
				let fetch_result = match std::future::Future::poll(fetch_future.as_mut(), context) {
					std::task::Poll::Pending => {
						return std::task::Poll::Pending;
					}
					std::task::Poll::Ready(fetch_result) => {
						fetch_result
					}
				};
				self.decode = None;
				// 받은 바이트는 바이트 길과 같이 브라우저에 풀기를 맡긴다.
				match fetch_result.and_then(|(bytes, _)| start_browser_bitmap_decode(&bytes)) {
					Ok(bitmap_future) => {
						self.decode = Some(ToonTextureDecode::Browser(bitmap_future));
						self.poll_decode(context)
					}
					Err(error_message) => {
						std::task::Poll::Ready(Err(error_message))
					}
				}
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureDecode::Browser(bitmap_future) => {
				let bitmap_result = match std::future::Future::poll(bitmap_future.as_mut(), context) {
					std::task::Poll::Pending => {
						return std::task::Poll::Pending;
					}
					std::task::Poll::Ready(bitmap_result) => {
						bitmap_result
					}
				};
				self.decode = None;
				let bitmap = bitmap_result.ok().and_then(|value| wasm_bindgen::JsCast::dyn_into::<web_sys::ImageBitmap>(value).ok());
				std::task::Poll::Ready(match bitmap {
					Some(bitmap) => {
						Ok(ToonTextureUpload { width: bitmap.width(), height: bitmap.height(), source: ToonTextureSource::Bitmap(bitmap), texture: None, next_row: 0 })
					}
					None => {
						Err(String::from("ToonTextureFuture: 그림을 풀지 못했다"))
					}
				})
			}
		}
	}
}

//==============================================================================
/// 띠 하나 올리기. (첫 띠에서 텍스처를 짓고 자리를 잡는다, 마지막 띠 뒤에 밉맵과 거르기를 건다)
///
/// # 돌려줌
/// 다 올렸으면 true.
//==============================================================================
unsafe fn upload_texture_band(gl: &crate::GlContext, upload: &mut ToonTextureUpload, band_row_count: u32, options: ToonTextureOptions, color_space: ColorSpace) -> Result<bool, String> {
	unsafe {
		let row_start = upload.next_row;
		let row_count = band_row_count.min(upload.height - row_start);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + BASE_COLOR_TEXTURE_UNIT);
		match upload.texture {
			Some(texture) => {
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			}
			None => {
				let texture = crate::core::glstatecache::create_texture(gl)?;
				upload.texture = Some(texture);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
				gl.tex_image_2d(glow::TEXTURE_2D, 0, read_texture_internal_format(options, color_space) as i32, upload.width as i32, upload.height as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			}
		}
		match &upload.source {
			#[cfg(not(target_arch = "wasm32"))]
			ToonTextureSource::Pixels(pixels) => {
				let row_bytes = upload.width as usize * 4;
				let band_pixels = &pixels[row_start as usize * row_bytes..(row_start + row_count) as usize * row_bytes];
				gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, row_start as i32, upload.width as i32, row_count as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(band_pixels)));
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureSource::Bitmap(bitmap) => {
				// 그림 안의 띠는 UNPACK_SKIP_ROWS 로 고른다. (WebGL2, 원본과 같다)
				let skip_row_count = gl.get_parameter_i32(glow::UNPACK_SKIP_ROWS);
				gl.pixel_store_i32(glow::UNPACK_SKIP_ROWS, row_start as i32);
				gl.tex_sub_image_2d_with_image_bitmap_and_width_and_height(glow::TEXTURE_2D, 0, 0, row_start as i32, upload.width as i32, row_count as i32, glow::RGBA, glow::UNSIGNED_BYTE, bitmap);
				gl.pixel_store_i32(glow::UNPACK_SKIP_ROWS, skip_row_count);
			}
		}
		upload.next_row = row_start + row_count;
		let is_finished = upload.next_row >= upload.height;
		if is_finished {
			apply_texture_parameters(gl, options);
		}
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		Ok(is_finished)
	}
}

//==============================================================================
/// 한 번에 올리기. (나누지 않는 그림, 데스크탑은 create_texture 와 같은 upload_texture)
//==============================================================================
fn upload_texture_whole(gl: &crate::GlContext, upload: &ToonTextureUpload, options: ToonTextureOptions, color_space: ColorSpace) -> Result<GlTexture, String> {
	match &upload.source {
		#[cfg(not(target_arch = "wasm32"))]
		ToonTextureSource::Pixels(pixels) => {
			upload_texture(gl, upload.width, upload.height, pixels, options, color_space)
		}
		#[cfg(target_arch = "wasm32")]
		ToonTextureSource::Bitmap(bitmap) => {
			unsafe {
				let texture = crate::core::glstatecache::create_texture(gl)?;
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + BASE_COLOR_TEXTURE_UNIT);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
				gl.tex_image_2d_with_image_bitmap(glow::TEXTURE_2D, 0, read_texture_internal_format(options, color_space) as i32, glow::RGBA, glow::UNSIGNED_BYTE, bitmap);
				apply_texture_parameters(gl, options);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				Ok(texture)
			}
		}
	}
}

//==============================================================================
/// 브라우저에 그림 풀기 맡기기. (웹, createImageBitmap(Blob, premultiplyAlpha none, colorSpaceConversion none), 방향은 기본값 from-image)
//==============================================================================
#[cfg(target_arch = "wasm32")]
fn start_browser_bitmap_decode(bytes: &[u8]) -> Result<std::pin::Pin<Box<wasm_bindgen_futures::JsFuture>>, String> {
	let byte_array = js_sys::Uint8Array::from(bytes);
	let blob = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&byte_array)).map_err(|_| String::from("ToonRenderer: Blob 을 짓지 못했다"))?;
	let bitmap_options = web_sys::ImageBitmapOptions::new();
	bitmap_options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);
	bitmap_options.set_color_space_conversion(web_sys::ColorSpaceConversion::None);
	let window = web_sys::window().ok_or_else(|| String::from("ToonRenderer: window 가 없다"))?;
	let promise = window.create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &bitmap_options).map_err(|_| String::from("ToonRenderer: createImageBitmap 을 부르지 못했다"))?;
	Ok(Box::pin(wasm_bindgen_futures::JsFuture::from(promise)))
}

impl std::future::Future for ToonTextureFuture {
	type Output = Result<GlTexture, String>;

	//==============================================================================
	/// 풀기와 올리기 보기. (풀리면 그 프레임에 첫 띠를 올리고, 나머지 띠는 프레임마다 하나씩, 다 올리면 텍스처)
	//==============================================================================
	fn poll(self: std::pin::Pin<&mut ToonTextureFuture>, context: &mut std::task::Context<'_>) -> std::task::Poll<Result<GlTexture, String>> {
		let this = self.get_mut();
		if let Some(result) = this.result.take() {
			return std::task::Poll::Ready(result);
		}
		if this.upload.is_none() {
			match this.poll_decode(context) {
				std::task::Poll::Pending => {
					return std::task::Poll::Pending;
				}
				std::task::Poll::Ready(Err(error_message)) => {
					return std::task::Poll::Ready(Err(error_message));
				}
				std::task::Poll::Ready(Ok(upload)) => {
					this.upload = Some(upload);
				}
			}
		}
		let Some(gl_owner) = this.gl_owner.as_ref().and_then(|gl_owner| gl_owner.upgrade()) else {
			this.upload = None;
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 텍스처를 지을 GL 컨텍스트가 사라졌다")));
		};
		let gl = crate::core::glcontext::GlContext::from_context(&gl_owner);
		let Some(upload) = this.upload.as_mut() else {
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 올릴 그림이 없다")));
		};
		let byte_count = upload.width as usize * upload.height as usize * 4;
		if upload.width == 0 || upload.height == 0 {
			this.upload = None;
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 그림 크기가 0 이다")));
		}
		let is_split = this.upload_bytes_per_frame > 0 && this.upload_bytes_per_frame != usize::MAX && byte_count > this.upload_bytes_per_frame;
		if !is_split {
			let result = upload_texture_whole(gl, upload, this.options, this.color_space);
			if let Ok(texture) = result {
				apply_uploaded_texture_quality(gl, &this.texture_quality_tracker, texture, upload.width, upload.height, this.options);
			}
			this.close_upload();
			return std::task::Poll::Ready(result);
		}
		let band_row_count = (this.upload_bytes_per_frame / (upload.width as usize * 4)).max(1).min(u32::MAX as usize) as u32;
		match unsafe { upload_texture_band(gl, upload, band_row_count, this.options, this.color_space) } {
			Ok(true) => {
				let texture = upload.texture.take();
				if let Some(texture) = texture {
					apply_uploaded_texture_quality(gl, &this.texture_quality_tracker, texture, upload.width, upload.height, this.options);
				}
				this.close_upload();
				std::task::Poll::Ready(texture.ok_or_else(|| String::from("ToonTextureFuture: 텍스처가 없다")))
			}
			Ok(false) => {
				context.waker().wake_by_ref();
				std::task::Poll::Pending
			}
			Err(error_message) => {
				this.delete_pending_texture();
				std::task::Poll::Ready(Err(error_message))
			}
		}
	}
}

impl ToonTextureFuture {
	//==============================================================================
	/// 올린 그림 놓기. (웹은 ImageBitmap 을 닫는다)
	//==============================================================================
	fn close_upload(&mut self) {
		if let Some(upload) = self.upload.take() {
			#[cfg(target_arch = "wasm32")]
			{
				let ToonTextureSource::Bitmap(bitmap) = &upload.source;
				bitmap.close();
			}
			let _ = upload;
		}
	}

	//==============================================================================
	/// 나눠 올리던 텍스처 지우기. (다 올리기 전에 놓거나 실패했을 때)
	//==============================================================================
	fn delete_pending_texture(&mut self) {
		let texture = self.upload.as_mut().and_then(|upload| upload.texture.take());
		if let (Some(texture), Some(gl_owner)) = (texture, self.gl_owner.as_ref().and_then(|gl_owner| gl_owner.upgrade())) {
			unsafe {
				crate::core::glstatecache::delete_texture(crate::core::glcontext::GlContext::from_context(&gl_owner), texture);
			}
		}
		self.close_upload();
	}
}

impl Drop for ToonTextureFuture {
	//==============================================================================
	/// 놓기. (나눠 올리던 텍스처는 지운다)
	//==============================================================================
	fn drop(&mut self) {
		self.delete_pending_texture();
	}
}

impl ToonRenderer {
	//==============================================================================
	/// 셰이더 소스. ((정점, 조각) 세 벌: 몸, 바깥선, 그림자 깊이, 기본 프로그램)
	///
	/// # 돌려줌
	/// (정점, 조각) 소스 세 벌. (몸, 바깥선, 그림자 깊이)
	//==============================================================================
	pub fn read_program_sources() -> [(String, String); 3] {
		ToonRenderer::read_material_program_sources(None, None, false, read_engine_color_space(), false)
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴의 셰이더 소스. ((정점, 조각) 세 벌, 어트리뷰트 자리는 compose_toon_program_sources 의 attribute_locations)
	///
	/// # 인자
	/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `is_ambient_occlusion`: 모서리 어둠을 켠 프레임의 몸 프로그램인지. (원본 기본 false, set_ambient_occlusion_texture 로 텍스처를 건 프레임은 이 몸 프로그램을 쓴다)
	/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, 렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃(TOON_MORPH_GLSL)을 넣은 프로그램인지. (원본 기본 false, 모프 가중치를 쓰는 그리기는 이 프로그램으로 그린다)
	///
	/// # 돌려줌
	/// (정점, 조각) 소스 세 벌. (몸, 바깥선, 그림자 깊이)
	//==============================================================================
	pub fn read_material_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, is_morphed: bool) -> [(String, String); 3] {
		let source_list = ToonRenderer::read_variant_program_sources(material, instance_layout, is_ambient_occlusion, color_space, is_morphed, None, 0, false);
		let mut source_iterator = source_list.into_iter();
		let mut next_pair = || source_iterator.next().unwrap_or_default();
		[next_pair(), next_pair(), next_pair()]
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴과 그리기 낱말로 렌더러가 그 그리기에 짓는 것과 같은 셰이더 소스. (원본 readProgramSources 의 featureMask, lightFeatureMask, isShadowAlphaTested 를 받는 길)
	/// - 렌더러가 링크하는 소스와 바이트까지 같아 미리 지을 때(브라우저 프로그램 캐시나 드라이버의 셰이더 캐시)에 걸린다. 낱말을 주지 않으면 read_material_program_sources 와 같다.
	///
	/// # 인자
	/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `is_ambient_occlusion`: 모서리 어둠을 켠 프레임의 몸 프로그램인지.
	/// - `color_space`: 색 공간. (렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃을 넣은 프로그램인지. (feature_mask 에 모프 비트가 있으면 그것도 같은 뜻이다)
	/// - `feature_mask`: 몸의 그리기 낱말. (None 이면 모든 갈래를 켠 몸, 렌더러가 그리기 꼴로 정하는 기능 비트와 같은 값을 주면 렌더러가 그 그리기에 짓는 몸과 같은 소스다)
	///   비트 i 는 baseTexture, emissiveTexture, decalTexture, matcap, angelRing, shadow, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, alphaTest 차례이고, 1073741824 는 모프 타깃이다. (모프 비트가 있으면 is_morphed 와 같다, alphaTest 는 alpha_cutoff 를 준 그리기)
	/// - `light_feature_mask`: 몸의 빛 낱말. (feature_mask 가 Some 일 때만 본다, 비트 i 는 rampTexture, shadeStops, rim, shadeRim, intensityLimit, pointSpot, pointDecay, pointRange, pointLights, specular 차례, pointLights 는 셰이더에 넘기는 점광이 있을 때, specular 는 하이라이트 세기가 0 보다 클 때)
	/// - `is_shadow_alpha_tested`: alpha_cutoff 를 준 그리기가 그림자를 드리우는지. (true 면 넷째로 알파 시험 그림자 깊이 소스를 붙인다)
	///
	/// # 돌려줌
	/// (정점, 조각) 소스. (몸, 바깥선, 그림자 깊이, is_shadow_alpha_tested 면 알파 시험 그림자 깊이까지)
	//==============================================================================
	pub fn read_variant_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, is_morphed: bool, feature_mask: Option<u32>, light_feature_mask: u32, is_shadow_alpha_tested: bool) -> Vec<(String, String)> {
		// 렌더러와 같은 셈: 모든 갈래를 켠 낱말은 기본 몸이고, 아니면 꺼진 갈래를 지운 몸이다. (툰 셰이더 vanilla/toon 의 패스마다, ensure_solid_variant, start_solid_program)
		let is_morphed_program = is_morphed || feature_mask.is_some_and(|feature_mask| feature_mask & TOON_DRAW_FEATURE_MORPH != 0);
		let toon_shader = read_toon_shader();
		let request = ShaderProgramRequest { material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: feature_mask, scene_keyword_mask: feature_mask.map(|_| light_feature_mask), is_morphed: is_morphed_program, is_ambient_occlusion, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		let mut request_list = vec![ShaderProgramRequest { pass: Some(ShaderPass::Forward), ..request }, ShaderProgramRequest { pass: Some(ShaderPass::Outline), ..request }, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), ..request }];
		if is_shadow_alpha_tested {
			request_list.push(ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..request });
		}
		request_list.iter().map(|request| toon_shader.read_program_sources(request).map(|sources| (sources.vertex_shader, sources.fragment_shader)).unwrap_or_default()).collect()
	}

	//==============================================================================
	/// 생성. (기본 세 프로그램을 짓는다, 색 공간은 엔진의 것)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 새 렌더러. 기본 프로그램이나 텍스처를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &crate::GlContext) -> Result<ToonRenderer, String> {
		ToonRenderer::new_with_options(gl, ToonRendererOptions::default())
	}

	//==============================================================================
	/// 꼴을 주어 생성. (원본 new ToonRenderer(gl, options), 기본 세 프로그램을 짓는다)
	/// - 색 공간은 생성 때 정하고 바뀌지 않는다. (get_color_space)
	///   Gamma(기본): 넘기는 색(꼭짓점 색, 틴트, 빛남 색, 데칼 색, 바깥선 색)과 색 텍스처는 sRGB 이고 바탕색, 틴트, 데칼은 sRGB 로 곱하고 섞은 뒤 pow(색, 2.2) 로 선형으로 바꿔 빛을 셈한다.
	///     화면에 낼 때 pow(1 / 2.2) 를 건다. (HDR 출력이면 선형 그대로)
	///   Linear: 색 텍스처를 sRGB 형식으로 올려 GPU 가 선형으로 풀고, 넘기는 색은 sRGB 표준 곡선(IEC 61966-2-1)으로 선형으로 바꿔 곱하고 섞는다. 화면에 낼 때 같은 곡선으로 sRGB 로 바꾼다.
	///     셰이더 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다. (ToonPostProcess, ToonScreenOutline 도 같은 값으로 짓는다)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	/// - `options`: 색 공간. (ToonRendererOptions)
	///
	/// # 돌려줌
	/// 새 렌더러. 기본 프로그램이나 텍스처를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn new_with_options(gl: &crate::GlContext, options: ToonRendererOptions) -> Result<ToonRenderer, String> {
		let color_space = options.color_space;
		let default_program_set = ToonRenderer::create_program_set(gl, None, None, color_space)?;
		let empty_shadow_texture = ToonRenderer::create_empty_shadow_texture(gl)?;
		let joint_block_buffer = JointBlockBuffer::new(gl)?;
		let white_texture = upload_texture(gl, 1, 1, &[255, 255, 255, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() }, ColorSpace::Gamma)?;
		let mut program_set_table = HashMap::new();
		program_set_table.insert((0, 0, false), Some(default_program_set));
		Ok(ToonRenderer {
			program_set_table,
			empty_shadow_texture,
			white_texture,
			view_projection_matrix: Matrix4::default(),
			frustum_planes: [[0.0, 0.0, 0.0, 1.0]; 6],
			camera_position: [0.0; 4],
			camera_forward: [0.0, 0.0, -1.0],
			is_frame_mirrored: false,
			light_set: ToonLightSet::new(),
			outline_color: [0.05, 0.05, 0.08, 1.0],
			is_hdr_output: false,
			frame_time: 0.0,
			shadow_input: None,
			is_shadow_pass: false,
			frame_serial: 1,
			frame_number: 0,
			frame_ring: RefCell::new(FrameRing::new()),
			joint_block_buffer,
			material_blocks: RefCell::new(BlockCache::new(MATERIAL_BLOCK_BINDING, MATERIAL_BLOCK_FLOAT_COUNT)),
			outline_blocks: RefCell::new(BlockCache::new(OUTLINE_BLOCK_BINDING, OUTLINE_BLOCK_FLOAT_COUNT)),
			batch_slots: RefCell::new(Vec::new()),
			shadow_batch_slots: RefCell::new(Vec::new()),
			batch_data: RefCell::new(Vec::new()),
			saved_state: None,
			instance_data: Vec::new(),
			frame_statistics: ToonFrameStatistics::default(),
			uniform_slot_table: RefCell::new(HashMap::new()),
			uniform_serial: Cell::new(1),
			screen_rect: None,
			is_scissor_applied: false,
			view_rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
			camera_roll: 0.0,
			outline_distance_scale: [0.0, 0.5, 4.0],
			outline_fade_distance: [0.0, 0.0],
			local_shadow_input: None,
			shadow_filter: ShadowFilter::Pcf3x3,
			is_shadow_enabled: true,
			is_local_shadow_enabled: true,
			is_shadow_filter_quality_following: true,
			is_shadow_enabled_quality_following: true,
			is_local_shadow_enabled_quality_following: true,
			feature_quality_mask: 0,
			quality_draw_feature_mask: 0,
			quality_light_feature_mask: 0,
			is_feature_mask_quality_following: true,
			applied_quality_change_serial: None,
			shadow_depth_sampler: Cell::new(None),
			color_space,
			texture_quality_tracker: std::rc::Rc::new(TextureQualityTracker::new()),
			ambient_occlusion_input: None,
			ambient_occlusion_program_table: HashMap::new(),
			solid_variant_table: HashMap::new(),
			depth_alpha_test_table: HashMap::new(),
			program_cache: ShaderProgramCache::new(),
			shader: read_toon_shader(),
			feature_light_cache: Cell::new((0, u64::MAX, 0)),
			draw_bounds: DrawBounds::Unknown,
			point_light_cull: PointLightCullCache { light_set_key: (0, u64::MAX), cullable_bits: 0, values: [0.0; TOON_MAXIMUM_POINT_LIGHTS * 4], origin: [0.0; 3] },
			is_camera_relative_rendering: false,
			is_relative_pass: false,
			render_origin: [0.0; 3],
			instance_buffer_shift: None,
			is_instance_origin_written: Cell::new(false),
		})
	}

	//==============================================================================
	/// 세 프로그램 짓기. (짓지 못하면 Err, 몸 프로그램의 텍스처 유닛을 정해 둔다)
	//==============================================================================
	fn create_program_set(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace) -> Result<ToonProgramSet, String> {
		let program_list = ToonRenderer::start_program_set(gl, material, instance_layout, color_space, false, false)?;
		ToonRenderer::finish_program_set(gl, program_list)
	}

	//==============================================================================
	/// 세 프로그램의 컴파일 시작. (원본 startProgramList, 몸, 바깥선, 깊이 순서, is_deferred 면 결과를 확인하지 않고 맡기기만 한다, 아니면 짓고 확인한다)
	/// - 모든 갈래를 켠 몸이 샘플러 한도를 넘으면 몸은 짓지 않고 바깥선, 깊이 둘만 돌려준다. (기기에 따라 링크가 실패하니 어느 기기에서나 짓지 않고, 그리기마다 켠 갈래만 지은 몸으로 그린다)
	//==============================================================================
	fn start_program_set(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, is_morphed: bool, is_deferred: bool) -> Result<Vec<ShaderProgram>, String> {
		let toon_shader = read_toon_shader();
		let request = ShaderProgramRequest { material: material.map(|material| material.get_material_base()), instance_layout, is_morphed, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		let mut program_list: Vec<ShaderProgram> = Vec::with_capacity(3);
		// 모든 갈래를 켠 몸이 샘플러 한도를 넘으면 짓지 않는다. (기기에 따라 링크가 실패하니 어느 기기에서나 짓지 않고, 그리기마다 켠 갈래만 지은 몸으로 그린다)
		let is_solid_over_limit = read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT > TOON_MAXIMUM_SOLID_SAMPLERS;
		let pass_list = [ShaderPass::Forward, ShaderPass::Outline, ShaderPass::ShadowCaster];
		for pass in pass_list.into_iter().skip(if is_solid_over_limit { 1 } else { 0 }) {
			let result = ShaderProgramCache::start_program(gl, &toon_shader, &ShaderProgramRequest { pass: Some(pass), ..request }, is_deferred);
			match result {
				Ok(program) => {
					program_list.push(program);
				}
				Err(error) => {
					ToonRenderer::delete_programs(gl, &program_list);
					return Err(error);
				}
			}
		}
		Ok(program_list)
	}

	//==============================================================================
	/// 맡긴 세 프로그램 끝내기. (원본 createProgramSet 의 finishBuild 와 유니폼 정하기, 실패하면 셋 다 지우고 Err)
	/// - 둘이면 바깥선과 깊이다. (모든 갈래를 켠 몸이 샘플러 한도를 넘어 짓지 않았다, start_program_set)
	//==============================================================================
	fn finish_program_set(gl: &crate::GlContext, program_list: Vec<ShaderProgram>) -> Result<ToonProgramSet, String> {
		for (index, program) in program_list.iter().enumerate() {
			if let Err(error) = program.finish_build(gl) {
				// 실패한 프로그램은 finish_build 가 지웠다. 나머지를 지운다.
				for (other_index, other) in program_list.iter().enumerate() {
					if other_index != index {
						other.destroy(gl);
					}
				}
				return Err(error);
			}
		}
		let has_solid = program_list.len() == 3;
		let mut program_iterator = program_list.into_iter();
		let solid_program = if has_solid { program_iterator.next() } else { None };
		let (Some(outline_program), Some(depth_program)) = (program_iterator.next(), program_iterator.next()) else {
			return Err(String::from("셰이더 프로그램 셋이 아님"));
		};
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			if let Some(solid_program) = solid_program.as_ref() {
				solid_program.use_program(gl);
				for (name, unit) in [("shadowTexture", SHADOW_TEXTURE_UNIT), ("baseColorTexture", BASE_COLOR_TEXTURE_UNIT), ("emissiveTexture", EMISSIVE_TEXTURE_UNIT), ("decalTexture", DECAL_TEXTURE_UNIT), ("rampTexture", RAMP_TEXTURE_UNIT), ("matcapTexture", MATCAP_TEXTURE_UNIT), ("localShadowTexture", LOCAL_SHADOW_TEXTURE_UNIT), ("angelRingTexture", ANGEL_RING_TEXTURE_UNIT), ("normalMapTexture", NORMAL_TEXTURE_UNIT), ("surfaceMaskTexture", MASK_TEXTURE_UNIT), ("shadeColorTexture", SHADE_COLOR_TEXTURE_UNIT), ("faceShadowTexture", FACE_SHADOW_TEXTURE_UNIT), ("hairShiftTexture", HAIR_SHIFT_TEXTURE_UNIT)] {
					gl.uniform_1_i32(solid_program.get_uniform_location(gl, name).as_ref(), unit as i32);
				}
				ToonRenderer::bind_frame_block(gl, solid_program);
				ToonRenderer::bind_uniform_block(gl, solid_program, MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
			}
			for program in [&outline_program, &depth_program] {
				ToonRenderer::bind_frame_block(gl, program);
			}
			ToonRenderer::bind_uniform_block(gl, &outline_program, OUTLINE_BLOCK_NAME, OUTLINE_BLOCK_BINDING);
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		Ok(ToonProgramSet {
			solid: solid_program.map(ToonProgramEntry::new),
			outline: ToonProgramEntry::new(outline_program),
			depth: ToonProgramEntry::new(depth_program),
		})
	}

	//==============================================================================
	/// 프로그램 여럿 지우기. (맡겨 두었다가 쓰지 않게 된 것, 짓다가 실패한 것)
	//==============================================================================
	fn delete_programs(gl: &crate::GlContext, program_list: &[ShaderProgram]) {
		for program in program_list {
			program.destroy(gl);
		}
	}

	//==============================================================================
	/// 프로그램의 프레임 블록을 바인딩 2 에 잇기. (원본 createProgramSet 의 bindBlock)
	//==============================================================================
	unsafe fn bind_frame_block(gl: &crate::GlContext, program: &ShaderProgram) {
		unsafe {
			ToonRenderer::bind_uniform_block(gl, program, FRAME_BLOCK_NAME, FRAME_BLOCK_BINDING);
		}
	}

	//==============================================================================
	/// 프로그램의 유니폼 블록을 바인딩 자리에 잇기. (원본 createProgramSet 의 bindBlock, 블록이 없으면 건너뛴다)
	//==============================================================================
	unsafe fn bind_uniform_block(gl: &crate::GlContext, program: &ShaderProgram, name: &str, binding: u32) {
		unsafe {
			if let Some(block_index) = gl.get_uniform_block_index(program.get_program(), name) {
				gl.uniform_block_binding(program.get_program(), block_index, binding);
			}
		}
	}

	//==============================================================================
	/// 몸 프로그램 하나의 컴파일 시작. (원본 startSolidVariant, 모서리 어둠 몸이나 기능 갈래를 뺀 몸, is_deferred 면 결과를 확인하지 않고 맡기기만 한다)
	//==============================================================================
	fn start_solid_program(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, keyword_masks: Option<(u32, u32)>, is_morphed: bool, is_deferred: bool) -> Result<ShaderProgram, String> {
		let request = ShaderProgramRequest { pass: Some(ShaderPass::Forward), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: keyword_masks.map(|keyword_masks| keyword_masks.0), scene_keyword_mask: keyword_masks.map(|keyword_masks| keyword_masks.1), is_morphed, is_ambient_occlusion, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		ShaderProgramCache::start_program(gl, &read_toon_shader(), &request, is_deferred)
	}

	//==============================================================================
	/// 맡긴 몸 프로그램 끝내기. (원본 createProgramSet 의 baseProgramSet 이 있는 길과 prepareSolidProgram, 결과를 확인하고 텍스처 유닛과 모서리 어둠 유닛을 정해 둔다, 실패하면 지우고 Err)
	//==============================================================================
	fn finish_solid_entry(gl: &crate::GlContext, solid_program: ShaderProgram, is_ambient_occlusion: bool) -> Result<ToonProgramEntry, String> {
		solid_program.finish_build(gl)?;
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			solid_program.use_program(gl);
			for (name, unit) in [("shadowTexture", SHADOW_TEXTURE_UNIT), ("baseColorTexture", BASE_COLOR_TEXTURE_UNIT), ("emissiveTexture", EMISSIVE_TEXTURE_UNIT), ("decalTexture", DECAL_TEXTURE_UNIT), ("rampTexture", RAMP_TEXTURE_UNIT), ("matcapTexture", MATCAP_TEXTURE_UNIT), ("localShadowTexture", LOCAL_SHADOW_TEXTURE_UNIT), ("angelRingTexture", ANGEL_RING_TEXTURE_UNIT), ("normalMapTexture", NORMAL_TEXTURE_UNIT), ("surfaceMaskTexture", MASK_TEXTURE_UNIT), ("shadeColorTexture", SHADE_COLOR_TEXTURE_UNIT), ("faceShadowTexture", FACE_SHADOW_TEXTURE_UNIT), ("hairShiftTexture", HAIR_SHIFT_TEXTURE_UNIT), ("ambientOcclusionTexture", AMBIENT_OCCLUSION_TEXTURE_UNIT)] {
				if !is_ambient_occlusion && name == "ambientOcclusionTexture" {
					continue;
				}
				gl.uniform_1_i32(solid_program.get_uniform_location(gl, name).as_ref(), unit as i32);
			}
			ToonRenderer::bind_frame_block(gl, &solid_program);
			ToonRenderer::bind_uniform_block(gl, &solid_program, MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		Ok(ToonProgramEntry::new(solid_program))
	}

	//==============================================================================
	/// 알파 시험 그림자 깊이 프로그램 하나의 컴파일 시작. (원본 startDepthAlphaTest, is_deferred 면 결과를 확인하지 않고 맡기기만 한다)
	//==============================================================================
	fn start_depth_alpha_test_program(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, is_morphed: bool, is_deferred: bool) -> Result<ShaderProgram, String> {
		let request = ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), material: material.map(|material| material.get_material_base()), instance_layout, is_morphed, is_alpha_tested: true, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		ShaderProgramCache::start_program(gl, &read_toon_shader(), &request, is_deferred)
	}

	//==============================================================================
	/// 맡긴 알파 시험 그림자 깊이 프로그램 끝내기. (바탕 텍스처 유닛과 재질 블록, 프레임 블록을 정한다, 실패하면 지우고 Err)
	//==============================================================================
	fn finish_depth_alpha_test_entry(gl: &crate::GlContext, depth_program: ShaderProgram) -> Result<ToonProgramEntry, String> {
		depth_program.finish_build(gl)?;
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			depth_program.use_program(gl);
			gl.uniform_1_i32(depth_program.get_uniform_location(gl, "baseColorTexture").as_ref(), BASE_COLOR_TEXTURE_UNIT as i32);
			ToonRenderer::bind_uniform_block(gl, &depth_program, MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
			ToonRenderer::bind_frame_block(gl, &depth_program);
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		Ok(ToonProgramEntry::new(depth_program))
	}

	//==============================================================================
	/// 알파 시험 그림자 깊이 프로그램이 있게 하기. (원본 readDepthAlphaTestEntry, alpha_cutoff 를 준 그리기의 그림자 깊이, 처음 쓸 때 짓는다, 짓지 못하면 알리고 None 을 기억해 알파 시험 없는 그림자 깊이 칸으로 그린다)
	/// - 유니티 URP ShadowCaster 의 _ALPHATEST_ON 변형 꼴이다. 알파 시험 없는 그리기는 지금 그림자 깊이 칸 그대로 쓴다. (비용과 화면 그대로)
	/// - 모서리 어둠 칸과 상관없이 기본 칸의 것이다. 짓기를 맡긴 것이 끝나지 않았으면 여기서 끝낸다. (알파 시험 없는 그림자로 대신 그리면 그림자 모양이 다르다)
	//==============================================================================
	fn ensure_depth_alpha_test(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool) {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
		if self.depth_alpha_test_table.contains_key(&key) {
			return;
		}
		let started = match self.take_pending_solid(PendingKey::DepthAlphaTest(key)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_depth_alpha_test_program(gl, material, instance_layout, self.color_space, is_morphed, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_depth_alpha_test(gl, key, &name, started);
	}

	//==============================================================================
	/// 알파 시험 그림자 깊이 프로그램 끝내 칸에 넣기. (ensure_depth_alpha_test 와 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_depth_alpha_test(&mut self, gl: &crate::GlContext, key: (u32, u32, bool), name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_depth_alpha_test_entry(gl, program)) {
			Ok(entry) => {
				Some(entry)
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 알파 시험 그림자 깊이 셰이더를 짓지 못해 알파 시험 없이 그림자를 그린다. {}", name, error);
				// 셰이더 탓이면 게임에 한 번 알리고 기억한다. 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return;
				}
				None
			}
		};
		self.depth_alpha_test_table.insert(key, entry);
	}

	//==============================================================================
	/// 프로그램 이름. (실패를 알릴 때의 이름, 머티리얼 이름이 없으면 번호 둘)
	//==============================================================================
	fn read_program_name(material: Option<&ToonMaterial>, key: (u32, u32)) -> String {
		material.map(|material| String::from(material.get_name())).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{}/{}", key.0, key.1))
	}

	//==============================================================================
	/// 맡긴 짓기 칸의 프로그램 캐시 열쇠. (툰 셰이더 번호로)
	//==============================================================================
	fn read_pending_program_key(&self, pending_key: PendingKey) -> ShaderProgramKey {
		pending_key.to_program_key(self.shader.get_id())
	}

	//==============================================================================
	/// 미리 짓기가 맡겨 둔 몸 프로그램 꺼내기. (원본 takePendingBuild, 꺼내면 맡긴 칸에서 빠진다, 없으면 None)
	//==============================================================================
	fn take_pending_solid(&self, pending_key: PendingKey) -> Option<ShaderProgram> {
		self.program_cache.take_pending_build(&self.read_pending_program_key(pending_key)).and_then(|pending_build| pending_build.program_list.into_iter().next())
	}

	//==============================================================================
	/// 모서리 어둠 몸 프로그램이 있게 하기. (원본 readProgramSetVariant 의 "/ao" 칸, 짓지 못하면 알리고 None 을 기억해 기본 칸으로 그린다)
	//==============================================================================
	fn ensure_ambient_occlusion_program(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool) {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
		if self.ambient_occlusion_program_table.contains_key(&key) {
			return;
		}
		// 모든 갈래를 켠 모서리 어둠 몸이 샘플러 한도를 넘으면 짓지 않는다. (칸은 두고 그리기마다 켠 갈래만 지은 몸으로 그린다, 원본 startProgramList 의 null 몸)
		if read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT + 1 > TOON_MAXIMUM_SOLID_SAMPLERS {
			if let Some(program) = self.take_pending_solid(PendingKey::AmbientOcclusion(key)) {
				program.destroy(gl);
			}
			self.ambient_occlusion_program_table.insert(key, Some(ToonAmbientOcclusionSet { solid: None }));
			return;
		}
		// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다. (아직 안 끝났으면 여기서 기다린다, 동작은 그 자리에서 짓는 것과 같다)
		let started = match self.take_pending_solid(PendingKey::AmbientOcclusion(key)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_solid_program(gl, material, instance_layout, true, self.color_space, None, is_morphed, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_ambient_occlusion(gl, key, &name, started);
	}

	//==============================================================================
	/// 모서리 어둠 몸 프로그램 끝내 칸에 넣기. (ensure_ambient_occlusion_program 과 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_ambient_occlusion(&mut self, gl: &crate::GlContext, key: (u32, u32, bool), name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_solid_entry(gl, program, true)) {
			Ok(entry) => {
				Some(ToonAmbientOcclusionSet { solid: Some(entry) })
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 모서리 어둠 셰이더를 짓지 못해 모서리 어둠 없이 그린다. {}", name, error);
				// 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않는다. (되살린 뒤 다시 짓는다)
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}/ao", name), &error) {
					return;
				}
				None
			}
		};
		self.ambient_occlusion_program_table.insert(key, entry);
	}

	//==============================================================================
	/// 그리기가 쓰는 몸 기능 갈래 비트. (원본 readFeatureMask, 그리기 낱말, 그리기 꼴의 비트에 모프 비트를 더한다, 빛 낱말은 read_light_feature_mask)
	/// - 그림자 입력이 없을 때 그림자 갈래를 빼면 원본 맥 크롬에서 툰 예제 하나(toonview)가 8 화소 1 단계 달라져(컴파일러가 식을 다르게 접음) 비트에 넣지 않는다. 그리기 꼴의 receives_shadow false 만 뺀다.
	///
	/// # 돌려줌
	/// 그리기 낱말. (모프 비트를 뺀 나머지가 TOON_DRAW_FEATURE_ALL 이고 빛 낱말이 TOON_LIGHT_FEATURE_ALL 이면 전부 쓰는 기본 프로그램)
	//==============================================================================
	pub(crate) fn read_feature_mask(&self, options: &ToonDrawOptions, is_morphed: bool) -> u32 {
		let morph_mask = if is_morphed { TOON_DRAW_FEATURE_MORPH } else { 0 };
		#[cfg(test)]
		if DISABLE_FEATURE_VARIANTS.with(|flag| flag.get()) {
			return TOON_DRAW_FEATURE_ALL | morph_mask;
		}
		#[cfg(test)]
		let is_alpha_tested = options.alpha_cutoff > 0.0 || KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.get());
		#[cfg(not(test))]
		let is_alpha_tested = options.alpha_cutoff > 0.0;
		let feature_mask = (if options.base_color_texture.is_some() { TOON_DRAW_FEATURE_BASE_TEXTURE } else { 0 })
			| (if options.emissive_texture.is_some() { TOON_DRAW_FEATURE_EMISSIVE_TEXTURE } else { 0 })
			| (if options.decal_texture.is_some() { TOON_DRAW_FEATURE_DECAL_TEXTURE } else { 0 })
			| (if options.matcap_texture.is_some() { TOON_DRAW_FEATURE_MATCAP } else { 0 })
			| (if options.angel_ring_texture.is_some() { TOON_DRAW_FEATURE_ANGEL_RING } else { 0 })
			| (if options.receives_shadow { TOON_DRAW_FEATURE_SHADOW } else { 0 })
			| (if options.normal_texture.is_some() { TOON_DRAW_FEATURE_NORMAL_MAP } else { 0 })
			| (if options.box_projection_scale > 0.0 { TOON_DRAW_FEATURE_BOX_PROJECTION } else { 0 })
			| (if options.mask_texture.is_some() { TOON_DRAW_FEATURE_MASK_TEXTURE } else { 0 })
			| (if options.shade_color_texture.is_some() { TOON_DRAW_FEATURE_SHADE_COLOR_TEXTURE } else { 0 })
			| (if options.face_shadow_texture.is_some() { TOON_DRAW_FEATURE_FACE_SHADOW_TEXTURE } else { 0 })
			| (if is_hair_highlight_given(options) { TOON_DRAW_FEATURE_HAIR_HIGHLIGHT } else { 0 })
			| (if is_hair_highlight_given(options) && options.hair_shift_texture.is_some() { TOON_DRAW_FEATURE_HAIR_SHIFT_TEXTURE } else { 0 })
			| (if is_alpha_tested { TOON_DRAW_FEATURE_ALPHA_TEST } else { 0 });
		// 품질 항목 ToonFeatureMask 가 덜어 낸 갈래는 끈다. (그 갈래를 지운 몸 변형으로 그린다)
		(feature_mask & !self.quality_draw_feature_mask) | morph_mask
	}

	//==============================================================================
	/// 빛 묶음이 켜는 몸 기능 비트. (원본 readLightFeatureMask, 빛 낱말, 마지막에 셈한 빛 묶음과 판 번호가 같으면 다시 셈하지 않는다)
	///
	/// # 돌려줌
	/// 빛 낱말. (TOON_LIGHT_FEATURE_LIST 의 자리 i 가 비트 i)
	//==============================================================================
	pub(crate) fn read_light_feature_mask(&self, light_set: &ToonLightSet) -> u32 {
		#[cfg(test)]
		if DISABLE_FEATURE_VARIANTS.with(|flag| flag.get()) {
			return TOON_LIGHT_FEATURE_ALL;
		}
		let (cached_id, cached_version, cached_mask) = self.feature_light_cache.get();
		if cached_id == light_set.get_id() && cached_version == light_set.get_version() {
			return cached_mask;
		}
		let light_environment = light_set.get_light_environment();
		let light_response = light_set.get_light_response();
		let light_mask = (if light_response.get_ramp_texture().is_some() { TOON_LIGHT_FEATURE_RAMP_TEXTURE } else { 0 })
			| (if light_response.get_shade_ramp().positions.len() >= 2 { TOON_LIGHT_FEATURE_SHADE_STOPS } else { 0 })
			| (if light_response.get_rim_light().power > 0.0 { TOON_LIGHT_FEATURE_RIM } else { 0 })
			| (if light_response.get_shade_rim_light().power > 0.0 { TOON_LIGHT_FEATURE_SHADE_RIM } else { 0 })
			| (if light_response.is_light_intensity_limited() { TOON_LIGHT_FEATURE_INTENSITY_LIMIT } else { 0 })
			| read_point_feature_mask(light_environment)
			| (if light_response.get_specular().strength > 0.0 { TOON_LIGHT_FEATURE_SPECULAR } else { 0 });
		self.feature_light_cache.set((light_set.get_id(), light_set.get_version(), light_mask));
		light_mask
	}

	//==============================================================================
	/// 두 낱말에서 지울 갈래 이름들. (원본 readDisabledFeatures, TOON_FEATURE_DEFINE_LIST 차례, compose_toon_program_sources 의 disabled_features)
	//==============================================================================
	fn read_disabled_features(feature_mask: u32, light_feature_mask: u32) -> Vec<&'static str> {
		TOON_FEATURE_DEFINE_LIST.iter().filter(|name| {
			let is_enabled = match TOON_LIGHT_FEATURE_LIST.iter().position(|light_name| light_name == *name) {
				Some(index) => {
					light_feature_mask & (1 << index) != 0
				}
				None => {
					let index = TOON_DRAW_FEATURE_LIST.iter().position(|draw_name| draw_name == *name).expect("그리기 갈래 이름");
					feature_mask & (1 << index) != 0
				}
			};
			!is_enabled
		}).copied().collect()
	}

	//==============================================================================
	/// 쓰는 기능 갈래만 남긴 몸 프로그램이 있게 하기. (원본 readSolidVariant, 없으면 짓고, 짓지 못하면 알리고 None 을 기억해 기본 몸 칸으로 그린다)
	//==============================================================================
	fn ensure_solid_variant(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, feature_mask: u32, light_feature_mask: u32) {
		// 모프 비트는 프로그램 칸이 이미 고른 것이다. (모프 칸이면 그 칸의 몸이 전부 켠 몸)
		if is_full_feature_mask(feature_mask, light_feature_mask) {
			return;
		}
		let is_morphed = feature_mask & TOON_DRAW_FEATURE_MORPH != 0;
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_ambient_occlusion, feature_mask, light_feature_mask);
		if self.solid_variant_table.contains_key(&key) {
			return;
		}
		// 점광 세 갈래를 좁힌 변형이 없고 넓힌 변형이 지어져 있으면 그것으로 그린다. (미리 짓기가 점광이 나타날 때를 위해 지은 것, 화면이 같다, read_variant 가 고른다)
		if !self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Variant(key))) && self.read_wide_point_variant_key(key).is_some() {
			return;
		}
		// 모든 갈래를 켠 몸이 샘플러 한도를 넘어 없으면 기다릴 몸이 없다. (변형을 그 자리에서 끝내 쓴다)
		let is_fallback_ready = self.is_solid_fallback_ready(key);
		if self.program_cache.is_async_build_active() && is_fallback_ready && ToonRenderer::is_async_build_available(gl) {
			let pending_state = self.program_cache.get_pending_build(&self.read_pending_program_key(PendingKey::Variant(key))).map(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
			match pending_state {
				Some(false) => {
					return; // 아직 짓는 중이면 전부 켠 기본 몸(같은 화면)으로 그리고 칸에 넣지 않는다. 다음 그리기에 다시 묻는다.
				}
				None => {
					// 처음 보는 변형은 컴파일만 맡기고 이번 프레임은 기본 몸으로 그려 프레임을 막지 않는다.
					if let Ok(program) = ToonRenderer::start_solid_program(gl, material, instance_layout, is_ambient_occlusion, self.color_space, Some((feature_mask, light_feature_mask)), is_morphed, true) {
						self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::Variant(key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(material, (key.0, key.1)) });
						return;
					}
				}
				Some(true) => {}
			}
		}
		// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다.
		let started = match self.take_pending_solid(PendingKey::Variant(key)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_solid_program(gl, material, instance_layout, is_ambient_occlusion, self.color_space, Some((feature_mask, light_feature_mask)), is_morphed, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_solid_variant(gl, key, &name, started);
	}

	//==============================================================================
	/// 지어진 넓힌 점광 변형의 열쇠. (원본 readSolidVariant 의 넓힌 변형 고르기, 열쇠는 solid_variant_table 의 것)
	/// - 빛 낱말이 점광 고리를 켜고 세 갈래 가운데 하나라도 끈 것이고, 세 갈래를 모두 켠 변형이 지어져 있으면(짓다 실패한 것 빼고) 그 열쇠다. 아니면 None.
	//==============================================================================
	fn read_wide_point_variant_key(&self, key: (u32, u32, bool, u32, u32)) -> Option<(u32, u32, bool, u32, u32)> {
		let wide_light_feature_mask = read_wide_point_feature_mask(key.4);
		if wide_light_feature_mask == key.4 {
			return None;
		}
		let wide_key = (key.0, key.1, key.2, key.3, wide_light_feature_mask);
		match self.solid_variant_table.get(&wide_key) {
			Some(Some(_)) => {
				Some(wide_key)
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 변형을 짓는 동안 대신 그릴 모든 갈래를 켠 몸이 있는지. (원본 readSolidVariant 의 isFallbackReady, 열쇠는 solid_variant_table 의 것)
	/// - 모든 갈래를 켠 몸이 샘플러 한도를 넘어 짓지 않은 칸이면 false 다. (변형을 그 자리에서 끝내 쓰고, 짓지 못하면 그리기를 건너뛴다)
	//==============================================================================
	fn is_solid_fallback_ready(&self, key: (u32, u32, bool, u32, u32)) -> bool {
		let set_key = (key.0, key.1, key.3 & TOON_DRAW_FEATURE_MORPH != 0);
		if key.2 {
			matches!(self.ambient_occlusion_program_table.get(&set_key), Some(Some(ToonAmbientOcclusionSet { solid: Some(_) })))
		}
		else {
			matches!(self.program_set_table.get(&set_key), Some(Some(ToonProgramSet { solid: Some(_), .. })))
		}
	}

	//==============================================================================
	/// 몸 조각 셰이더 샘플러 한도를 넘은 것 알리기. (원본 reportSamplerLimit, 머티리얼, 두 낱말, 모서리 어둠을 뺐는지마다 한 번, 엔진 오류 길 ShaderBuildFailed)
	/// - `is_ambient_occlusion_dropped`: 모서리 어둠을 더하면 넘어 모서리 어둠 없이 그릴 때 true. (아니면 그리기를 건너뜀)
	//==============================================================================
	fn report_sampler_limit(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, feature_mask: u32, light_feature_mask: u32, is_ambient_occlusion_dropped: bool) {
		let material_id = material.map(|material| material.get_id()).unwrap_or(0);
		// 알림 열쇠: 재질, 그리기 낱말(모프 비트 빼고), 빛 낱말, 모서리 어둠을 뺐는지. (몸 패스의 열쇠 꼴)
		let key = ShaderProgramKey { material_id, instance_layout_id: 0, shader_id: self.shader.get_id(), pass: Some(ShaderPass::Forward), is_ambient_occlusion: is_ambient_occlusion_dropped, is_morphed: false, is_alpha_tested: false, material_keyword_mask: Some(feature_mask & TOON_DRAW_FEATURE_ALL), scene_keyword_mask: light_feature_mask, indirect_mode: crate::graphics3d::shader::IndirectMode::Hemisphere };
		if self.program_cache.is_sampler_limit_reported(&key) {
			return;
		}
		let material_sampler_count = read_material_sampler_count(material);
		let mut builtin_names = read_builtin_sampler_names(feature_mask, light_feature_mask);
		if is_ambient_occlusion_dropped {
			builtin_names.push(String::from(TOON_AMBIENT_OCCLUSION_SAMPLER_NAME));
		}
		let total_count = material_sampler_count + builtin_names.len();
		let name = material.map(|material| String::from(material.get_name())).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{}", material_id));
		let result = if is_ambient_occlusion_dropped { "모서리 어둠 없이 그린다" } else { "그리기를 건너뛴다" };
		let error = format!("ToonRenderer: 머티리얼 {} 의 몸 조각 셰이더 샘플러 {} 개가 한도 {} 개를 넘어 {}. (머티리얼 텍스처 {} 개, 내장 {} 개: {})", name, total_count, TOON_MAXIMUM_SOLID_SAMPLERS, result, material_sampler_count, builtin_names.len(), builtin_names.join(", "));
		eprintln!("[ToonRenderer] {}", error);
		// 컨텍스트를 잃은 탓이면 기억하지 않는다. (되살린 뒤 다시 알린다)
		if crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
			self.program_cache.add_sampler_limit_report(key);
		}
	}

	//==============================================================================
	/// 몸 변형을 그릴 칸 고르기. (원본 readBodyProgramSet, 샘플러 한도로)
	/// - 머티리얼 텍스처와 그 그리기가 켠 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS 를 넘으면 None 이다. (그리기를 건너뛴다)
	/// - 모서리 어둠 칸인데 모서리 어둠 샘플러를 더하면 넘으면 Some(false) 로 기본 칸(모서리 어둠 없음)을 고른다. (모서리 어둠 몸을 짓지 못한 머티리얼과 같은 꼴)
	///
	/// # 돌려줌
	/// 모서리 어둠 칸으로 그릴지. (is_ambient_occlusion 이 false 면 Some(false), 넘으면 None)
	//==============================================================================
	fn read_body_ambient_occlusion(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, is_ambient_occlusion: bool, feature_mask: u32, light_feature_mask: u32, is_reported: bool) -> Option<bool> {
		let sampler_count = read_material_sampler_count(material) + read_builtin_sampler_count(feature_mask, light_feature_mask);
		if sampler_count > TOON_MAXIMUM_SOLID_SAMPLERS {
			if is_reported {
				self.report_sampler_limit(gl, material, feature_mask, light_feature_mask, false);
			}
			return None;
		}
		if is_ambient_occlusion && sampler_count + 1 > TOON_MAXIMUM_SOLID_SAMPLERS {
			if is_reported {
				self.report_sampler_limit(gl, material, feature_mask, light_feature_mask, true);
				self.frame_statistics.ambient_occlusion_skipped_draw_count += 1;
			}
			return Some(false);
		}
		Some(is_ambient_occlusion)
	}

	//==============================================================================
	/// 기능 갈래 몸 프로그램 끝내 칸에 넣기. (ensure_solid_variant 와 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_solid_variant(&mut self, gl: &crate::GlContext, key: (u32, u32, bool, u32, u32), name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_solid_entry(gl, program, key.2)) {
			Ok(mut entry) => {
				entry.is_shadow_depth_read = key.4 & TOON_LIGHT_FEATURE_SHADOW_COMPARE == 0;
				Some(entry)
			}
			Err(error) => {
				if self.is_solid_fallback_ready(key) {
					eprintln!("[ToonRenderer] 기능 갈래 {}/{} 의 몸 셰이더를 짓지 못해 기본 몸 셰이더로 그린다. ({}) {}", key.3, key.4, name, error);
					// 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않는다. (되살린 뒤 다시 짓는다)
					if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}/features{}/{}", name, key.3, key.4), &error) {
						return;
					}
				}
				else {
					// 기본 몸이 없으면 그리기를 건너뛴다. 셰이더 탓이면 게임에 한 번 알리고 기억하고, 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다. (원본 readSolidVariant)
					eprintln!("[ToonRenderer] 머티리얼 {} 의 기능 갈래 {}/{} 몸 셰이더를 짓지 못해 그리기를 건너뛴다. {}", name, key.3, key.4, error);
					if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
						return;
					}
				}
				None
			}
		};
		#[cfg(test)]
		BUILT_FEATURE_VARIANTS.with(|count| count.set(count.get() + 1));
		self.solid_variant_table.insert(key, entry);
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴의 프로그램이 있게 하기. (없으면 짓고, 짓지 못한 것은 알리고 None 을 기억해 다시 짓지 않는다, 있으면 true)
	//==============================================================================
	fn ensure_program_set(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool) -> bool {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
		if let Some(program_set) = self.program_set_table.get(&key) {
			return program_set.is_some();
		}
		// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다. (아직 안 끝났으면 여기서 기다린다, 동작은 그 자리에서 짓는 것과 같다)
		let pending_build = self.program_cache.take_pending_build(&self.read_pending_program_key(PendingKey::Set(key)));
		let started = match pending_build {
			Some(pending_build) => {
				Ok(pending_build.program_list)
			}
			None => {
				ToonRenderer::start_program_set(gl, material, instance_layout, self.color_space, is_morphed, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_program_set_entry(gl, key, &name, started)
	}

	//==============================================================================
	/// 세 프로그램 끝내 칸에 넣기. (ensure_program_set 과 미리 짓기 한 걸음이 부른다, 있으면 true)
	//==============================================================================
	fn finish_program_set_entry(&mut self, gl: &crate::GlContext, key: (u32, u32, bool), name: &str, started: Result<Vec<ShaderProgram>, String>) -> bool {
		let program_set = match started.and_then(|program_list| ToonRenderer::finish_program_set(gl, program_list)) {
			Ok(program_set) => {
				Some(program_set)
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 셰이더를 짓지 못했다. {}", name, error);
				// 셰이더 탓이면 게임에 한 번 알리고 기억한다. 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않고, 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return false;
				}
				None
			}
		};
		let is_created = program_set.is_some();
		self.program_set_table.insert(key, program_set);
		is_created
	}

	//==============================================================================
	/// 머티리얼 짓기. (셰이더 조각, toonmaterial.rs 머리말)
	///
	/// # 인자
	/// - `chunks`: 셰이더 조각. (name, uniform_chunk, surface_chunk, light_chunk, vertex_chunk, 빈 글이면 엔진의 빈 함수)
	///
	/// # 돌려줌
	/// 지은 머티리얼.
	//==============================================================================
	pub fn create_material(&self, chunks: ToonMaterialChunks) -> ToonMaterial {
		ToonMaterial::new(chunks)
	}

	//==============================================================================
	/// 툰 셰이더. (원본 getShader, ShaderLibrary 의 "vanilla/toon", 재질 키워드는 그리기 낱말, 장면 키워드는 빛 낱말)
	///
	/// # 예제
	/// 렌더러의 셰이더로 그리기 낱말 이름을 비트로 바꾸기
	/// ```rust,no_run
	/// use vanilla::{ShaderLibrary, ToonRenderer};
	///
	/// fn check_shader(gl: &vanilla::GlContext) {
	/// 	let renderer = ToonRenderer::new(gl).unwrap();
	/// 	let shader = renderer.get_shader();
	/// 	assert_eq!(shader.get_id(), ShaderLibrary::find("vanilla/toon").unwrap().get_id());
	/// 	assert_eq!(shader.read_material_keyword_mask(&["alphaTest"]).unwrap(), 8192);
	/// }
	/// ```
	//==============================================================================
	pub fn get_shader(&self) -> &Shader {
		&self.shader
	}

	//==============================================================================
	/// 프로그램 캐시. (원본 getProgramCache, 맡긴 짓기, 비동기 짓기, 샘플러 한도 알림)
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn check_cache(gl: &vanilla::GlContext) {
	/// 	let mut renderer = ToonRenderer::new(gl).unwrap();
	/// 	renderer.set_async_program_build(false);
	/// 	assert!(!renderer.get_program_cache().is_async_build());
	/// }
	/// ```
	//==============================================================================
	pub fn get_program_cache(&self) -> &ShaderProgramCache {
		&self.program_cache
	}

	//==============================================================================
	/// 컴파일을 맡기고 기본 몸으로 그리는 길을 쓸 수 있는지. (병렬 컴파일 확장이 있을 때, 시험은 FORCE_DEFERRED_PREWARM 으로도)
	//==============================================================================
	fn is_async_build_available(gl: &crate::GlContext) -> bool {
		#[cfg(test)]
		if FORCE_DEFERRED_PREWARM.with(|flag| flag.get()) {
			return true;
		}
		ShaderProgram::is_parallel_compile_supported(gl)
	}

	//==============================================================================
	/// 처음 보는 몸 변형을 맡기고 기본 몸으로 그릴지 정하기. (원본 setAsyncProgramBuild, 기본 true, 병렬 컴파일 확장이 없으면 이 값과 상관없이 그 자리에서 짓는다)
	///
	/// # 인자
	/// - `is_async`: true 면 장면 중간에 처음 보는 몸 변형을 그 자리에서 짓지 않고, 다 지어질 때까지 전부 켠 기본 몸(같은 화면)으로 그린다. false 면 그 자리에서 짓고 기다린다.
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn configure(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_async_program_build(false);
	/// 	assert!(!renderer.is_async_program_build());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_async_program_build(&mut self, is_async: bool) {
		self.program_cache.set_async_build(is_async);
	}

	//==============================================================================
	/// 처음 보는 몸 변형을 맡기고 기본 몸으로 그리는지 읽기. (원본 isAsyncProgramBuild)
	///
	/// # 돌려줌
	/// 맡기고 기본 몸으로 그리면 true. (기본 true)
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn read(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let renderer = ToonRenderer::new(gl)?;
	/// 	assert!(renderer.is_async_program_build());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn is_async_program_build(&self) -> bool {
		self.program_cache.is_async_build()
	}

	//==============================================================================
	/// 머티리얼의 프로그램을 미리 짓기. (처음 그릴 때의 멈춤을 피할 때, 짓지 못하면 false)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `material`: 미리 지을 머티리얼. (None 이면 기본 프로그램)
	/// - `instance_layout`: 함께 쓸 인스턴스 꼴. (None 이면 없음)
	/// - `is_morphed`: 모프 타깃을 넣은 프로그램 칸(몸, 바깥선, 그림자 깊이)을 지을지. (원본 기본 false, 모프 가중치를 쓸 모형은 true 로도 한 번 부른다)
	///
	/// # 돌려줌
	/// 짓지 못하면 false. (머티리얼 텍스처와 모든 갈래의 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS 를 넘어도 false 이고 무엇이 몇 개인지 알린다, 이때 바깥선과 그림자 깊이는 짓고 몸은 그리기마다 켠 갈래만 지어 그린다)
	///
	/// # 예제
	/// 표정(모프 타깃)을 쓰는 캐릭터의 모프 프로그램까지 미리 짓기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn prepare(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let is_ready = renderer.prepare_material(gl, None, None, false) && renderer.prepare_material(gl, None, None, true);
	/// 	assert!(is_ready, "morph program is not ready");
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_material(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool) -> bool {
		if !self.ensure_program_set(gl, material, instance_layout, is_morphed) {
			return false;
		}
		if read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT > TOON_MAXIMUM_SOLID_SAMPLERS {
			self.report_sampler_limit(gl, material, TOON_DRAW_FEATURE_ALL, TOON_LIGHT_FEATURE_ALL, false);
			return false;
		}
		true
	}

	//==============================================================================
	/// 그리기 줄에 담긴 것이 쓸 프로그램 변형을 그리지 않고 미리 짓기. (원본 prewarmDrawQueue, 유니티 ShaderVariantCollection.WarmUp, 언리얼 PSO 캐시 꼴)
	/// - 머티리얼, 인스턴스 꼴, 몸 기능 비트(빛 묶음과 그리기 꼴이 정함), 모서리 어둠 몸, 바깥선, 그림자 깊이를 그리기 줄이 그릴 때와 같은 열쇠로 짓는다.
	/// - 첫 그리기에서 처음 보는 조합의 프로그램을 짓느라 한 프레임이 끊기는 것을 불러오는 동안으로 옮긴다. 장면을 담은 뒤 첫 프레임 앞에서 한 번 부른다.
	/// - GL_KHR_parallel_shader_compile 이 있으면(웹은 같은 확장) 컴파일만 맡기고, 프레임마다 ToonProgramPrewarm::step 으로 끝났는지 물어 나눠 끝낸다. 없으면 이 호출 안에서 짓는다.
	/// - 미리 짓기가 끝나기 전에 그려도 된다. 아직 안 지어진 변형은 그 자리에서 지어 쓴다. (동작은 같다)
	/// - 그리기 줄이 쓰는 인스턴스 꼴이 생기면 그 꼴의 변형도 같은 열쇠로 짓는다. (ToonProgramRequest 의 instance_layout)
	/// - 모프 타깃이 있는 모형은 지금 가중치와 상관없이 모프를 넣은 것과 뺀 것을 둘 다 짓는다. (몸, 깊이 먼저 그리기, 바깥선 껍데기, 그림자 깊이, 몸 없이 껍데기나 그림자만, 선의 판에 그려지면 그 선의 판 주인의 모프 선의 판까지)
	///   모프 선의 판은 선의 판 주인(화면 공간 바깥선이나 모서리 어둠의 미리 그리기)이 든다. 맡기는 길에서는 컴파일을 맡겨 두고 처음 모프 그리기가 끝내 쓴다. (원본은 미리 짓기 걸음이 끝낸다, 러스트 미리 짓기는 선의 판 주인을 빌려 두지 않는다)
	/// - 몸마다 점광 고리 비트를 뒤집은 짝도 짓는다. (점광이 처음 나타나거나 모두 사라지는 프레임에 몸을 짓느라 끊기지 않게, 켜는 쪽은 점광 세 갈래를 모두 켠 넓은 변형이라 어떤 점광이 나타나도 그것으로 그린다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `queue`: 변형을 읽을 그리기 줄. (담은 것만 읽고 그리지 않는다)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. (is_ready, step, wait)
	///
	/// # 예제
	/// 장면을 담은 뒤 첫 프레임 앞에 변형을 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonDrawQueue, ToonPartOptions, ToonRenderer};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#f0e8e0", ToonPartOptions::default());
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	/// 	let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
	/// 	prewarm.wait(gl, &mut renderer);
	/// 	assert!(prewarm.is_ready());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm_draw_queue(&mut self, gl: &crate::GlContext, queue: &ToonDrawQueue) -> ToonProgramPrewarm {
		let mut request_list = queue.read_program_requests(self);
		append_point_lights_twins(&mut request_list, self.quality_light_feature_mask);
		let has_morph_line_source = request_list.has_morph_line_source;
		self.prewarm_request_list(gl, request_list, &|is_deferred: bool| {
			if has_morph_line_source {
				queue.prepare_line_morph_program(gl, is_deferred);
			}
		})
	}

	//==============================================================================
	/// 그리기 줄에 담긴 것에 게임이 장면 중간에 쓸 조합까지 더해 미리 짓기. (원본 prewarmDrawQueue(queue, options), 유니티 ShaderVariantCollection 처럼 조합 목록을 준다)
	/// - 줄이 담은 변형에 options 의 빛 기능 조합, 빛 묶음, 다른 줄이 읽은 변형을 더해 지금 담기지 않은 것까지 같은 열쇠로 짓는다. 그 밖은 prewarm_draw_queue 와 같다.
	/// - 빛 기능 이름이 TOON_LIGHT_FEATURE_LIST(rampTexture 에서 shadowCompare 까지) 가운데 하나가 아니면 아무것도 짓지 않고 Err 로 돌려준다. (원본은 던진다)
	/// - shadow_filter_list 의 거르기마다 해 그림자를 받는 몸의 거르기 변형(softShadow, shadowCompare 비트)도 짓는다. (품질 단계를 바꾸는 프레임이 끊기지 않게)
	/// - 몸마다 점광 고리 비트를 뒤집은 짝도 짓는다. (점광이 처음 나타나거나 모두 사라지는 프레임이 끊기지 않게, prewarm_draw_queue 도 같다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `queue`: 변형을 읽을 그리기 줄.
	/// - `options`: 더 지을 조합 목록. (ToonProgramPrewarmOptions::default() 는 prewarm_draw_queue 와 같다)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. 잘못된 빛 기능 이름이면 Err.
	///
	/// # 예제
	/// 장면 중간에 켜질 림 라이트 조합까지 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonDrawQueue, ToonPartOptions, ToonProgramPrewarmOptions, ToonRenderer};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#f0e8e0", ToonPartOptions::default());
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	/// 	let rim: &[&str] = &["rim"];
	/// 	let rim_and_shade_rim: &[&str] = &["rim", "shadeRim"];
	/// 	let options = ToonProgramPrewarmOptions { light_feature_list: &[rim, rim_and_shade_rim], ..ToonProgramPrewarmOptions::default() };
	/// 	let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &options)?;
	/// 	prewarm.wait(gl, &mut renderer);
	/// 	assert!(prewarm.is_ready());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm_draw_queue_with_options<'x, 'a: 'x, 'q: 'x>(&mut self, gl: &crate::GlContext, queue: &ToonDrawQueue<'a>, options: &ToonProgramPrewarmOptions<'_, 'q>) -> Result<ToonProgramPrewarm, String> {
		let request_list = self.expand_prewarm_requests(queue, options)?;
		let has_morph_line_source = request_list.has_morph_line_source;
		Ok(self.prewarm_request_list(gl, request_list, &|is_deferred: bool| {
			if has_morph_line_source {
				queue.prepare_line_morph_program(gl, is_deferred);
			}
			for other_queue in options.queue_list.iter() {
				if other_queue.has_morph_line_source() {
					other_queue.prepare_line_morph_program(gl, is_deferred);
				}
			}
		}))
	}

	//==============================================================================
	/// 미리 지을 변형 목록 만들기. (원본 expandPrewarmRequests, 그리기 줄들이 읽은 것에 빛 낱말 조합을 곱한다, 같은 열쇠는 한 번만)
	//==============================================================================
	fn expand_prewarm_requests<'x, 'a: 'x, 'q: 'x>(&self, queue: &ToonDrawQueue<'a>, options: &ToonProgramPrewarmOptions<'_, 'q>) -> Result<ToonProgramRequests<'x>, String> {
		let mut added_mask_list: Vec<u32> = Vec::new(); // 요청이 이미 가진 빛 낱말에 더해 맞춰 볼 것. (light_feature_list)
		for name_list in options.light_feature_list.iter() {
			let mut light_mask = 0;
			for name in name_list.iter() {
				let Some(index) = TOON_LIGHT_FEATURE_LIST.iter().position(|feature_name| feature_name == name) else {
					return Err(format!("ToonRenderer::prewarm_draw_queue_with_options: 알 수 없는 빛 기능 이름 {} (rampTexture, shadeStops, rim, shadeRim, intensityLimit, pointSpot, pointDecay, pointRange, pointLights, specular, softShadow, shadowCompare)", name));
				};
				light_mask |= 1 << index;
			}
			added_mask_list.push(light_mask);
		}
		let light_mask_list: Vec<u32> = options.light_set_list.iter().map(|light_set| self.read_light_feature_mask(light_set) & !TOON_LIGHT_FEATURE_SHADOW_BITS).collect(); // 빛 낱말을 이 값으로 바꿔 맞춰 볼 것. (light_set_list, 그림자 두 비트는 요청의 것을 쓴다)
		let mut program_requests = queue.read_program_requests(self);
		let request_key = |request: &ToonProgramRequest| (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), request.feature_mask, request.light_feature_mask, request.is_morphed, request.is_shadow_alpha_tested);
		let mut key_set: std::collections::HashSet<(u32, u32, Option<u32>, u32, bool, bool)> = program_requests.request_list.iter().map(request_key).collect();
		for other_queue in options.queue_list.iter() {
			let other_requests = other_queue.read_program_requests(self);
			program_requests.is_ambient_occlusion = program_requests.is_ambient_occlusion || other_requests.is_ambient_occlusion;
			for request in other_requests.request_list {
				if key_set.insert(request_key(&request)) {
					program_requests.request_list.push(request);
				}
			}
		}
		let base_count = program_requests.request_list.len();
		for index in 0..base_count {
			let (material, instance_layout, base_mask, base_light_mask, is_morphed, is_shadow_alpha_tested) = {
				let request = &program_requests.request_list[index];
				let Some(base_mask) = request.feature_mask else {
					continue;
				};
				(request.material, request.instance_layout, base_mask, request.light_feature_mask, request.is_morphed, request.is_shadow_alpha_tested)
			};
			let mut light_feature_mask_list: Vec<u32> = Vec::new();
			for light_mask in light_mask_list.iter() {
				light_feature_mask_list.push(*light_mask | (base_light_mask & TOON_LIGHT_FEATURE_SHADOW_BITS));
			}
			for added_mask in added_mask_list.iter() {
				light_feature_mask_list.push(base_light_mask | added_mask);
			}
			if !options.shadow_filter_list.is_empty() && base_mask & TOON_DRAW_FEATURE_SHADOW != 0 {
				let mut base_mask_list = vec![base_light_mask];
				base_mask_list.extend_from_slice(&light_feature_mask_list);
				for shadow_filter in options.shadow_filter_list.iter() {
					for light_mask in base_mask_list.iter() {
						light_feature_mask_list.push(apply_shadow_filter_feature_bits(*light_mask, *shadow_filter));
					}
				}
			}
			for light_feature_mask in light_feature_mask_list {
				let expanded = ToonProgramRequest { material, instance_layout, feature_mask: Some(base_mask), light_feature_mask: light_feature_mask & !self.quality_light_feature_mask, is_morphed, is_shadow_alpha_tested };
				if key_set.insert(request_key(&expanded)) {
					program_requests.request_list.push(expanded);
				}
			}
		}
		append_point_lights_twins(&mut program_requests, self.quality_light_feature_mask);
		Ok(program_requests)
	}

	//==============================================================================
	/// 미리 짓기 본체. (읽어 둔 변형 목록을 짓거나 맡긴다, prepare_line_morph 는 선의 판 주인의 모프 선의 판을 짓거나(false) 맡긴다(true))
	//==============================================================================
	fn prewarm_request_list(&mut self, gl: &crate::GlContext, request_list: ToonProgramRequests, prepare_line_morph: &dyn Fn(bool)) -> ToonProgramPrewarm {
		let is_ambient_occlusion = request_list.is_ambient_occlusion || self.ambient_occlusion_input.is_some();
		#[cfg(test)]
		let is_forced_deferred = FORCE_DEFERRED_PREWARM.with(|flag| flag.get());
		#[cfg(not(test))]
		let is_forced_deferred = false;
		if !ShaderProgram::is_parallel_compile_supported(gl) && !is_forced_deferred {
			for request in request_list.request_list.iter() {
				let is_morphed = request.is_morphed;
				if !self.ensure_program_set(gl, request.material, request.instance_layout, is_morphed) {
					continue;
				}
				if request.is_shadow_alpha_tested {
					self.ensure_depth_alpha_test(gl, request.material, request.instance_layout, is_morphed);
				}
				if is_ambient_occlusion {
					self.ensure_ambient_occlusion_program(gl, request.material, request.instance_layout, is_morphed);
				}
				if let Some(feature_mask) = request.feature_mask {
					let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
					let is_ambient_occlusion_set = is_ambient_occlusion && matches!(self.ambient_occlusion_program_table.get(&key), Some(Some(_)));
					// 샘플러 한도를 넘는 변형은 짓지 않고, 모서리 어둠을 더해야 넘는 것은 모서리 어둠 없는 변형을 짓는다. (알리지는 않는다)
					if let Some(is_ambient_occlusion_drawn) = self.read_body_ambient_occlusion(gl, request.material, is_ambient_occlusion_set, feature_mask, request.light_feature_mask, false) {
						self.ensure_solid_variant(gl, request.material, request.instance_layout, is_ambient_occlusion_drawn, feature_mask, request.light_feature_mask);
					}
				}
			}
			prepare_line_morph(false);
			return ToonProgramPrewarm { prewarm: ShaderProgramPrewarm::new(Vec::new()) };
		}
		let mut unit_list: Vec<PendingKey> = Vec::new();
		for request in request_list.request_list.iter() {
			let is_morphed = request.is_morphed;
			let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
			if !self.program_set_table.contains_key(&key) && !self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Set(key))) {
				// 컨텍스트를 잃은 탓 같은 실패는 그릴 때 다시 짓고 알린다.
				if let Ok(program_list) = ToonRenderer::start_program_set(gl, request.material, request.instance_layout, self.color_space, is_morphed, true) {
					self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::Set(key)), ShaderPendingBuild { program_list, name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
					unit_list.push(PendingKey::Set(key));
				}
			}
			if is_ambient_occlusion && !self.ambient_occlusion_program_table.contains_key(&key) && !self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::AmbientOcclusion(key))) {
				if read_material_sampler_count(request.material) + TOON_FULL_BUILTIN_SAMPLER_COUNT + 1 > TOON_MAXIMUM_SOLID_SAMPLERS {
					// 모든 갈래를 켠 모서리 어둠 몸이 샘플러 한도를 넘으면 짓지 않고 칸만 둔다. (ensure_ambient_occlusion_program 과 같다)
					self.ambient_occlusion_program_table.insert(key, Some(ToonAmbientOcclusionSet { solid: None }));
				}
				else if let Ok(program) = ToonRenderer::start_solid_program(gl, request.material, request.instance_layout, true, self.color_space, None, is_morphed, true) {
					self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::AmbientOcclusion(key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
					unit_list.push(PendingKey::AmbientOcclusion(key));
				}
			}
		}
		// 화면 공간 바깥선(또는 모서리 어둠의 미리 그리기)의 모프 선의 판. (선의 판 주인마다 하나, 컴파일만 맡긴다)
		prepare_line_morph(true);
		for request in request_list.request_list.iter() {
			let Some(feature_mask) = request.feature_mask else {
				continue;
			};
			let light_feature_mask = request.light_feature_mask;
			if is_full_feature_mask(feature_mask, light_feature_mask) {
				continue;
			}
			// 샘플러 한도를 넘는 변형은 짓지 않고, 모서리 어둠을 더해야 넘는 것은 모서리 어둠 없는 변형을 짓는다. (read_body_ambient_occlusion 과 같은 셈)
			let sampler_count = read_material_sampler_count(request.material) + read_builtin_sampler_count(feature_mask, light_feature_mask);
			if sampler_count > TOON_MAXIMUM_SOLID_SAMPLERS {
				continue;
			}
			let is_ambient_occlusion_variant = is_ambient_occlusion && sampler_count < TOON_MAXIMUM_SOLID_SAMPLERS;
			let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0));
			let variant_key = (key.0, key.1, is_ambient_occlusion_variant, feature_mask, light_feature_mask);
			if self.solid_variant_table.contains_key(&variant_key) {
				continue;
			}
			// 앞선 미리 짓기가 맡겨 두고 끝내지 않은 것은 이 미리 짓기가 끝낸다. (점광 고리 짝처럼 그리기가 바로 쓰지 않는 변형이 맡긴 채 남지 않게)
			if self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Variant(variant_key))) {
				if !unit_list.contains(&PendingKey::Variant(variant_key)) {
					unit_list.push(PendingKey::Variant(variant_key));
				}
				continue;
			}
			if let Ok(program) = ToonRenderer::start_solid_program(gl, request.material, request.instance_layout, is_ambient_occlusion_variant, self.color_space, Some((feature_mask, light_feature_mask)), feature_mask & TOON_DRAW_FEATURE_MORPH != 0, true) {
				self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::Variant(variant_key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, key) });
				unit_list.push(PendingKey::Variant(variant_key));
			}
		}
		// 알파 시험 그림자 깊이. (alpha_cutoff 를 준 그림자 드리우개가 있는 머티리얼과 인스턴스 꼴마다 하나, 기본 칸의 것)
		for request in request_list.request_list.iter() {
			if !request.is_shadow_alpha_tested {
				continue;
			}
			let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), request.is_morphed);
			if matches!(self.program_set_table.get(&key), Some(None)) || self.depth_alpha_test_table.contains_key(&key) || self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::DepthAlphaTest(key))) {
				continue;
			}
			if let Ok(program) = ToonRenderer::start_depth_alpha_test_program(gl, request.material, request.instance_layout, self.color_space, request.is_morphed, true) {
				self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::DepthAlphaTest(key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
				unit_list.push(PendingKey::DepthAlphaTest(key));
			}
		}
		if !unit_list.is_empty() {
			// 맡긴 컴파일과 링크 명령을 GPU 로 보낸다. (그리지 않는 프레임에는 명령이 저절로 흘러가지 않아 병렬 짓기가 시작되지 않을 수 있다)
			ToonRenderer::flush_prewarm(gl);
		}
		let program_unit_list: Vec<ShaderProgramKey> = unit_list.into_iter().map(|pending_key| self.read_pending_program_key(pending_key)).collect();
		let mut prewarm = ToonProgramPrewarm { prewarm: ShaderProgramPrewarm::new(program_unit_list) };
		prewarm.step(gl, self);
		prewarm
	}

	//==============================================================================
	/// 맡긴 채 끝내지 않은 프로그램 칸 수. (시험이 미리 짓기가 다 치웠는지 볼 때, 그 시험은 맥 CGL 컨텍스트로 도는 맥 전용이다)
	//==============================================================================
	#[cfg(all(test, target_os = "macos"))]
	pub(crate) fn get_pending_build_count(&self) -> usize {
		self.program_cache.get_pending_build_count()
	}

	//==============================================================================
	/// 맡긴 컴파일과 링크 명령을 GPU 로 보내기. (flush, 기다리지 않는다)
	//==============================================================================
	fn flush_prewarm(gl: &crate::GlContext) {
		#[cfg(test)]
		PREWARM_FLUSH_COUNT.with(|count| count.set(count.get() + 1));
		unsafe {
			gl.flush();
		}
	}

	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 컴파일이 끝난 것을 끝내 칸에 넣는다, 한 걸음에 PREWARM_FINISH_PER_STEP 개까지, 모두 끝내려면 budget 을 usize::MAX 로)
	//==============================================================================
	fn advance_prewarm_units(&mut self, gl: &crate::GlContext, unit_list: &mut Vec<PendingKey>, mut finish_budget: usize) -> bool {
		let mut index = 0;
		while index < unit_list.len() {
			let unit = unit_list[index];
			let is_done = match unit {
				PendingKey::Set(key) => {
					let is_complete = match self.program_cache.get_pending_build(&self.read_pending_program_key(unit)) {
						None => {
							None
						}
						Some(pending_build) => {
							Some(finish_budget > 0 && pending_build.program_list.iter().all(|program| program.is_build_complete(gl)))
						}
					};
					match is_complete {
						None => {
							true
						}
						Some(true) => {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								self.finish_program_set_entry(gl, key, &pending_build.name, Ok(pending_build.program_list));
							}
							finish_budget -= 1;
							true
						}
						Some(false) => {
							false
						}
					}
				}
				PendingKey::AmbientOcclusion(key) => {
					let is_complete = match self.program_cache.get_pending_build(&self.read_pending_program_key(unit)) {
						None => {
							None
						}
						Some(pending_build) => {
							Some(finish_budget > 0 && pending_build.program_list.iter().all(|program| program.is_build_complete(gl)))
						}
					};
					match is_complete {
						None => {
							true
						}
						Some(true) => {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								let program = pending_build.program_list.into_iter().next();
								if let Some(program) = program {
									self.finish_ambient_occlusion(gl, key, &pending_build.name, Ok(program));
								}
							}
							finish_budget -= 1;
							true
						}
						Some(false) => {
							false
						}
					}
				}
				PendingKey::DepthAlphaTest(key) => {
					// 알파 시험 그림자 깊이. (기본 칸이 지어진 뒤 끝내 그 칸에 넣는다, 기본 칸을 짓지 못했으면 버린다)
					if !self.program_cache.has_pending_build(&self.read_pending_program_key(unit)) {
						true // 그릴 때 이미 끝냈거나 머티리얼을 지웠다.
					}
					else if self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Set(key))) {
						false
					}
					else if !matches!(self.program_set_table.get(&key), Some(Some(_))) {
						// 쓰일 칸이 없다.
						let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
						if let Some(pending_build) = taken_build {
							ToonRenderer::delete_programs(gl, &pending_build.program_list);
						}
						true
					}
					else {
						let is_complete = finish_budget > 0 && self.program_cache.get_pending_build(&self.read_pending_program_key(unit)).is_some_and(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
						if is_complete {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								if let Some(program) = pending_build.program_list.into_iter().next() {
									self.finish_depth_alpha_test(gl, key, &pending_build.name, Ok(program));
								}
							}
							finish_budget -= 1;
						}
						is_complete
					}
				}
				PendingKey::Variant(variant_key) => {
					let set_key = (variant_key.0, variant_key.1, variant_key.3 & TOON_DRAW_FEATURE_MORPH != 0);
					let is_set_waiting = self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Set(set_key)));
					let is_ambient_occlusion_waiting = variant_key.2 && self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::AmbientOcclusion(set_key)));
					if !self.program_cache.has_pending_build(&self.read_pending_program_key(unit)) {
						true // 그릴 때 이미 끝냈거나 머티리얼을 지웠다.
					}
					else if is_set_waiting || is_ambient_occlusion_waiting {
						false
					}
					else if !matches!(self.program_set_table.get(&set_key), Some(Some(_))) || (variant_key.2 && !matches!(self.ambient_occlusion_program_table.get(&set_key), Some(Some(_)))) {
						// 쓰일 몸이 없다. (기본 칸이나 모서리 어둠 몸을 짓지 못했다)
						let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
							ToonRenderer::delete_programs(gl, &pending_build.program_list);
						}
						true
					}
					else {
						let is_complete = finish_budget > 0 && self.program_cache.get_pending_build(&self.read_pending_program_key(unit)).is_some_and(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
						if is_complete {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								if let Some(program) = pending_build.program_list.into_iter().next() {
									self.finish_solid_variant(gl, variant_key, &pending_build.name, Ok(program));
								}
							}
							finish_budget -= 1;
						}
						is_complete
					}
				}
			};
			if is_done {
				unit_list.remove(index);
			}
			else {
				index += 1;
			}
		}
		if !unit_list.is_empty() {
			// 그리지 않는 프레임에도 맡긴 짓기가 나아가게 명령을 보낸다.
			ToonRenderer::flush_prewarm(gl);
		}
		unit_list.is_empty()
	}

	//==============================================================================
	/// 머티리얼의 프로그램 지우기. (모든 인스턴스 꼴의 것, 다시 그리면 새로 짓는다)
	///
	/// # 인자
	/// - `gl`: 프로그램을 지은 GL 컨텍스트.
	/// - `material`: 프로그램을 지울 머티리얼.
	//==============================================================================
	pub fn delete_material(&mut self, gl: &crate::GlContext, material: &ToonMaterial) {
		let material_id = material.get_id();
		// 미리 짓기가 맡겨 둔 것도 지운다.
		self.program_cache.delete_material_pending_builds(gl, material_id);
		let alpha_test_key_list: Vec<(u32, u32, bool)> = self.depth_alpha_test_table.keys().filter(|key| key.0 == material_id).copied().collect();
		for alpha_test_key in alpha_test_key_list {
			if let Some(Some(entry)) = self.depth_alpha_test_table.remove(&alpha_test_key) {
				entry.program.destroy(gl);
				self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
			}
		}
		let mut key_list: Vec<(u32, u32, bool)> = self.program_set_table.keys().filter(|key| key.0 == material_id).copied().collect();
		key_list.extend(self.ambient_occlusion_program_table.keys().filter(|key| key.0 == material_id && !self.program_set_table.contains_key(key)).copied());
		for key in key_list {
			if let Some(Some(program_set)) = self.program_set_table.remove(&key) {
				ToonRenderer::delete_program_set(gl, &program_set);
				// 지운 프로그램의 이름은 GL 이 다시 줄 수 있어 기억한 유니폼 값도 버린다.
				let uniform_slot_table = self.uniform_slot_table.get_mut();
				for program in program_set.solid.iter().chain([&program_set.outline, &program_set.depth]).map(|entry| &entry.program) {
					uniform_slot_table.remove(&program.get_program());
				}
			}
			let variant_key_list: Vec<(u32, u32, bool, u32, u32)> = self.solid_variant_table.keys().filter(|variant_key| variant_key.0 == key.0 && variant_key.1 == key.1).copied().collect();
			for variant_key in variant_key_list {
				if let Some(Some(entry)) = self.solid_variant_table.remove(&variant_key) {
					entry.program.destroy(gl);
					self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
				}
			}
			// 모서리 어둠 칸은 몸만 제 것이다. (바깥선과 그림자 깊이는 기본 칸이 지운다)
			if let Some(Some(ToonAmbientOcclusionSet { solid: Some(entry) })) = self.ambient_occlusion_program_table.remove(&key) {
				entry.program.destroy(gl);
				self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
			}
		}
	}

	//==============================================================================
	/// 세 프로그램 지우기.
	//==============================================================================
	fn delete_program_set(gl: &crate::GlContext, program_set: &ToonProgramSet) {
		if let Some(solid) = program_set.solid.as_ref() {
			solid.program.destroy(gl);
		}
		program_set.outline.program.destroy(gl);
		program_set.depth.program.destroy(gl);
	}

	//==============================================================================
	/// 빛 묶음 짓기. (그리기마다 ToonDrawOptions 의 light_set 으로 줄 것, 기본 빛과 같은 값으로 시작)
	///
	/// # 돌려줌
	/// 기본 빛과 같은 값으로 시작하는 새 빛 묶음.
	//==============================================================================
	pub fn create_light_set(&self) -> ToonLightSet {
		ToonLightSet::new()
	}

	//==============================================================================
	/// 기본 빛 묶음 반환.
	///
	/// # 돌려줌
	/// 기본 빛 묶음.
	//==============================================================================
	pub fn get_light_set(&self) -> &ToonLightSet {
		&self.light_set
	}

	//==============================================================================
	/// 기본 빛 묶음 반환. (고칠 때)
	///
	/// # 돌려줌
	/// 기본 빛 묶음. (고칠 수 있는 참조)
	//==============================================================================
	pub fn get_light_set_mut(&mut self) -> &mut ToonLightSet {
		&mut self.light_set
	}

	//==============================================================================
	/// 인스턴스 꼴 짓기. ((이름, 크기) 목록, toonmaterial.rs 의 ToonInstanceLayout)
	///
	/// # 인자
	/// - `attributes`: (이름, 크기) 의 목록.
	///
	/// # 돌려줌
	/// 지은 인스턴스 꼴. 이름이 셰이더 이름 꼴이 아니거나 겹치거나, 크기가 맞지 않거나, 사용자 어트리뷰트가 너무 많으면 Err(오류 글).
	//==============================================================================
	pub fn create_instance_layout(&self, attributes: &[(&str, usize)]) -> Result<ToonInstanceLayout, String> {
		ToonInstanceLayout::new(attributes)
	}

	//==============================================================================
	/// 영구 인스턴스 버퍼 짓기. (꼴의 수 개수씩 담은 data, ToonBufferUsage::Static 이면 한 번 올리고 오래 그림)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지을 GL 컨텍스트.
	/// - `instance_layout`: 인스턴스 하나의 꼴.
	/// - `data`: 꼴의 수 개수씩 인스턴스를 이어 담은 수.
	/// - `usage`: ToonBufferUsage 의 값. (Static 이면 한 번 올리고 오래 그림)
	///
	/// # 돌려줌
	/// 인스턴스 버퍼. 버퍼를 짓지 못하면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn create_instance_buffer(&self, gl: &crate::GlContext, instance_layout: &ToonInstanceLayout, data: &[f32], usage: ToonBufferUsage) -> Result<ToonInstanceBuffer, String> {
		let gl_usage = match usage {
			ToonBufferUsage::Static => {
				glow::STATIC_DRAW
			}
			ToonBufferUsage::Dynamic => {
				glow::DYNAMIC_DRAW
			}
		};
		unsafe {
			let buffer = crate::core::glstatecache::create_buffer(gl)?;
			crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(buffer));
			gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, float_slice_to_bytes(data), gl_usage);
			Ok(ToonInstanceBuffer { layout: instance_layout.clone(), buffer, usage: gl_usage, float_count: Cell::new(data.len()), vertex_array_list: RefCell::new(Vec::new()), id: NEXT_INSTANCE_BUFFER_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed), generation: Cell::new(0), bounds: Cell::new(read_instance_bounds(instance_layout, data)), data: RefCell::new(if instance_layout.has_matrix() { Some(data.to_vec()) } else { None }) })
		}
	}

	//==============================================================================
	/// 인스턴스 버퍼 고치기. (전체를 다시 올림)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지은 GL 컨텍스트.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `data`: 새 수. (인스턴스 수가 바뀌어도 된다)
	//==============================================================================
	pub fn update_instance_buffer(&self, gl: &crate::GlContext, instance_buffer: &ToonInstanceBuffer, data: &[f32]) {
		unsafe {
			crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(instance_buffer.buffer));
			gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, float_slice_to_bytes(data), instance_buffer.usage);
		}
		instance_buffer.float_count.set(data.len());
		*instance_buffer.data.borrow_mut() = if instance_buffer.layout.has_matrix() { Some(data.to_vec()) } else { None };
		instance_buffer.bounds.set(read_instance_bounds(&instance_buffer.layout, data));
		instance_buffer.generation.set(instance_buffer.generation.get() + 1);
		#[cfg(test)]
		count_instance_upload();
	}

	//==============================================================================
	/// 인스턴스 버퍼의 일부 고치기. (first_instance 번째부터 data 의 인스턴스 수만큼만 올림, bufferSubData)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지은 GL 컨텍스트.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `first_instance`: 고칠 첫 인스턴스 번호. (0 부터)
	/// - `data`: 꼴의 수 개수씩 고칠 인스턴스를 이어 담은 수. (버퍼에 든 인스턴스 수를 넘으면 Err, 늘리려면 update_instance_buffer)
	///
	/// # 돌려줌
	/// 고쳤으면 Ok. 자리가 맞지 않으면 Err(까닭 글).
	///
	/// # 예제
	/// 바위 하나만 옮기고 다시 올리지 않고 그리기
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Matrix4, MeshBuilder, ToonBufferUsage, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn move_one_rock(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#909098", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)])?;
	/// 	let mut data: Vec<f32> = Vec::new();
	/// 	for index in 0..3 {
	/// 		data.extend_from_slice(Matrix4::create_translation(index as f64 - 1.0, 0.0, 0.0).get_elements());
	/// 		data.extend_from_slice(&[1.0, 1.0, 1.0, 1.0]);
	/// 	}
	/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Dynamic)?;
	/// 	let mut moved: Vec<f32> = Vec::new();
	/// 	moved.extend_from_slice(Matrix4::create_translation(0.0, 0.5, 0.0).get_elements());
	/// 	moved.extend_from_slice(&[1.0, 0.6, 0.6, 1.0]);
	/// 	renderer.update_instance_buffer_range(gl, &instance_buffer, 1, &moved)?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
	/// 	renderer.draw_mesh_instance_buffer(gl, &rock_mesh, &instance_buffer, 3, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	assert_eq!(instance_buffer.get_generation(), 1);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_instance_buffer_range(&self, gl: &crate::GlContext, instance_buffer: &ToonInstanceBuffer, first_instance: usize, data: &[f32]) -> Result<(), String> {
		let layout_float_count = instance_buffer.layout.get_float_count();
		let float_offset = first_instance * layout_float_count;
		if data.len() % layout_float_count != 0 || float_offset + data.len() > instance_buffer.float_count.get() {
			return Err(format!("인스턴스 버퍼의 고칠 자리가 맞지 않는다: {} 번부터 수 {} 개 (버퍼의 수 {} 개)", first_instance, data.len(), instance_buffer.float_count.get()));
		}
		if data.is_empty() {
			return Ok(());
		}
		unsafe {
			crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(instance_buffer.buffer));
			gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, (float_offset * 4) as i32, float_slice_to_bytes(data));
		}
		let mut copy = instance_buffer.data.borrow_mut();
		if let Some(copy) = copy.as_mut() {
			copy[float_offset..float_offset + data.len()].copy_from_slice(data);
			instance_buffer.bounds.set(read_instance_bounds(&instance_buffer.layout, copy));
		}
		instance_buffer.generation.set(instance_buffer.generation.get() + 1);
		#[cfg(test)]
		count_instance_upload();
		Ok(())
	}

	//==============================================================================
	/// 인스턴스 버퍼 지우기. (그 버퍼로 지은 버텍스 어레이도, 모형보다 먼저 지운다)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지은 GL 컨텍스트.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	//==============================================================================
	pub fn delete_instance_buffer(&self, gl: &crate::GlContext, instance_buffer: ToonInstanceBuffer) {
		unsafe {
			for (_, body_vertex_array, outline_vertex_array) in instance_buffer.vertex_array_list.borrow().iter() {
				crate::core::glstatecache::delete_vertex_array(gl, *body_vertex_array);
				if let Some(outline_vertex_array) = outline_vertex_array {
					crate::core::glstatecache::delete_vertex_array(gl, *outline_vertex_array);
				}
			}
			crate::core::glstatecache::delete_buffer(gl, instance_buffer.buffer);
		}
	}

	//==============================================================================
	/// 텍스처 짓기. (RGBA 바이트 너비 x 높이 x 4, 그림 풀기는 decode_glb_image 나 image 크레이트)
	/// - 선형 색 공간(ColorSpace::Linear)이면 색 텍스처(바탕색, 빛남, 데칼, 매트캡, 천사 고리, 램프)를 sRGB 형식(SRGB8_ALPHA8)으로 올린다.
	///   GPU 가 읽을 때 선형으로 풀어 거르기와 밉맵이 선형 공간에서 일어나고, 셰이더는 받은 값을 선형 색으로 그대로 쓴다. (유니티, 언리얼의 sRGB 텍스처와 같음)
	///   노멀, 마스크, 번호 같은 자료 텍스처는 is_color_data: false 로 RGBA8 에 그대로 올린다. (머티리얼 조각이 읽는 자료)
	/// - 감마 색 공간(기본)은 is_color_data 와 상관없이 RGBA 로 올리고 셰이더가 색 텍스처를 pow 2.2 로 선형으로 바꾼다. (지금까지와 같음)
	/// - 밉맵 텍스처는 품질 항목 TextureAnisotropy(강제일 때, 가까운 화소 거르기는 빼고)와 TextureMipmapLimit(TEXTURE_BASE_LEVEL)를 따른다. 올릴 때 걸고, 바뀌면 다음 begin_frame 에서 다시 건다.
	///
	/// # 인자
	/// - `gl`: 텍스처를 지을 GL 컨텍스트.
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	/// - `pixels`: RGBA 바이트. (너비 x 높이 x 4 개 이상)
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 지은 RGBA 텍스처. 너비나 높이가 0 이거나 바이트가 모자라거나 텍스처를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn create_texture(&self, gl: &crate::GlContext, width: u32, height: u32, pixels: &[u8], options: ToonTextureOptions) -> Result<GlTexture, String> {
		let texture = upload_texture(gl, width, height, pixels, options, self.color_space)?;
		apply_uploaded_texture_quality(gl, &self.texture_quality_tracker, texture, width, height, options);
		Ok(texture)
	}

	//==============================================================================
	/// 텍스처를 비동기로 짓기. (그림 파일의 바이트를 주 스레드 밖에서 풀고, 큰 그림은 여러 프레임에 나눠 올린다, 원본 createTextureAsync)
	/// - 데스크탑은 그림 풀기 일꾼 스레드가 곧은 알파 RGBA 로 푼다. 웹은 createImageBitmap(premultiplyAlpha none, colorSpaceConversion none) 으로 브라우저가 푼다.
	///   박힌 색 프로필(ICC, gAMA 같은)은 바꾸지 않고 EXIF 방향은 따른다. (원본과 같은 3D 텍스처 관례)
	///   데스크탑은 PNG, JPEG, WebP, GIF 의 첫 장, BMP, ICO 를 푼다. (AVIF 와 SVG 는 실패, 웹은 브라우저가 푸는 꼴 모두)
	/// - 너비 x 높이 x 4 바이트가 한 프레임 몫(with_upload_bytes_per_frame, 기본 4 MiB)을 넘으면 줄 띠로 나눠 프레임마다 하나씩 올린다.
	///   밉맵은 다 올린 뒤 한 번 짓는다. 나누지 않으면 create_texture 와 같은 길로 올린다. 나눠 올린 것도 화소가 같다.
	/// - 애셋 경로나 주소는 create_texture_async_from_path 가 받는다. (원본은 createTextureAsync 한 함수가 둘 다 받는다)
	/// - gl 이 엔진 Graphic 이 지은 컨텍스트가 아니면 프레임을 건너 닿을 수 없어 이 자리에서 풀고 올린다. (웹은 실패)
	///
	/// # 인자
	/// - `gl`: 텍스처를 지을 GL 컨텍스트. (엔진 Graphic 의 것)
	/// - `bytes`: 그림 파일의 바이트.
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 다 올린 RGBA 텍스처나 실패 까닭으로 끝나는 퓨처. (엔진 작업 안에서 await 한다)
	///
	/// # 예제
	/// 엔진 작업 안에서 바탕색 텍스처를 뒤에서 풀어 짓기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{EngineContext, ToonRenderer, ToonTextureOptions};
	///
	/// async fn load_base_color(engine_context: &mut EngineContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
	/// 	let bytes = engine_context.with(|engine| engine.request_asset_bytes("examples/assets/atlas/icons.png")).await?;
	/// 	let texture_future = engine_context.with_graphic(|_, graphic| renderer.create_texture_async(graphic.get_gl(), bytes.to_vec(), ToonTextureOptions { is_repeated: false, ..ToonTextureOptions::default() }));
	/// 	texture_future.ok_or_else(|| String::from("no graphic"))?.await
	/// }
	/// ```
	//==============================================================================
	pub fn create_texture_async(&self, gl: &crate::GlContext, bytes: Vec<u8>, options: ToonTextureOptions) -> ToonTextureFuture {
		let mut texture_future = self.create_texture_future(gl, options);
		#[cfg(not(target_arch = "wasm32"))]
		{
			if texture_future.gl_owner.is_none() {
				texture_future.result = Some(crate::core::image::Image::decode_texture_straight_pixels(&bytes).and_then(|(width, height, pixels)| {
					let texture = upload_texture(gl, width, height, &pixels, options, self.color_space)?;
					apply_uploaded_texture_quality(gl, &self.texture_quality_tracker, texture, width, height, options);
					Ok(texture)
				}));
				return texture_future;
			}
			texture_future.decode = Some(ToonTextureDecode::Worker(crate::core::imagedecodepool::ImageDecodeJob::start_with(bytes, crate::core::image::Image::decode_texture_straight_pixels)));
		}
		#[cfg(target_arch = "wasm32")]
		{
			if texture_future.gl_owner.is_none() {
				texture_future.result = Some(Err(String::from("ToonRenderer: 엔진 Graphic 의 GL 컨텍스트가 아니라 비동기로 지을 수 없다")));
				return texture_future;
			}
			match start_browser_bitmap_decode(&bytes) {
				Ok(bitmap_future) => {
					texture_future.decode = Some(ToonTextureDecode::Browser(bitmap_future));
				}
				Err(error_message) => {
					texture_future.result = Some(Err(error_message));
				}
			}
		}
		texture_future
	}

	//==============================================================================
	/// 애셋 경로나 주소로 텍스처를 비동기로 짓기. (원본 createTextureAsync 에 주소를 준 것, 읽은 바이트는 create_texture_async 와 같은 길로 푼다)
	/// - 데스크탑은 엔진의 애셋 경로 풀기(Engine::resolve_asset_path, 애셋 폴더 후보)로 파일을 찾아 그 자리에서 읽는다. (Engine::request_asset_bytes 와 같다, data: 주소도 된다)
	///   풀기는 그림 풀기 일꾼 스레드가 한다. PNG, JPEG, WebP, GIF 의 첫 장, BMP, ICO 를 풀고 AVIF 와 SVG 는 실패다.
	/// - 웹은 엔진의 공용 받기로 asset_base_url + 경로를 받은 뒤 createImageBitmap 으로 푼다. (받는 동안과 푸는 동안 프레임은 계속 돈다)
	/// - 파일이나 주소를 받지 못하면 그 까닭으로 끝난다. 나눠 올리기(with_upload_bytes_per_frame)와 GL 컨텍스트 규칙은 create_texture_async 와 같다.
	///
	/// # 인자
	/// - `engine`: 애셋 경로를 풀고 받을 엔진.
	/// - `gl`: 텍스처를 지을 GL 컨텍스트. (엔진 Graphic 의 것)
	/// - `asset_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소. (웹은 asset_base_url 기준)
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 다 올린 RGBA 텍스처나 실패 까닭으로 끝나는 퓨처. (엔진 작업 안에서 await 한다)
	///
	/// # 예제
	/// 엔진 작업 안에서 애셋 경로로 바탕색 텍스처 짓기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{EngineContext, ToonRenderer, ToonTextureOptions};
	///
	/// async fn load_base_color(engine_context: &mut EngineContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
	/// 	let texture_future = engine_context.with_graphic(|engine, graphic| renderer.create_texture_async_from_path(engine, graphic.get_gl(), "examples/assets/atlas/icons.png", ToonTextureOptions::default()));
	/// 	texture_future.ok_or_else(|| String::from("no graphic"))?.await
	/// }
	/// ```
	//==============================================================================
	pub fn create_texture_async_from_path(&self, engine: &crate::core::engine::Engine, gl: &crate::GlContext, asset_path: &str, options: ToonTextureOptions) -> ToonTextureFuture {
		#[cfg(not(target_arch = "wasm32"))]
		{
			let load_handle = engine.request_asset_bytes(asset_path);
			match load_handle.get_bytes() {
				Some(bytes) => {
					self.create_texture_async(gl, bytes.as_ref().clone(), options)
				}
				None => {
					let mut texture_future = self.create_texture_future(gl, options);
					texture_future.result = Some(Err(load_handle.get_error_message().unwrap_or_else(|| format!("ToonRenderer: 텍스처 그림을 읽지 못했다 ({})", asset_path))));
					texture_future
				}
			}
		}
		#[cfg(target_arch = "wasm32")]
		{
			let mut texture_future = self.create_texture_future(gl, options);
			if texture_future.gl_owner.is_none() {
				texture_future.result = Some(Err(String::from("ToonRenderer: 엔진 Graphic 의 GL 컨텍스트가 아니라 비동기로 지을 수 없다")));
				return texture_future;
			}
			let asset_url = engine.create_asset_url(asset_path);
			texture_future.decode = Some(ToonTextureDecode::Fetch(Box::pin(async move {
				crate::platform::web::fetch_bytes(&asset_url, false).await
			})));
			texture_future
		}
	}

	//==============================================================================
	/// 아직 아무것도 맡기지 않은 텍스처 퓨처 짓기. (create_texture_async 와 create_texture_async_from_path 가 같이 쓴다)
	//==============================================================================
	fn create_texture_future(&self, gl: &crate::GlContext, options: ToonTextureOptions) -> ToonTextureFuture {
		ToonTextureFuture {
			gl_owner: crate::core::decodedimagestore::find_owner_context(gl),
			options,
			color_space: self.color_space,
			upload_bytes_per_frame: TOON_TEXTURE_UPLOAD_BYTES_PER_FRAME,
			decode: None,
			upload: None,
			result: None,
			texture_quality_tracker: self.texture_quality_tracker.clone(),
		}
	}

	//==============================================================================
	/// 텍스처 지우기.
	///
	/// # 인자
	/// - `gl`: 텍스처를 지은 GL 컨텍스트.
	/// - `texture`: 지울 텍스처.
	//==============================================================================
	pub fn delete_texture(&self, gl: &crate::GlContext, texture: GlTexture) {
		self.texture_quality_tracker.remove(texture);
		unsafe {
			crate::core::glstatecache::delete_texture(gl, texture);
		}
	}

	//==============================================================================
	/// 빈 그림자 텍스처 짓기. (1x1 깊이 1, 비교 샘플링)
	//==============================================================================
	fn create_empty_shadow_texture(gl: &crate::GlContext) -> Result<GlTexture, String> {
		unsafe {
			let texture = crate::core::glstatecache::create_texture(gl)?;
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + SHADOW_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			// 웹의 glow 는 UNSIGNED_INT 바이트를 u32 배열로 보므로 4 바이트 맞춘 u32 에서 바이트를 읽는다.
			let depth_values = [u32::MAX];
			let depth_bytes = index_slice_to_bytes(&depth_values);
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, 1, 1, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(Some(depth_bytes)));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			Ok(texture)
		}
	}

	//==============================================================================
	/// 렌더러 지우기. (모든 프로그램과 빈 텍스처, 모형과 인스턴스 버퍼와 텍스처는 따로)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		for program_set in self.program_set_table.values().flatten() {
			ToonRenderer::delete_program_set(gl, program_set);
		}
		for entry in self.ambient_occlusion_program_table.values().flatten().filter_map(|ambient_occlusion_set| ambient_occlusion_set.solid.as_ref()).chain(self.solid_variant_table.values().flatten()).chain(self.depth_alpha_test_table.values().flatten()) {
			entry.program.destroy(gl);
		}
		self.program_cache.destroy(gl);
		self.uniform_slot_table.borrow_mut().clear();
		self.joint_block_buffer.destroy(gl);
		for block_cache in [&self.material_blocks, &self.outline_blocks] {
			let mut block_cache = block_cache.borrow_mut();
			for block in block_cache.blocks.drain(..) {
				unsafe {
					crate::core::glstatecache::delete_buffer(gl, block.buffer);
				}
			}
			block_cache.table.clear();
			block_cache.bound_serial = 0;
		}
		for slot_list in [&self.batch_slots, &self.shadow_batch_slots] {
			for slot in slot_list.borrow_mut().drain(..) {
				ToonRenderer::delete_batch_slot(gl, slot);
			}
		}
		{
			let mut frame_ring = self.frame_ring.borrow_mut();
			for page in frame_ring.pages.drain(..) {
				unsafe {
					crate::core::glstatecache::delete_buffer(gl, page.buffer);
				}
			}
			frame_ring.write_page = None;
			frame_ring.bound_buffer = None;
			frame_ring.block_page = None;
		}
		unsafe {
			crate::core::glstatecache::delete_texture(gl, self.empty_shadow_texture);
			if let Some(shadow_depth_sampler) = self.shadow_depth_sampler.take() {
				gl.delete_sampler(shadow_depth_sampler);
			}
			crate::core::glstatecache::delete_texture(gl, self.white_texture);
		}
	}

	//==============================================================================
	/// 꼭짓점 버퍼 만들기.
	//==============================================================================
	unsafe fn create_array_buffer(gl: &crate::GlContext, data: &[f32], usage: u32) -> Option<GlBuffer> {
		let buffer = crate::core::glstatecache::create_buffer(gl).ok()?;
		crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(buffer));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, float_slice_to_bytes(data), usage);
		Some(buffer)
	}

	//==============================================================================
	/// 번호 버퍼 만들기. (지금 묶인 버텍스 어레이에 붙는다)
	//==============================================================================
	unsafe fn create_index_buffer(gl: &crate::GlContext, data: &[u32]) -> Option<GlBuffer> {
		let buffer = crate::core::glstatecache::create_buffer(gl).ok()?;
		crate::core::glstatecache::bind_buffer(gl, glow::ELEMENT_ARRAY_BUFFER, Some(buffer));
		gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, index_slice_to_bytes(data), glow::STATIC_DRAW);
		Some(buffer)
	}

	//==============================================================================
	/// 모형 올리기. (몸이 비면 None)
	/// - GL 버퍼나 버텍스 어레이를 짓다 실패하면 그때까지 지은 것을 지우고 None 을 돌려준다.
	///
	/// # 인자
	/// - `gl`: 모형을 올릴 GL 컨텍스트.
	/// - `arrays`: MeshBuilder::read_arrays 나 read_glb_arrays 의 결과.
	///
	/// # 돌려줌
	/// GPU 에 올린 모형. (몸의 꼭짓점 번호가 비거나 GL 버퍼를 짓지 못하면 None)
	//==============================================================================
	pub fn create_mesh(&self, gl: &crate::GlContext, arrays: &ToonMeshArrays) -> Option<ToonMesh> {
		ToonRenderer::create_mesh_objects(gl, arrays)
	}

	//==============================================================================
	/// 모형의 노멀 다시 올리기. (몸 꼭짓점 버퍼의 노멀 칸만 고침, 실행 중에 구면 노멀을 다시 굽는 슬라이더 같은 것, 원본 updateMeshNormals)
	/// - 몸 꼭짓점은 VERTEX_FLOAT_COUNT 씩 이어 담겨 노멀이 꼭짓점마다 4 ~ 6 번째 수(바이트 12 ~ 23)에 든다. (attach_body_attributes 의 꼴)
	/// - 처음 부를 때 몸 꼭짓점 버퍼를 GPU 에서 한 번 읽어 사본을 둔다. (glGetBufferSubData, WebGL2 의 getBufferSubData, 한 번 기다림) 부르지 않는 모형은 사본이 없다.
	/// - 사본의 노멀 칸에 normals 를 쓰고, 고친 꼭짓점이 든 자리만 bufferSubData 로 올린다. 자리, 색, 재질, 무늬 칸은 사본 값 그대로라 바뀌지 않는다.
	/// - 몸의 그리기, 인스턴스 그리기, 묶음 그리기가 모두 이 버퍼를 같이 쓴다. 바깥선 껍데기, 경계 구, 그림자 맵(깊이)은 노멀을 쓰지 않아 그대로다.
	/// - 원래 노멀로 되돌리려면 처음 노멀(MeshBuilder::read_arrays 의 vertex_data 에서 읽어 둔 것)을 다시 올린다.
	///
	/// # 인자
	/// - `gl`: 모형을 올린 GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `normals`: 꼭짓점마다 노멀 [x, y, z]. (first_vertex 부터 normals.len() / 3 개, blend_sphere_normals 의 결과)
	/// - `first_vertex`: 고칠 첫 꼭짓점 번호. (0 부터)
	///
	/// # 돌려줌
	/// 고쳤으면 Ok. normals 가 셋씩 나뉘지 않거나 몸 꼭짓점 수를 넘으면 Err(까닭 글). (원본은 던진다)
	///
	/// # 예제
	/// 슬라이더로 머리의 구면 노멀 몫을 바꿀 때마다 다시 올리기
	/// ```rust,no_run
	/// use vanilla::{blend_sphere_normals, create_faceted_chunk_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3, VERTEX_FLOAT_COUNT};
	///
	/// fn bake_head_normals(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_faceted_chunk_geometry(0.4, &[1.0, 0.92, 1.08, 0.96], [1.0, 1.1, 1.0]), &Matrix4::create_translation(0.0, 1.2, 0.0), "#f8e0c8", ToonPartOptions::default());
	/// 	let arrays = builder.read_arrays();
	/// 	let mesh = renderer.create_mesh(gl, &arrays).ok_or("mesh failed")?;
	/// 	let mut positions = Vec::new();
	/// 	let mut original_normals = Vec::new();
	/// 	for vertex in arrays.vertex_data.chunks(VERTEX_FLOAT_COUNT) {
	/// 		positions.extend(vertex[0..3].iter().map(|value| *value as f64));
	/// 		original_normals.extend(vertex[3..6].iter().map(|value| *value as f64));
	/// 	}
	/// 	let on_slider_change = |renderer: &ToonRenderer, blend: f64| renderer.update_mesh_normals(gl, &mesh, &blend_sphere_normals(&positions, Some(&original_normals), [0.0, 1.2, -0.05], blend), 0);
	/// 	on_slider_change(&renderer, 0.8)?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.4, 2.5), Vector3::create(0.0, 1.2, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	on_slider_change(&renderer, 0.0)?;
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_mesh_normals(&self, gl: &crate::GlContext, mesh: &ToonMesh, normals: &[f32], first_vertex: usize) -> Result<(), String> {
		let mut vertex_data_copy = mesh.vertex_data_copy.borrow_mut();
		unsafe {
			crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(mesh.vertex_buffer));
			if vertex_data_copy.is_none() {
				let byte_length = gl.get_buffer_parameter_i32(glow::ARRAY_BUFFER, glow::BUFFER_SIZE).max(0) as usize;
				let mut bytes = vec![0u8; byte_length];
				gl.get_buffer_sub_data(glow::ARRAY_BUFFER, 0, &mut bytes);
				*vertex_data_copy = Some(bytes.chunks_exact(4).map(|value| f32::from_ne_bytes([value[0], value[1], value[2], value[3]])).collect());
			}
		}
		let vertex_data_copy = vertex_data_copy.as_mut().unwrap();
		let mesh_vertex_count = vertex_data_copy.len() / VERTEX_FLOAT_COUNT;
		let vertex_count = normals.len() / 3;
		if normals.len() % 3 != 0 || first_vertex > mesh_vertex_count || vertex_count > mesh_vertex_count - first_vertex {
			return Err(format!("모형의 노멀을 고칠 자리가 맞지 않는다: {} 번부터 노멀 수 {} 개 (몸 꼭짓점 {} 개)", first_vertex, normals.len(), mesh_vertex_count));
		}
		if vertex_count == 0 {
			return Ok(());
		}
		for (vertex_index, normal) in normals.chunks(3).enumerate() {
			let vertex_offset = (first_vertex + vertex_index) * VERTEX_FLOAT_COUNT;
			vertex_data_copy[vertex_offset + 3..vertex_offset + 6].copy_from_slice(normal);
		}
		// 고친 꼭짓점이 든 자리만 올린다.
		let float_start = first_vertex * VERTEX_FLOAT_COUNT;
		let float_end = (first_vertex + vertex_count) * VERTEX_FLOAT_COUNT;
		unsafe {
			gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, (float_start * 4) as i32, float_slice_to_bytes(&vertex_data_copy[float_start..float_end]));
		}
		Ok(())
	}

	//==============================================================================
	/// 모형의 GL 객체 짓기. (create_mesh 의 몸, 짓다 실패하면 그때까지 지은 버퍼와 버텍스 어레이를 지운다)
	//==============================================================================
	fn create_mesh_objects(gl: &crate::GlContext, arrays: &ToonMeshArrays) -> Option<ToonMesh> {
		if arrays.index_data.is_empty() {
			return None;
		}
		let mut created_buffer_list = Vec::new();
		let mut created_vertex_array_list = Vec::new();
		let mesh = unsafe {
			ToonRenderer::build_mesh_objects(gl, arrays, &mut created_buffer_list, &mut created_vertex_array_list)
		};
		if mesh.is_none() {
			unsafe {
				crate::core::glstatecache::bind_vertex_array(gl, None);
				for vertex_array in created_vertex_array_list {
					crate::core::glstatecache::delete_vertex_array(gl, vertex_array);
				}
				for buffer in created_buffer_list {
					crate::core::glstatecache::delete_buffer(gl, buffer);
				}
			}
		}
		mesh
	}

	//==============================================================================
	/// 모형의 버퍼와 버텍스 어레이 짓기. (지은 것을 차례로 created_* 에 적는다, 하나라도 짓지 못하면 None)
	//==============================================================================
	unsafe fn build_mesh_objects(gl: &crate::GlContext, arrays: &ToonMeshArrays, created_buffer_list: &mut Vec<GlBuffer>, created_vertex_array_list: &mut Vec<GlVertexArray>) -> Option<ToonMesh> {
		let is_skinned = !arrays.skin_data.is_empty();
		let vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
		let has_uv = vertex_count > 0 && arrays.uv_data.len() >= vertex_count * 2;
		let has_second_uv = has_uv && arrays.uv1_data.len() >= vertex_count * 2;
		let (bounding_center, mut bounding_radius) = read_bounding_sphere(&arrays.vertex_data, VERTEX_FLOAT_COUNT);
		if is_skinned {
			bounding_radius *= 1.5;
		}
		bounding_radius += read_morph_extent(&arrays.morph_targets);
		let mut buffer_list = Vec::new();

		// 인스턴스 버퍼. (보통 그리기에서도 인스턴스 어트리뷰트가 켜져 있으므로 한 인스턴스 분량을 늘 채워 둔다, 비면 드라이버가 버퍼 밖을 읽는다)
		let mut default_instance = Matrix4::default().elements.to_vec();
		default_instance.extend_from_slice(&[1.0; 4]);
		let instance_buffer = ToonRenderer::create_array_buffer(gl, &default_instance, glow::DYNAMIC_DRAW)?;
		created_buffer_list.push(instance_buffer);

		// 몸.
		let vertex_buffer = ToonRenderer::create_array_buffer(gl, &arrays.vertex_data, glow::STATIC_DRAW)?;
		created_buffer_list.push(vertex_buffer);
		buffer_list.push(vertex_buffer);
		let skin_buffer = if is_skinned {
			let skin_buffer = ToonRenderer::create_array_buffer(gl, &arrays.skin_data, glow::STATIC_DRAW)?;
			created_buffer_list.push(skin_buffer);
			buffer_list.push(skin_buffer);
			Some(skin_buffer)
		}
		else {
			None
		};
		let uv_buffer = if has_uv {
			let uv_buffer = ToonRenderer::create_array_buffer(gl, &read_uv_data(&arrays.uv_data, if has_second_uv { Some(&arrays.uv1_data) } else { None }, vertex_count), glow::STATIC_DRAW)?;
			created_buffer_list.push(uv_buffer);
			buffer_list.push(uv_buffer);
			Some(uv_buffer)
		}
		else {
			None
		};
		let body_vertex_array = crate::core::glstatecache::create_vertex_array(gl).ok()?;
		created_vertex_array_list.push(body_vertex_array);
		crate::core::glstatecache::bind_vertex_array(gl, Some(body_vertex_array));
		let body_index_buffer = ToonRenderer::create_index_buffer(gl, &arrays.index_data)?;
		created_buffer_list.push(body_index_buffer);
		buffer_list.push(body_index_buffer);
		let mut mesh = ToonMesh {
			mesh_id: NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed),
			body_vertex_array,
			body_index_count: arrays.index_data.len() as i32,
			outline_vertex_array: None,
			outline_index_count: 0,
			instance_buffer,
			buffer_list: Vec::new(),
			is_skinned,
			has_uv,
			has_second_uv,
			bounding_center,
			bounding_radius,
			vertex_buffer,
			vertex_data_copy: RefCell::new(None),
			skin_buffer,
			uv_buffer,
			body_index_buffer,
			outline_buffer: None,
			outline_skin_buffer: None,
			outline_index_buffer: None,
			morph: None,
			outline_morph: None,
			morph_target_names: Vec::new(),
			morph_weights: Vec::new(),
		};
		ToonRenderer::attach_body_attributes(gl, &mesh);
		ToonRenderer::attach_instance_attributes(gl, instance_buffer);

		// 바깥선 껍데기. (바탕 자리 3 과 미는 쪽 3, 미는 쪽은 지은 굵기의 사본 자리 - 바탕 자리, 바탕이 없으면 0)
		if !arrays.outline_index_data.is_empty() {
			let outline_buffer = ToonRenderer::create_array_buffer(gl, &read_outline_vertex_data(&arrays.outline_vertex_data, &arrays.outline_base_data), glow::STATIC_DRAW)?;
			created_buffer_list.push(outline_buffer);
			buffer_list.push(outline_buffer);
			if is_skinned && !arrays.outline_skin_data.is_empty() {
				let outline_skin_buffer = ToonRenderer::create_array_buffer(gl, &arrays.outline_skin_data, glow::STATIC_DRAW)?;
				created_buffer_list.push(outline_skin_buffer);
				buffer_list.push(outline_skin_buffer);
				mesh.outline_skin_buffer = Some(outline_skin_buffer);
			}
			let outline_vertex_array = crate::core::glstatecache::create_vertex_array(gl).ok()?;
			created_vertex_array_list.push(outline_vertex_array);
			crate::core::glstatecache::bind_vertex_array(gl, Some(outline_vertex_array));
			let outline_index_buffer = ToonRenderer::create_index_buffer(gl, &arrays.outline_index_data)?;
			created_buffer_list.push(outline_index_buffer);
			buffer_list.push(outline_index_buffer);
			mesh.outline_buffer = Some(outline_buffer);
			mesh.outline_index_buffer = Some(outline_index_buffer);
			ToonRenderer::attach_outline_attributes(gl, &mesh);
			ToonRenderer::attach_instance_attributes(gl, instance_buffer);
			mesh.outline_vertex_array = Some(outline_vertex_array);
			mesh.outline_index_count = arrays.outline_index_data.len() as i32;
		}
		crate::core::glstatecache::bind_vertex_array(gl, None);
		mesh.buffer_list = buffer_list;

		// 모프 타깃. (몸과 바깥선 껍데기마다 실수 텍스처 하나)
		ToonRenderer::attach_morph_targets(gl, &mut mesh, arrays);
		Some(mesh)
	}

	//==============================================================================
	/// 모형에 모프 타깃 붙이기. (create_mesh 가 부른다, 배열에 모프 타깃이 없으면 하지 않는다)
	/// - 몸은 arrays.morph_targets 와 morph_vertex_range, 껍데기는 outline_morph_targets 와 outline_morph_vertex_range 를 올린다. (MeshBuilder::read_arrays 의 꼴)
	/// - 타깃이 TOON_MAXIMUM_MORPH_TARGETS 보다 많으면 앞의 것만 올리고 한 번 알린다. (모형은 그대로 그린다)
	//==============================================================================
	fn attach_morph_targets(gl: &crate::GlContext, mesh: &mut ToonMesh, arrays: &ToonMeshArrays) {
		let morph_targets = &arrays.morph_targets;
		if morph_targets.is_empty() {
			return;
		}
		if morph_targets.len() > TOON_MAXIMUM_MORPH_TARGETS {
			eprintln!("ToonRenderer: 모프 타깃 {} 개 가운데 앞의 {} 개만 올립니다.", morph_targets.len(), TOON_MAXIMUM_MORPH_TARGETS);
		}
		let target_count = morph_targets.len().min(TOON_MAXIMUM_MORPH_TARGETS);
		mesh.morph_target_names = morph_targets[..target_count].iter().map(|morph_target| morph_target.name.clone()).collect();
		let mut morph_weights = vec![0.0f32; target_count];
		for (index, weight) in arrays.morph_weights.iter().take(target_count).enumerate() {
			morph_weights[index] = *weight;
		}
		mesh.morph_weights = morph_weights;
		mesh.morph = ToonRenderer::create_morph_texture(gl, morph_targets, arrays.morph_vertex_range, target_count);
		if mesh.outline_vertex_array.is_some() {
			mesh.outline_morph = ToonRenderer::create_morph_texture(gl, &arrays.outline_morph_targets, arrays.outline_morph_vertex_range, target_count);
		}
	}

	//==============================================================================
	/// 모프 타깃 텍스처 짓기. (SkinnedModel::build_morph_texel_data 의 꼴, RGBA32F, 가까운 텍셀, 범위 밖은 끝 텍셀)
	/// - 텍스처 높이(꼭짓점 범위 / 2048 을 올림한 행 수 x 2 x 타깃 수)가 기기의 MAX_TEXTURE_SIZE(WebGL2 최솟값 4096)를 넘으면 올리지 않고 한 번 알린다. (그 모형은 모프 없이 그린다)
	/// - 타깃이나 범위가 없거나 텍스처를 짓지 못하면 None.
	//==============================================================================
	fn create_morph_texture(gl: &crate::GlContext, morph_targets: &[MorphTarget], vertex_range: (usize, usize), target_count: usize) -> Option<ToonMorphTexture> {
		if morph_targets.is_empty() || vertex_range.1 == 0 {
			return None;
		}
		let vertex_count = vertex_range.1;
		let maximum_texture_size = unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) };
		let planned_height = vertex_count.div_ceil(vertex_count.clamp(1, 2048)) * 2 * target_count;
		if maximum_texture_size > 0 && planned_height > maximum_texture_size as usize {
			eprintln!("ToonRenderer: 모프 텍스처 높이 {} 가 이 기기의 MAX_TEXTURE_SIZE {} 를 넘어 모프 타깃을 올리지 않습니다. (꼭짓점 범위 {} 개, 타깃 {} 개)", planned_height, maximum_texture_size, vertex_count, target_count);
			return None;
		}
		let (texture_width, rows_per_target, texel_data) = SkinnedModel::build_morph_texel_data(&morph_targets[..target_count.min(morph_targets.len())], vertex_count);
		let texture_height = rows_per_target * 2 * target_count;
		unsafe {
			let texture = crate::core::glstatecache::create_texture(gl).ok()?;
			// create_texture 와 같이 제 유닛에 묶어 올리고 풀어 유닛 0 을 고른 채 둔다. (그리기 밖에서 불러도 엔진 2D 의 묶음을 건드리지 않는다)
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + MORPH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA32F as i32, texture_width as i32, texture_height as i32, 0, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(Some(float_slice_to_bytes(&texel_data))));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			Some(ToonMorphTexture { texture, texture_width, rows_per_target, first_vertex: vertex_range.0, vertex_count, target_count })
		}
	}

	//==============================================================================
	/// 몸의 꼭짓점, 뼈대, UV 어트리뷰트와 번호 버퍼를 지금 묶인 버텍스 어레이에 붙이기.
	//==============================================================================
	unsafe fn attach_body_attributes(gl: &crate::GlContext, mesh: &ToonMesh) {
		let stride = (VERTEX_FLOAT_COUNT * 4) as i32;
		crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(mesh.vertex_buffer));
		for (location, size, offset) in [(0u32, 3i32, 0i32), (1, 3, 12), (2, 3, 24), (3, 2, 36), (4, 4, 44)] {
			gl.enable_vertex_attrib_array(location);
			gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, offset);
		}
		if let Some(skin_buffer) = mesh.skin_buffer {
			ToonRenderer::attach_skin_attributes(gl, skin_buffer);
		}
		if let Some(uv_buffer) = mesh.uv_buffer {
			crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(uv_buffer));
			gl.enable_vertex_attrib_array(UV_LOCATION);
			gl.vertex_attrib_pointer_f32(UV_LOCATION, if mesh.has_second_uv { 4 } else { 2 }, glow::FLOAT, false, if mesh.has_second_uv { 16 } else { 8 }, 0);
		}
		crate::core::glstatecache::bind_buffer(gl, glow::ELEMENT_ARRAY_BUFFER, Some(mesh.body_index_buffer));
	}

	//==============================================================================
	/// 바깥선 껍데기의 바탕 자리와 미는 쪽(노멀 자리), 뼈대 어트리뷰트와 번호 버퍼를 지금 묶인 버텍스 어레이에 붙이기.
	//==============================================================================
	unsafe fn attach_outline_attributes(gl: &crate::GlContext, mesh: &ToonMesh) {
		crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, mesh.outline_buffer);
		gl.enable_vertex_attrib_array(0);
		gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 24, 0);
		gl.enable_vertex_attrib_array(1);
		gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 24, 12);
		if let Some(outline_skin_buffer) = mesh.outline_skin_buffer {
			ToonRenderer::attach_skin_attributes(gl, outline_skin_buffer);
		}
		crate::core::glstatecache::bind_buffer(gl, glow::ELEMENT_ARRAY_BUFFER, mesh.outline_index_buffer);
	}

	//==============================================================================
	/// 뼈대 번호와 무게의 버퍼를 지금 묶인 버텍스 어레이에 어트리뷰트로 붙이기.
	//==============================================================================
	unsafe fn attach_skin_attributes(gl: &crate::GlContext, skin_buffer: GlBuffer) {
		let stride = (SKIN_FLOAT_COUNT * 4) as i32;
		crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(skin_buffer));
		gl.enable_vertex_attrib_array(5);
		gl.vertex_attrib_pointer_f32(5, 4, glow::FLOAT, false, stride, 0);
		gl.enable_vertex_attrib_array(6);
		gl.vertex_attrib_pointer_f32(6, 4, glow::FLOAT, false, stride, 16);
	}

	//==============================================================================
	/// 인스턴스 버퍼를 지금 묶인 버텍스 어레이의 인스턴스 어트리뷰트로. (행렬 네 줄, 틴트, 인스턴스마다 하나씩)
	//==============================================================================
	unsafe fn attach_instance_attributes(gl: &crate::GlContext, instance_buffer: GlBuffer) {
		let stride = (TOON_INSTANCE_FLOAT_COUNT * 4) as i32;
		crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(instance_buffer));
		for column_index in 0..5u32 {
			let location = INSTANCE_MATRIX_LOCATION + column_index;
			gl.enable_vertex_attrib_array(location);
			gl.vertex_attrib_pointer_f32(location, 4, glow::FLOAT, false, stride, (column_index * 16) as i32);
			gl.vertex_attrib_divisor(location, 1);
		}
	}

	//==============================================================================
	/// 인스턴스 꼴의 버퍼를 지금 묶인 버텍스 어레이의 인스턴스 어트리뷰트로.
	//==============================================================================
	unsafe fn attach_layout_attributes(gl: &crate::GlContext, instance_layout: &ToonInstanceLayout, buffer: GlBuffer) {
		let stride = (instance_layout.get_float_count() * 4) as i32;
		crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(buffer));
		let attach = |location: u32, size: i32, float_offset: usize| {
			gl.enable_vertex_attrib_array(location);
			gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, (float_offset * 4) as i32);
			gl.vertex_attrib_divisor(location, 1);
		};
		for attribute in instance_layout.get_attributes() {
			if attribute.name == TOON_INSTANCE_MATRIX_NAME {
				for column_index in 0..4u32 {
					attach(INSTANCE_MATRIX_LOCATION + column_index, 4, attribute.offset + column_index as usize * 4);
				}
			}
			else if attribute.name == TOON_INSTANCE_TINT_NAME {
				attach(INSTANCE_TINT_LOCATION, 4, attribute.offset);
			}
			else if let Some(location) = attribute.location {
				attach(location, attribute.size as i32, attribute.offset);
			}
		}
	}

	//==============================================================================
	/// 모형과 인스턴스 버퍼를 함께 묶은 버텍스 어레이. (처음 그릴 때 짓고 인스턴스 버퍼에 담아 둔다, (몸, 바깥선))
	//==============================================================================
	fn read_instance_vertex_arrays(&self, gl: &crate::GlContext, mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		instance_buffer.read_vertex_arrays(gl, mesh)
	}

	//==============================================================================
	/// 모프 타깃의 차례 찾기. (이름이 같은 첫 타깃, 유니티 Mesh.GetBlendShapeIndex 와 같은 뜻, 원본은 없으면 -1)
	/// - 그리기 꼴의 morph_weights 는 타깃 차례의 수 배열이다. 이 차례 칸에 가중치를 넣는다. (주지 않으면 ToonMesh::get_morph_weights)
	///
	/// # 인자
	/// - `mesh`: create_mesh 의 결과.
	/// - `target_name`: 타깃 이름. (GLB 의 mesh.extras.targetNames, MeshBuilder::add_morph_targets 의 name)
	///
	/// # 돌려줌
	/// 타깃 차례. (없으면 None)
	///
	/// # 예제
	/// 코드로 지은 모프 타깃을 이름으로 찾아 반만 걸어 그리기
	/// ```rust,no_run
	/// use std::f64::consts::PI;
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, MorphTarget, ToonDrawOptions, ToonRenderer, Vector3};
	///
	/// fn draw_stretched(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	let sphere = create_sphere_geometry(0.5, 24, 16, PI);
	/// 	let first_vertex = builder.get_vertex_count();
	/// 	builder.add_triangles(&sphere.positions, &sphere.normals, &sphere.indices, &Matrix4::create_identity(), [0.95, 0.85, 0.75], 0.0, false, None, None);
	/// 	let mut position_deltas = vec![0.0; sphere.positions.len()];
	/// 	for point_index in (1..position_deltas.len()).step_by(3) {
	/// 		position_deltas[point_index] = sphere.positions[point_index] * 0.5;
	/// 	}
	/// 	builder.add_morph_targets(first_vertex, &[MorphTarget { name: String::from("stretch"), position_deltas, normal_deltas: None }], &Matrix4::create_identity(), None)?;
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut morph_weights = vec![0.0f32; mesh.get_morph_target_names().len()];
	/// 	morph_weights[renderer.get_morph_target_index(&mesh, "stretch").ok_or("no target")?] = 0.5;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { morph_weights: Some(&morph_weights), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	assert!(renderer.get_morph_target_index(&mesh, "missing").is_none());
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_morph_target_index(&self, mesh: &ToonMesh, target_name: &str) -> Option<usize> {
		mesh.morph_target_names.iter().position(|morph_target_name| morph_target_name == target_name)
	}

	//==============================================================================
	/// 모형 지우기.
	///
	/// # 인자
	/// - `gl`: 모형을 올린 GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	//==============================================================================
	pub fn delete_mesh(&self, gl: &crate::GlContext, mesh: ToonMesh) {
		unsafe {
			for morph in [mesh.morph, mesh.outline_morph].into_iter().flatten() {
				crate::core::glstatecache::delete_texture(gl, morph.texture);
			}
			crate::core::glstatecache::delete_vertex_array(gl, mesh.body_vertex_array);
			if let Some(outline_vertex_array) = mesh.outline_vertex_array {
				crate::core::glstatecache::delete_vertex_array(gl, outline_vertex_array);
			}
			crate::core::glstatecache::delete_buffer(gl, mesh.instance_buffer);
			for buffer in mesh.buffer_list {
				crate::core::glstatecache::delete_buffer(gl, buffer);
			}
		}
	}

	//==============================================================================
	/// 그리기 전의 상태 적어 두기.
	//==============================================================================
	fn save_state(&mut self, gl: &crate::GlContext) {
		unsafe {
			let mut viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			self.saved_state = Some(SavedState {
				is_blend_enabled: crate::core::glstatecache::is_enabled(gl, glow::BLEND),
				is_depth_test_enabled: crate::core::glstatecache::is_enabled(gl, glow::DEPTH_TEST),
				is_cull_face_enabled: crate::core::glstatecache::is_enabled(gl, glow::CULL_FACE),
				depth_mask: crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK),
				blend_source_rgb: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_RGB),
				blend_destination_rgb: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_RGB),
				blend_source_alpha: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_ALPHA),
				blend_destination_alpha: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_ALPHA),
				program: crate::graphics3d::read_program_binding(gl),
				vertex_array: crate::graphics3d::read_vertex_array_binding(gl),
				viewport,
				framebuffer: crate::graphics3d::read_framebuffer_binding(gl),
				active_texture: crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE),
				first_unit_texture: ToonRenderer::read_first_unit_texture(gl),
			});
		}
	}

	//==============================================================================
	/// 유닛 0 에 묶인 텍스처 읽기. (지금 고른 유닛은 그대로 둔다, 이미 유닛 0 이면 고르지 않는다)
	//==============================================================================
	fn read_first_unit_texture(gl: &crate::GlContext) -> Option<GlTexture> {
		unsafe {
			let active_texture = crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE);
			if active_texture == glow::TEXTURE0 as i32 {
				return crate::graphics3d::read_texture_binding(gl);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			let texture = crate::graphics3d::read_texture_binding(gl);
			crate::core::glstatecache::active_texture(gl, active_texture as u32);
			texture
		}
	}

	//==============================================================================
	/// 적어 둔 상태로 돌리기.
	//==============================================================================
	fn restore_state(&mut self, gl: &crate::GlContext, is_framebuffer_restored: bool) {
		self.forget_all_uniform_values();
		unsafe {
			crate::core::glstatecache::cull_face(gl, glow::BACK);
			crate::core::glstatecache::front_face(gl, glow::CCW);
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
			let saved_state = match self.saved_state.take() {
				Some(saved_state) => {
					saved_state
				}
				None => {
					return;
				}
			};
			if is_framebuffer_restored {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
				crate::core::glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			}
			crate::core::glstatecache::bind_vertex_array(gl, saved_state.vertex_array);
			crate::core::glstatecache::use_program(gl, saved_state.program);
			crate::core::glstatecache::depth_mask(gl, saved_state.depth_mask);
			crate::core::glstatecache::blend_func_separate(gl, saved_state.blend_source_rgb as u32, saved_state.blend_destination_rgb as u32, saved_state.blend_source_alpha as u32, saved_state.blend_destination_alpha as u32);
			for (capability, is_enabled) in [(glow::BLEND, saved_state.is_blend_enabled), (glow::DEPTH_TEST, saved_state.is_depth_test_enabled), (glow::CULL_FACE, saved_state.is_cull_face_enabled)] {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
				else {
					crate::core::glstatecache::disable(gl, capability);
				}
			}
			// 유닛 0 의 묶음과 고른 유닛. (상태 캐시가 이미 그렇다고 기억하면 건너뛴다)
			if !crate::core::glstatecache::is_texture_bound(gl, glow::TEXTURE0, glow::TEXTURE_2D, saved_state.first_unit_texture) {
				ToonRenderer::apply_active_texture(gl, glow::TEXTURE0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, saved_state.first_unit_texture);
			}
			ToonRenderer::apply_active_texture(gl, saved_state.active_texture as u32);
		}
	}

	//==============================================================================
	/// 단계 콜백을 부르기 전에 유닛 0 을 고르기. (원본 pauseTrustedOptions(true) 의 activeTexture, 그리기가 고른 유닛을 0 으로 되돌리지 않으므로 콜백에는 지금까지처럼 유닛 0 을 고른 채 넘긴다)
	//==============================================================================
	pub(crate) fn select_first_unit(&self, gl: &crate::GlContext) {
		ToonRenderer::apply_active_texture(gl, glow::TEXTURE0);
	}

	//==============================================================================
	/// 프레임의 그리기 상태 걸기. (섞기 끔, 깊이 시험 LEQUAL 과 쓰기, 뒷면 가리기, 앞면 CCW, ToonDrawQueue 가 단계 콜백 뒤에 다시 건다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn apply_frame_state(&self, gl: &crate::GlContext) {
		// 단계 콜백, 화면 공간 바깥선처럼 렌더러 밖의 코드가 유니폼을 바꿨을 수 있다.
		self.forget_all_uniform_values();
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::depth_mask(gl, true);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
			crate::core::glstatecache::front_face(gl, glow::CCW);
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
		}
	}

	//==============================================================================
	/// 프레임 시작. (보기와 투영과 절두체를 정하고, 앞의 상태를 적어 둔 뒤 깊이 시험과 면 가리기를 켠다, 깊이를 비우는 것은 부르는 쪽이 정한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_matrix`: 보기와 투영 행렬. (투영 x 보기)
	//==============================================================================
	pub fn begin_frame(&mut self, gl: &crate::GlContext, view_projection_matrix: &Matrix4) {
		self.begin_frame_with_render_origin(gl, view_projection_matrix, None);
	}

	//==============================================================================
	/// 렌더 원점을 주어 프레임 시작. (begin_frame 과 같고, 원점을 주면 그 원점을 뺀 값으로 그리는 패스다, 원본 beginFrame 의 둘째 인자)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_matrix`: 보기와 투영 행렬. (투영 x 보기, render_origin 을 주면 월드 자리에서 그것을 뺀 점을 받는 행렬)
	/// - `render_origin`: 렌더 원점. (f64, None 이면 월드 원점이고 카메라 상대가 아니다)
	//==============================================================================
	pub fn begin_frame_with_render_origin(&mut self, gl: &crate::GlContext, view_projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		self.texture_quality_tracker.apply_if_changed(gl);
		self.follow_quality_settings();
		self.refresh_shadow_inputs();
		self.apply_render_origin(render_origin);
		self.view_projection_matrix = *view_projection_matrix;
		self.frustum_planes = extract_frustum_planes(view_projection_matrix);
		let frame_camera = read_frame_camera(view_projection_matrix);
		self.camera_position = frame_camera.position;
		self.camera_forward = frame_camera.forward;
		self.is_frame_mirrored = frame_camera.is_mirrored;
		self.view_rotation = read_view_rotation(view_projection_matrix, frame_camera.forward).map(|value| value as f32);
		self.camera_roll = read_camera_roll(&self.view_rotation, frame_camera.is_mirrored);
		self.frame_statistics = ToonFrameStatistics::default();
		self.is_shadow_pass = false;
		self.frame_serial += 1;
		self.frame_number += 1;
		self.save_state(gl);
		self.apply_screen_rect(gl);
		// 모서리 어둠 텍스처의 화면 원점. (이번 프레임 뷰포트의 왼쪽 아래)
		if let Some(ambient_occlusion_input) = self.ambient_occlusion_input.as_mut() {
			let mut viewport = [0i32; 4];
			unsafe {
				crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			}
			ambient_occlusion_input.origin = [viewport[0] as f64, viewport[1] as f64];
		}
		self.apply_frame_state(gl);
	}

	//==============================================================================
	/// 프레임 끝. (적어 둔 상태로 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_frame(&mut self, gl: &crate::GlContext) {
		self.release_screen_rect(gl);
		self.restore_state(gl, false);
	}

	//==============================================================================
	/// 카메라로 프레임 시작. (Camera3D 의 보기와 투영으로 begin_frame)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `camera`: Camera3D. (보기와 투영을 읽는다)
	//==============================================================================
	pub fn begin_frame_with_camera(&mut self, gl: &crate::GlContext, camera: &Camera3D) {
		if self.is_camera_relative_rendering {
			let eye_position = camera.get_eye_position();
			let relative_view_projection_matrix = camera.get_relative_view_projection_matrix();
			self.begin_frame_with_render_origin(gl, &relative_view_projection_matrix, Some([eye_position.x, eye_position.y, eye_position.z]));
			return;
		}
		let view_projection_matrix = camera.get_view_projection_matrix();
		self.begin_frame(gl, &view_projection_matrix);
	}

	//==============================================================================
	/// 보기와 투영 행렬로 프레임 시작. (Camera3D 없이, 투영 x 보기로 begin_frame)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 보기 행렬.
	/// - `projection_matrix`: 투영 행렬.
	//==============================================================================
	pub fn begin_frame_with_matrices(&mut self, gl: &crate::GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
		if self.is_camera_relative_rendering {
			let (relative_view_matrix, render_origin) = read_relative_view(view_matrix);
			let mut relative_view_projection_matrix = *projection_matrix;
			relative_view_projection_matrix.multiply(&relative_view_matrix);
			self.begin_frame_with_render_origin(gl, &relative_view_projection_matrix, Some(render_origin));
			return;
		}
		let mut view_projection_matrix = *projection_matrix;
		view_projection_matrix.multiply(view_matrix);
		self.begin_frame(gl, &view_projection_matrix);
	}

	//==============================================================================
	/// 카메라 상대 렌더링 켜고 끄기. (다음 begin_frame_with_camera, begin_frame_with_matrices, 그림자 패스부터, 기본 끔, 머리말)
	///
	/// # 인자
	/// - `is_enabled`: 켤지.
	///
	/// # 예제
	/// 원점에서 백만 떨어진 곳의 모형을 카메라 상대로 그리기
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_far_box(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#c08060", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 100.0);
	/// 	camera.look_at(Vector3::create(1000000.0, 2.0, 1000004.0), Vector3::create(1000000.0, 0.0, 1000000.0), Vector3::up());
	/// 	renderer.set_camera_relative_rendering(true);
	/// 	renderer.begin_frame_with_camera(gl, &camera);
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.25, 0.5, 0.0), ToonDrawOptions { world_offset: Some([1000000.0, 0.0, 1000000.0]), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	println!("{:?}", renderer.get_render_origin());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_camera_relative_rendering(&mut self, is_enabled: bool) {
		self.is_camera_relative_rendering = is_enabled;
	}

	//==============================================================================
	/// 카메라 상대 렌더링을 켰는지.
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_camera_relative_rendering(&self) -> bool {
		self.is_camera_relative_rendering
	}

	//==============================================================================
	/// 지금 패스의 렌더 원점 반환. (GPU 에 올리는 월드 자리에서 뺀 자리, 카메라 상대가 아닌 패스면 [0, 0, 0])
	///
	/// # 돌려줌
	/// [x, y, z]. (f64)
	//==============================================================================
	pub fn get_render_origin(&self) -> [f64; 3] {
		self.render_origin
	}

	//==============================================================================
	/// 패스의 렌더 원점 정하기. (None 이면 월드 원점이고 카메라 상대가 아니다)
	//==============================================================================
	fn apply_render_origin(&mut self, render_origin: Option<[f64; 3]>) {
		self.is_relative_pass = render_origin.is_some();
		self.render_origin = render_origin.unwrap_or([0.0; 3]);
	}

	//==============================================================================
	/// 그리기의 모형 행렬 읽기. (카메라 상대 패스면 렌더 원점을 빼고, world_offset 이 있으면 더한다, 원본 readShiftedModelElements)
	/// - 둘 다 없으면 받은 행렬 그대로다. (예전과 같은 길) 빼기와 더하기는 f64 로 먼저 셈해 f32 행렬 칸에 한 번만 줄인다.
	///
	/// # 인자
	/// - `model_matrix`: 모형 행렬.
	/// - `world_offset`: 그리기의 월드 옮김.
	///
	/// # 돌려줌
	/// 그릴 모형 행렬.
	//==============================================================================
	pub(crate) fn read_shifted_model_matrix(&self, model_matrix: &Matrix4, world_offset: Option<[f64; 3]>) -> Matrix4 {
		if !self.is_relative_pass && world_offset.is_none() {
			return *model_matrix;
		}
		let offset = world_offset.unwrap_or([0.0; 3]);
		let render_origin = self.render_origin;
		create_shifted_matrix(model_matrix, [offset[0] - render_origin[0], offset[1] - render_origin[1], offset[2] - render_origin[2]])
	}

	//==============================================================================
	/// 그리기 하나가 절두체 안에 드는지. (is_visible 과 같은데 렌더 원점과 꼴의 world_offset 으로 옮긴 행렬로 본다, 그리기 줄이 거를 때, 원본 isDrawVisible)
	//==============================================================================
	pub(crate) fn is_draw_visible(&self, mesh: &ToonMesh, model_matrix: &Matrix4, options: &ToonDrawOptions) -> bool {
		let shifted_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
		self.is_visible(mesh, &shifted_matrix)
	}

	//==============================================================================
	/// 이번 프레임의 카메라 반환. (보기와 투영에서 읽은 것)
	///
	/// # 돌려줌
	/// 이번 프레임의 카메라. (position [x, y, z, w(1 원근, 0 직교)], forward, is_mirrored)
	//==============================================================================
	pub fn get_frame_camera(&self) -> ToonFrameCamera {
		ToonFrameCamera { position: self.camera_position, forward: self.camera_forward, is_mirrored: self.is_frame_mirrored }
	}

	//==============================================================================
	/// 그릴 화면 사각형 설정. (뷰포트 픽셀, 왼쪽 위 원점, 다음 begin_frame 부터)
	///
	/// # 인자
	/// - `x`: 왼쪽 끝. (뷰포트 픽셀)
	/// - `y`: 위쪽 끝. (뷰포트 픽셀, 위가 0)
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	//==============================================================================
	pub fn set_screen_rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
		self.screen_rect = Some(Rect::create(x, y, width.max(0.0), height.max(0.0)));
	}

	//==============================================================================
	/// 그릴 화면 사각형 풀기. (뷰포트 전체에 그림)
	//==============================================================================
	pub fn clear_screen_rect(&mut self) {
		self.screen_rect = None;
	}

	//==============================================================================
	/// 그릴 화면 사각형 반환. (없으면 None)
	///
	/// # 돌려줌
	/// 그릴 화면 사각형. (없으면 None)
	//==============================================================================
	pub fn get_screen_rect(&self) -> Option<Rect> {
		self.screen_rect
	}

	//==============================================================================
	/// 화면 사각형 걸기. (begin_frame 이 상태를 적은 뒤, 클립 x, y 에 사각형의 비를 곱하고 자리를 더한 뒤 가위를 켠다)
	//==============================================================================
	fn apply_screen_rect(&mut self, gl: &crate::GlContext) {
		let (screen_rect, viewport) = match (self.screen_rect, self.saved_state.as_ref()) {
			(Some(screen_rect), Some(saved_state)) => {
				(screen_rect, saved_state.viewport)
			}
			_ => {
				return;
			}
		};
		let viewport_width = viewport[2].max(1) as f64;
		let viewport_height = viewport[3].max(1) as f64;
		let scale_x = screen_rect.size.x / viewport_width;
		let scale_y = screen_rect.size.y / viewport_height;
		let offset_x = (screen_rect.position.x * 2.0 + screen_rect.size.x) / viewport_width - 1.0;
		let offset_y = 1.0 - (screen_rect.position.y * 2.0 + screen_rect.size.y) / viewport_height;
		let elements = &mut self.view_projection_matrix.elements;
		for column_index in 0..4 {
			let clip_w = elements[column_index * 4 + 3] as f64;
			elements[column_index * 4] = (elements[column_index * 4] as f64 * scale_x + clip_w * offset_x) as f32;
			elements[column_index * 4 + 1] = (elements[column_index * 4 + 1] as f64 * scale_y + clip_w * offset_y) as f32;
		}
		let scissor_left = screen_rect.position.x.floor() as i32;
		let scissor_bottom = (viewport_height - screen_rect.position.y - screen_rect.size.y).floor() as i32;
		let scissor_right = (screen_rect.position.x + screen_rect.size.x).ceil() as i32;
		let scissor_top = (viewport_height - screen_rect.position.y).ceil() as i32;
		unsafe {
			crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::scissor(gl, viewport[0] + scissor_left, viewport[1] + scissor_bottom, scissor_right - scissor_left, scissor_top - scissor_bottom);
		}
		self.is_scissor_applied = true;
	}

	//==============================================================================
	/// 화면 사각형의 가위 풀기. (apply_screen_rect 가 켰을 때만)
	//==============================================================================
	fn release_screen_rect(&mut self, gl: &crate::GlContext) {
		if !self.is_scissor_applied {
			return;
		}
		unsafe {
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
		}
		self.is_scissor_applied = false;
	}

	//==============================================================================
	/// 그림자 깊이 패스 시작. (ShadowMap 의 프레임버퍼에 빛의 보기와 투영으로, 앞의 프레임버퍼와 뷰포트는 end_shadow_pass 가 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_map`: ShadowMap. (깊이를 그릴 곳, update_light_matrix 로 빛 행렬을 정해 둔다)
	//==============================================================================
	pub fn begin_shadow_pass(&mut self, gl: &crate::GlContext, shadow_map: &ShadowMap) {
		self.forget_all_uniform_values();
		self.save_state(gl);
		if self.is_camera_relative_rendering {
			let focus_position = shadow_map.get_focus_position();
			self.view_projection_matrix = shadow_map.get_relative_light_view_projection_matrix(focus_position);
			self.apply_render_origin(Some(focus_position));
		}
		else {
			self.view_projection_matrix = *shadow_map.get_light_view_projection_matrix();
			self.apply_render_origin(None);
		}
		self.frustum_planes = extract_frustum_planes(&self.view_projection_matrix);
		self.is_shadow_pass = true;
		self.is_frame_mirrored = false;
		self.frame_serial += 1;
		shadow_map.begin_render(gl);
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
		}
	}

	//==============================================================================
	/// 그림자 아틀라스 깊이 패스 시작. (아틀라스를 묶어 비우고 앞의 상태를 적어 둔다, 칸마다 set_shadow_atlas_tile 뒤에 draw_mesh 가 깊이만 그린다, 끝은 end_shadow_pass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_atlas`: ShadowAtlas.
	//==============================================================================
	pub fn begin_shadow_atlas_pass(&mut self, gl: &crate::GlContext, shadow_atlas: &ShadowAtlas) {
		self.forget_all_uniform_values();
		self.save_state(gl);
		self.is_shadow_pass = true;
		self.is_frame_mirrored = false;
		self.frame_serial += 1;
		shadow_atlas.begin_render(gl);
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
		}
	}

	//==============================================================================
	/// 그림자 아틀라스의 칸 고르기. (그 칸의 보기와 투영과 절두체, 뷰포트를 건다, begin_shadow_atlas_pass 와 end_shadow_pass 사이)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_atlas`: ShadowAtlas.
	/// - `tile_index`: 칸 번호.
	//==============================================================================
	pub fn set_shadow_atlas_tile(&mut self, gl: &crate::GlContext, shadow_atlas: &ShadowAtlas, tile_index: usize) {
		let tile = shadow_atlas.get_tile(tile_index);
		if self.is_camera_relative_rendering {
			self.view_projection_matrix = tile.relative_view_projection_matrix;
			self.apply_render_origin(Some(tile.position));
		}
		else {
			self.view_projection_matrix = tile.view_projection_matrix;
			self.apply_render_origin(None);
		}
		self.frustum_planes = extract_frustum_planes(&self.view_projection_matrix);
		self.frame_serial += 1;
		shadow_atlas.begin_tile(gl, tile_index);
	}

	//==============================================================================
	/// 그림자 깊이 패스 끝. (프레임버퍼와 뷰포트와 상태를 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_shadow_pass(&mut self, gl: &crate::GlContext) {
		self.is_shadow_pass = false;
		self.frame_serial += 1;
		self.restore_state(gl, true);
	}

	//==============================================================================
	/// 경계 구가 절두체 안에 드는지. (모형 행렬로 옮긴 가운데, 가장 큰 크기를 곱한 반지름)
	///
	/// # 인자
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	///
	/// # 돌려줌
	/// 절두체 안에 들면 true.
	//==============================================================================
	pub fn is_visible(&self, mesh: &ToonMesh, model_matrix: &Matrix4) -> bool {
		let center = mesh.bounding_center;
		let transformed_center = model_matrix.transform_point(center[0], center[1], center[2]);
		let radius = mesh.bounding_radius * read_maximum_scale(model_matrix);
		self.frustum_planes.iter().all(|plane| plane[0] * transformed_center.x + plane[1] * transformed_center.y + plane[2] * transformed_center.z + plane[3] >= -radius)
	}

	//==============================================================================
	/// 모형 하나 그리기. (그림자 패스면 깊이만, 화면 밖이면 건너뛴다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	/// - `options`: 그리기 꼴. (ToonDrawOptions, 머리말)
	///
	/// # 예제
	/// 노멀 맵과 상자 투영 (UV 있는 구에 노멀 맵, UV 없는 팔면체에 상자 투영 무늬)
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_normal_mapped(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut sphere_builder = MeshBuilder::new();
	/// 	sphere_builder.add_part(&create_sphere_geometry(0.6, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut rock_builder = MeshBuilder::new();
	/// 	rock_builder.add_part(&create_octahedron_geometry(0.7), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &rock_builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut normal_data = vec![0u8; 4 * 4 * 4];
	/// 	for index in 0..16 {
	/// 		let texel: [u8; 4] = if (index / 4) % 2 == 0 { [128, 204, 230, 255] } else { [128, 52, 230, 255] };
	/// 		normal_data[index * 4..index * 4 + 4].copy_from_slice(&texel);
	/// 	}
	/// 	let normal_texture = renderer.create_texture(gl, 4, 4, &normal_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	let checker_texture = renderer.create_texture(gl, 2, 2, &[240, 240, 240, 255, 40, 40, 40, 255, 40, 40, 40, 255, 240, 240, 240, 255], ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &sphere_mesh, &Matrix4::create_translation(-0.8, 0.0, 0.0), ToonDrawOptions { normal_texture: Some(normal_texture), normal_scale: 1.5, uv_transform: [0.0, 0.0, 6.0, 6.0], ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &rock_mesh, &Matrix4::create_translation(0.8, 0.0, 0.0), ToonDrawOptions { base_color_texture: Some(checker_texture), box_projection_scale: 2.0, normal_texture: Some(normal_texture), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, normal_texture);
	/// 	renderer.delete_texture(gl, checker_texture);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 밝기 바닥과 마스크 텍스처 (왼쪽은 그늘을 바닥까지만 어둡게, 오른쪽은 마스크 한 줄이 하이라이트와 림을 끔)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_masked(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.6, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#d0a080", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	renderer.set_specular(0.6, 64.0, 0.0, [1.0, 1.0, 1.0]);
	/// 	renderer.set_rim_light([0.5, 0.55, 0.7], 3.0, 0.2, 1.0);
	/// 	let mask_data = [255, 255, 255, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0];
	/// 	let mask_texture = renderer.create_texture(gl, 2, 2, &mask_data, ToonTextureOptions { is_mipmapped: false, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-0.8, 0.0, 0.0), ToonDrawOptions { minimum_brightness: 0.5, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.8, 0.0, 0.0), ToonDrawOptions { mask_texture: Some(mask_texture), minimum_brightness: 0.3, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, mask_texture);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 이방성 하이라이트 (왼쪽부터, 얼굴 맵은 u 가 커질수록 문턱이 커지는 기울기)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonHairTangentAxis, ToonPartOptions, ToonRenderer, ToonShadeColorBlend, ToonTextureOptions, Vector3};
	///
	/// fn draw_stylized(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.45, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let shade_color_texture = renderer.create_texture(gl, 1, 1, &[200, 120, 150, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() })?;
	/// 	let mut face_shadow_data = vec![0u8; 16 * 4];
	/// 	for index in 0..16 {
	/// 		let threshold = (index as f64 / 15.0 * 255.0).round() as u8;
	/// 		face_shadow_data[index * 4..index * 4 + 4].copy_from_slice(&[threshold, threshold, threshold, 255]);
	/// 	}
	/// 	let face_shadow_texture = renderer.create_texture(gl, 16, 1, &face_shadow_data, ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	renderer.set_sun_direction([-0.8, -0.3, -0.5]);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-1.0, 0.0, 0.0), ToonDrawOptions { shade_color_texture: Some(shade_color_texture), shade_color_blend: ToonShadeColorBlend::Multiply, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { face_shadow_texture: Some(face_shadow_texture), face_forward: [0.0, 0.0, 1.0], face_right: [1.0, 0.0, 0.0], face_shadow_softness: 0.04, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(1.0, 0.0, 0.0), ToonDrawOptions { hair_highlight_strength: 0.7, hair_highlight_exponent: 60.0, hair_highlight_secondary_strength: 0.4, hair_tangent_axis: ToonHairTangentAxis::V, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, shade_color_texture);
	/// 	renderer.delete_texture(gl, face_shadow_texture);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn draw_mesh(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions) {
		let model_matrix = &self.read_shifted_model_matrix(model_matrix, options.world_offset);
		if options.is_culled && !self.is_visible(mesh, model_matrix) {
			self.frame_statistics.culled_object_count += 1;
			return;
		}
		self.frame_statistics.drawn_object_count += 1;
		self.draw_bounds = DrawBounds::Model;
		self.draw_with_count(gl, mesh, model_matrix, 0, options, None, DRAW_PART_ALL, None);
	}

	//==============================================================================
	/// 같은 모형 여럿을 한 번에 그리기. (GPU 인스턴싱, 화면 밖 인스턴스는 걸러 남은 것만 올린다)
	/// - 뼈대 모형은 모든 인스턴스가 같은 자세다. (options 의 joint_matrices)
	/// - 감기는 첫 인스턴스의 행렬로 가린다. (is_mirrored 를 주면 그것)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `instance_list`: 인스턴스마다의 모형 행렬, 틴트, 빛남. (틴트는 곱하는 sRGB 와 알파, 빛남은 더하는 sRGB 와 선형 배, 모형 행렬은 아핀으로 읽는다)
	/// - `options`: draw_mesh 와 같다. (모든 인스턴스에 같게 건다)
	///
	/// # 예제
	/// 인스턴스 하나만 빛남을 더해 밝히기
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonInstance, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_glowing_rock(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#909098", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut instance_list: Vec<ToonInstance> = (0..3).map(|index| ToonInstance { model_matrix: Matrix4::create_translation(index as f64 - 1.0, 0.0, 0.0), ..ToonInstance::default() }).collect();
	/// 	instance_list[1].emissive_color = Some([1.0, 0.85, 0.3]);
	/// 	instance_list[1].emissive_intensity = 0.35;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
	/// 	renderer.draw_mesh_instanced(gl, &rock_mesh, &instance_list, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn draw_mesh_instanced(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, instance_list: &[ToonInstance], options: ToonDrawOptions) {
		let mut instance_data = std::mem::take(&mut self.instance_data);
		instance_data.clear();
		let mut instance_count = 0;
		let mut first_matrix = Matrix4::create_identity();
		for instance in instance_list {
			let model_matrix = self.read_shifted_model_matrix(&instance.model_matrix, instance.world_offset.or(options.world_offset));
			if options.is_culled && !self.is_visible(mesh, &model_matrix) {
				self.frame_statistics.culled_object_count += 1;
				continue;
			}
			if instance_count == 0 {
				first_matrix = model_matrix;
			}
			let offset = instance_data.len();
			instance_data.extend_from_slice(&model_matrix.elements);
			let emissive_color = instance.emissive_color.unwrap_or([0.0, 0.0, 0.0]);
			instance_data[offset + 3] = emissive_color[0] as f32;
			instance_data[offset + 7] = emissive_color[1] as f32;
			instance_data[offset + 11] = emissive_color[2] as f32;
			instance_data[offset + 15] = if instance.emissive_color.is_some() { instance.emissive_intensity as f32 } else { 1.0 };
			instance_data.extend_from_slice(&instance.tint_color.map(|value| value as f32));
			instance_count += 1;
		}
		self.frame_statistics.drawn_object_count += instance_count;
		if instance_count > 0 {
			unsafe {
				crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(mesh.instance_buffer));
				gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, float_slice_to_bytes(&instance_data), glow::DYNAMIC_DRAW);
			}
			#[cfg(test)]
			count_instance_upload();
			// 물체별 빛 목록이 인스턴스마다의 행렬을 읽게 칸을 먼저 돌려놓는다.
			self.instance_data = instance_data;
			self.draw_bounds = DrawBounds::InstanceData;
			self.draw_with_count(gl, mesh, &first_matrix, instance_count as i32, options, None, DRAW_PART_ALL, None);
			return;
		}
		self.instance_data = instance_data;
	}

	//==============================================================================
	/// 영구 인스턴스 버퍼로 그리기. (버퍼 전체의 경계로 통째 거른다, instance_count 개, 꼴에 행렬이 없으면 정점 조각이 자리를 정하고 거르지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `instance_count`: 그릴 인스턴스 수. (버퍼에 든 수를 넘으면 자른다)
	/// - `options`: draw_mesh 와 같다. (material 의 정점 조각이 사용자 어트리뷰트를 읽는다, is_culled 가 false 면 거르지 않는다)
	//==============================================================================
	pub fn draw_mesh_instance_buffer(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer, instance_count: usize, options: ToonDrawOptions) {
		let count = instance_count.min(instance_buffer.get_instance_count());
		if count == 0 {
			return;
		}
		// 버퍼 전체의 월드 옮김. (카메라 상대 패스의 렌더 원점 빼기와 world_offset, 꼴에 행렬이 있으면 instanceOrigin 으로, 없으면 모형 행렬로)
		let has_shift = self.is_relative_pass || options.world_offset.is_some();
		let model_matrix = self.read_shifted_model_matrix(&Matrix4::create_identity(), options.world_offset);
		let shift = [model_matrix.elements[12] as f64, model_matrix.elements[13] as f64, model_matrix.elements[14] as f64];
		if options.is_culled {
			if let Some(mut sphere) = read_instance_buffer_sphere(mesh, instance_buffer) {
				if has_shift {
					sphere[0] += shift[0];
					sphere[1] += shift[1];
					sphere[2] += shift[2];
				}
				if !is_sphere_in_frustum(&self.frustum_planes, &sphere) {
					self.frame_statistics.culled_object_count += count as u32;
					return;
				}
			}
		}
		self.frame_statistics.drawn_object_count += count as u32;
		self.draw_bounds = DrawBounds::InstanceBuffer;
		self.instance_buffer_shift = if has_shift { Some(shift) } else { None };
		self.draw_with_count(gl, mesh, &model_matrix, count as i32, options, Some(instance_buffer), DRAW_PART_ALL, None);
		self.instance_buffer_shift = None;
	}

	//==============================================================================
	/// 모형 하나의 바깥선만 그리기. (거르지도 세지도 않는다, 껍데기가 없거나 has_outline 이 false 거나 그림자 패스면 그리지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	/// - `options`: draw_mesh 와 같다.
	//==============================================================================
	pub fn draw_mesh_outline(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions) {
		if mesh.outline_vertex_array.is_none() || !options.has_outline || self.is_shadow_pass {
			return;
		}
		let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
		self.draw_with_count(gl, mesh, &model_matrix, 0, options, None, DRAW_PART_OUTLINE, None);
	}

	//==============================================================================
	/// 프로그램의 프레임 값 올리기. (보기와 투영, 카메라, HDR, 그림자, 바깥선 거리, 점광 그림자, 모서리 어둠 원점을 프레임 블록 ToonFrame 하나로, 패스마다 한 번 고르고 묶였으면 건너뛴다)
	//==============================================================================
	fn upload_frame_uniforms(&self, gl: &crate::GlContext, _entry: &ToonProgramEntry) {
		// 패스(frame_serial)마다 값을 한 번 써서 같은 값의 칸을 찾거나 고리의 새 칸에 쓴다. (패스마다 다른 칸, GPU 가 읽는 장은 고치지 않는다, 카메라와 빛이 그대로면 올림이 없다, 버퍼를 값마다 짓지 않는다)
		let mut frame_ring = self.frame_ring.borrow_mut();
		if frame_ring.block_serial != self.frame_serial || frame_ring.block_page.is_none() {
			frame_ring.block_serial = self.frame_serial;
			let mut values = [0.0f32; FRAME_BLOCK_FLOAT_COUNT];
			values.copy_from_slice(&frame_ring.values);
			self.write_frame_block_values(&mut values);
			frame_ring.values = values;
			self.select_frame_slot(gl, &mut frame_ring);
		}
		let page_index = frame_ring.block_page.unwrap_or(0);
		let buffer = frame_ring.pages[page_index].buffer;
		let offset = frame_ring.block_offset;
		if frame_ring.bound_buffer != Some(buffer) || frame_ring.bound_offset != offset as i64 {
			unsafe {
				if FRAME_RING_SLOT_COUNT == 1 {
					gl.bind_buffer_base(glow::UNIFORM_BUFFER, FRAME_BLOCK_BINDING, Some(buffer));
				}
				else {
					gl.bind_buffer_range(glow::UNIFORM_BUFFER, FRAME_BLOCK_BINDING, Some(buffer), offset as i32, (FRAME_BLOCK_FLOAT_COUNT * 4) as i32);
				}
			}
			frame_ring.bound_buffer = Some(buffer);
			frame_ring.bound_offset = offset as i64;
		}
	}

	//==============================================================================
	/// 프레임 블록 칸 고르기. (값이 같은 칸이 있으면 그것, 없으면 이 프레임의 장 다음 칸에 buffer_sub_data, block_page 와 block_offset 에 둔다)
	//==============================================================================
	fn select_frame_slot(&self, gl: &crate::GlContext, frame_ring: &mut FrameRing) {
		let bits: Vec<u32> = frame_ring.values.iter().map(|value| value.to_bits()).collect();
		let hash = read_block_hash(&bits);
		let frame_number = self.frame_number;
		for page_index in 0..frame_ring.pages.len() {
			let page = &mut frame_ring.pages[page_index];
			for slot in 0..page.count {
				if page.hashes[slot] == hash && page.bits[slot * FRAME_BLOCK_FLOAT_COUNT..(slot + 1) * FRAME_BLOCK_FLOAT_COUNT] == bits[..] {
					page.use_frame = frame_number;
					let offset = slot * frame_ring.stride;
					frame_ring.block_page = Some(page_index);
					frame_ring.block_offset = offset;
					return;
				}
			}
		}
		let mut page_index = frame_ring.write_page;
		let is_write_page_usable = match page_index {
			Some(index) => frame_ring.pages[index].write_frame == frame_number && frame_ring.pages[index].count < FRAME_RING_SLOT_COUNT,
			None => false,
		};
		if !is_write_page_usable {
			// 이 프레임에 쓸 장: FRAME_RING_LATENCY 프레임 동안 쓰지 않은 장 가운데 가장 오래된 것을 비워 쓴다. (없으면 새로)
			let mut chosen: Option<usize> = None;
			for (candidate_index, candidate) in frame_ring.pages.iter().enumerate() {
				if frame_number - candidate.use_frame >= FRAME_RING_LATENCY && chosen.is_none_or(|chosen| candidate.use_frame < frame_ring.pages[chosen].use_frame) {
					chosen = Some(candidate_index);
				}
			}
			let index = match chosen {
				Some(index) => {
					index
				}
				None => {
					let buffer = unsafe { crate::core::glstatecache::create_buffer(gl) };
					let Ok(buffer) = buffer else {
						// 버퍼를 지을 수 없으면 앞의 값 그대로 둔다. (그릴 수는 있다)
						return;
					};
					unsafe {
						crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
						gl.buffer_data_size(glow::UNIFORM_BUFFER, (frame_ring.stride * (FRAME_RING_SLOT_COUNT - 1) + FRAME_BLOCK_FLOAT_COUNT * 4) as i32, glow::STATIC_DRAW);
						crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
					}
					frame_ring.pages.push(FramePage { buffer, bits: vec![0; FRAME_RING_SLOT_COUNT * FRAME_BLOCK_FLOAT_COUNT], hashes: vec![0; FRAME_RING_SLOT_COUNT], count: 0, use_frame: frame_number, write_frame: frame_number });
					frame_ring.pages.len() - 1
				}
			};
			let page = &mut frame_ring.pages[index];
			page.count = 0;
			page.write_frame = frame_number;
			frame_ring.write_page = Some(index);
			page_index = Some(index);
		}
		let index = page_index.unwrap_or(0);
		let stride = frame_ring.stride;
		let page = &mut frame_ring.pages[index];
		let slot = page.count;
		page.bits[slot * FRAME_BLOCK_FLOAT_COUNT..(slot + 1) * FRAME_BLOCK_FLOAT_COUNT].copy_from_slice(&bits);
		page.hashes[slot] = hash;
		page.count = slot + 1;
		page.use_frame = frame_number;
		let buffer = page.buffer;
		unsafe {
			crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
			gl.buffer_sub_data_u8_slice(glow::UNIFORM_BUFFER, (slot * stride) as i32, float_slice_to_bytes(&frame_ring.values));
			crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
		}
		frame_ring.block_page = Some(index);
		frame_ring.block_offset = slot * stride;
	}

	//==============================================================================
	/// 프레임 블록의 값 쓰기. (FRAME_BLOCK_CHUNK 의 std140 자리, 그림자나 점광 그림자가 없으면 그 행렬, 치우침과 아틀라스 칸은 앞의 값 그대로)
	//==============================================================================
	fn write_frame_block_values(&self, values: &mut [f32; FRAME_BLOCK_FLOAT_COUNT]) {
		values[0..16].copy_from_slice(&self.view_projection_matrix.elements);
		let shadow_input = self.read_active_shadow_input();
		let render_origin = self.render_origin;
		if let Some(shadow_input) = shadow_input {
			if self.is_relative_pass {
				let relative_light_matrix = create_relative_light_view_projection_matrix(&shadow_input.light_basis, render_origin);
				values[16..32].copy_from_slice(&relative_light_matrix.elements);
			}
			else {
				values[16..32].copy_from_slice(&shadow_input.light_view_projection_matrix.elements);
			}
		}
		let camera_position = self.camera_position;
		let camera_forward = self.camera_forward;
		values[32] = camera_position[0] as f32;
		values[33] = camera_position[1] as f32;
		values[34] = camera_position[2] as f32;
		values[35] = camera_position[3] as f32;
		values[36] = camera_forward[0] as f32;
		values[37] = camera_forward[1] as f32;
		values[38] = camera_forward[2] as f32;
		values[39] = if self.is_hdr_output { 1.0 } else { 0.0 };
		let view_rotation = self.view_rotation;
		for column in 0..3 {
			values[40 + column * 4] = view_rotation[column * 3];
			values[41 + column * 4] = view_rotation[column * 3 + 1];
			values[42 + column * 4] = view_rotation[column * 3 + 2];
		}
		let outline_distance_scale = self.outline_distance_scale;
		values[52] = outline_distance_scale[0] as f32;
		values[53] = outline_distance_scale[1] as f32;
		values[54] = outline_distance_scale[2] as f32;
		values[55] = if shadow_input.is_some() { 1.0 } else { 0.0 };
		values[56] = self.camera_roll.cos() as f32;
		values[57] = self.camera_roll.sin() as f32;
		values[58] = self.outline_fade_distance[0] as f32;
		values[59] = self.outline_fade_distance[1] as f32;
		if let Some(shadow_input) = shadow_input {
			values[60] = shadow_input.strength as f32;
			values[61] = (1.0 / shadow_input.resolution.max(1) as f64) as f32;
			// 해 그림자 치우침. (x 깊이, y 노멀 월드 거리, z 기울기 깊이, w 기울기 상한, read_shadow_bias, 반지름은 거르기를 따른다)
			let shadow_bias = shadow_input.bias;
			values[164] = shadow_bias[0] as f32;
			values[165] = shadow_bias[1] as f32;
			values[166] = shadow_bias[2] as f32;
			values[167] = shadow_bias[3] as f32;
		}
		// 해 그림자 거르기. (x 셈 번호, y 표본 수, z 깊이 1 의 반그림자 텍셀, w 반지름 상한 텍셀, read_shadow_filter_settings, 받을 그림자가 없으면 3x3 PCF 값)
		let shadow_filter_settings = shadow_input.map(|shadow_input| shadow_input.filter_settings).unwrap_or(DEFAULT_SHADOW_FILTER_SETTINGS);
		values[172] = shadow_filter_settings[0] as f32;
		values[173] = shadow_filter_settings[1] as f32;
		values[174] = shadow_filter_settings[2] as f32;
		values[175] = shadow_filter_settings[3] as f32;
		// 모서리 어둠 텍스처의 화면 원점. (이번 프레임 뷰포트의 왼쪽 아래, 걸지 않았으면 0)
		let ambient_occlusion_input = self.ambient_occlusion_input.as_ref();
		values[62] = ambient_occlusion_input.map(|input| input.origin[0] as f32).unwrap_or(0.0);
		values[63] = ambient_occlusion_input.map(|input| input.origin[1] as f32).unwrap_or(0.0);
		// 모서리 어둠이 직접 빛에 미치는 몫. (걸지 않았으면 0)
		values[168] = ambient_occlusion_input.map(|input| input.direct_lighting_strength as f32).unwrap_or(0.0);
		// 프레임 시각. (set_frame_time 의 초, 블록 끝의 std140 채움 자리라 블록 크기는 그대로)
		values[169] = self.frame_time as f32;
		// 점광 그림자. (칸 넷의 자리, 앞, 위, 첫 칸과 점광마다의 칸 번호, 없으면 0)
		values[68..164].fill(0.0);
		if let Some(local_shadow_input) = self.read_active_local_shadow_input() {
			values[64] = local_shadow_input.grid_size as f32;
			values[65] = local_shadow_input.tile_size as f32;
			values[66] = local_shadow_input.texel_size as f32;
			values[67] = local_shadow_input.strength as f32;
			for (slot, light) in local_shadow_input.light_list.iter().take(SHADOW_ATLAS_MAXIMUM_LIGHTS).enumerate() {
				if light.light_index < TOON_MAXIMUM_POINT_LIGHTS {
					values[132 + light.light_index * 4] = (slot + 1) as f32;
				}
				let offset = slot * 4;
				values[68 + offset] = (light.position[0] - render_origin[0]) as f32;
				values[69 + offset] = (light.position[1] - render_origin[1]) as f32;
				values[70 + offset] = (light.position[2] - render_origin[2]) as f32;
				values[71 + offset] = light.near as f32;
				values[84 + offset] = light.forward[0] as f32;
				values[85 + offset] = light.forward[1] as f32;
				values[86 + offset] = light.forward[2] as f32;
				values[87 + offset] = light.far as f32;
				values[100 + offset] = light.up[0] as f32;
				values[101 + offset] = light.up[1] as f32;
				values[102 + offset] = light.up[2] as f32;
				values[103 + offset] = light.tangent as f32;
				values[116 + offset] = light.first_tile as f32;
			}
		}
	}

	//==============================================================================
	/// 몸 프로그램의 빛 묶음 올리기. (같은 묶음, 같은 판이면 건너뛴다, 장면 빛과 툰 빛 반응을 꺼내 읽는다)
	//==============================================================================
	fn upload_light_uniforms(gl: &crate::GlContext, entry: &ToonProgramEntry, light_set: &ToonLightSet, render_origin: [f64; 3]) {
		if entry.light_set_id.get() == light_set.get_id() && entry.light_version.get() == light_set.get_version() && entry.light_origin.get() == render_origin {
			return;
		}
		entry.light_set_id.set(light_set.get_id());
		entry.light_version.set(light_set.get_version());
		entry.light_origin.set(render_origin);
		let program = &entry.program;
		let light_environment = light_set.get_light_environment();
		let light_response = light_set.get_light_response();
		let sun_direction = light_environment.get_sun_direction();
		let sun_color = light_environment.get_sun_color();
		let sky_color = light_environment.get_sky_color();
		let ground_color = light_environment.get_ground_color();
		let (fill_direction, fill_color) = light_environment.get_fill_light();
		let rim_light = light_response.get_rim_light();
		let specular = light_response.get_specular();
		let shade_ramp = light_response.get_shade_ramp();
		let mut shade_position_values = [0.0f32; TOON_MAXIMUM_BAND_STEPS];
		let mut shade_feather_values = [0.0f32; TOON_MAXIMUM_BAND_STEPS];
		let mut shade_color_values = [0.0f32; TOON_MAXIMUM_BAND_STEPS * 3];
		let shade_stop_count = shade_ramp.positions.len().min(TOON_MAXIMUM_BAND_STEPS);
		for stop_index in 0..shade_stop_count {
			shade_position_values[stop_index] = (shade_ramp.positions[stop_index]) as f32;
			shade_feather_values[stop_index] = (shade_ramp.feathers[stop_index]) as f32;
			shade_color_values[stop_index * 3..stop_index * 3 + 3].copy_from_slice(&shade_ramp.colors[stop_index].map(|value| value as f32));
		}
		let point_light_count = light_environment.get_point_light_count();
		let mut position_values = [0.0f32; TOON_MAXIMUM_POINT_LIGHTS * 4];
		let mut color_values = [0.0f32; TOON_MAXIMUM_POINT_LIGHTS * 3];
		let mut shape_values = [0.0f32; TOON_MAXIMUM_POINT_LIGHTS * 3];
		let mut spot_values = [0.0f32; TOON_MAXIMUM_POINT_LIGHTS * 4];
		let mut cone_values = [0.0f32; TOON_MAXIMUM_POINT_LIGHTS * 2];
		for (light_index, point_light) in light_environment.get_point_lights().iter().take(point_light_count).enumerate() {
			position_values[light_index * 4..light_index * 4 + 4].copy_from_slice(&[(point_light.position[0] - render_origin[0]) as f32, (point_light.position[1] - render_origin[1]) as f32, (point_light.position[2] - render_origin[2]) as f32, point_light.range as f32]);
			color_values[light_index * 3..light_index * 3 + 3].copy_from_slice(&[(point_light.color[0] * point_light.intensity) as f32, (point_light.color[1] * point_light.intensity) as f32, (point_light.color[2] * point_light.intensity) as f32]);
			shape_values[light_index * 3..light_index * 3 + 3].copy_from_slice(&[point_light.decay as f32, point_light.range_exponent as f32, point_light.wrap as f32]);
			if let Some(direction) = point_light.direction {
				let (cone_scale, cone_offset) = read_spot_cone(point_light.inner_cone_angle, point_light.outer_cone_angle);
				spot_values[light_index * 4..light_index * 4 + 4].copy_from_slice(&[(direction[0]) as f32, (direction[1]) as f32, (direction[2]) as f32, 1.0]);
				cone_values[light_index * 2..light_index * 2 + 2].copy_from_slice(&[cone_scale as f32, cone_offset as f32]);
			}
		}
		unsafe {
			gl.uniform_3_f64(program.get_uniform_location(gl, "sunDirection").as_ref(), sun_direction[0], sun_direction[1], sun_direction[2]);
			gl.uniform_3_f64(program.get_uniform_location(gl, "sunColor").as_ref(), sun_color[0], sun_color[1], sun_color[2]);
			gl.uniform_3_f64(program.get_uniform_location(gl, "skyColor").as_ref(), sky_color[0], sky_color[1], sky_color[2]);
			gl.uniform_3_f64(program.get_uniform_location(gl, "groundColor").as_ref(), ground_color[0], ground_color[1], ground_color[2]);
			gl.uniform_3_f64(program.get_uniform_location(gl, "fillDirection").as_ref(), fill_direction[0], fill_direction[1], fill_direction[2]);
			gl.uniform_3_f64(program.get_uniform_location(gl, "fillColor").as_ref(), fill_color[0], fill_color[1], fill_color[2]);
			gl.uniform_4_f64(program.get_uniform_location(gl, "rimLight").as_ref(), rim_light.color[0], rim_light.color[1], rim_light.color[2], rim_light.power);
			gl.uniform_2_f64(program.get_uniform_location(gl, "rimShape").as_ref(), rim_light.feather, rim_light.light_mask);
			let shade_rim_light = light_response.get_shade_rim_light();
			gl.uniform_4_f64(program.get_uniform_location(gl, "shadeRimLight").as_ref(), shade_rim_light.color[0], shade_rim_light.color[1], shade_rim_light.color[2], shade_rim_light.power);
			let light_color_usage = light_response.get_light_color_usage();
			let read_usage = |is_used: bool| if is_used { 1.0 } else { 0.0 };
			gl.uniform_4_f64(program.get_uniform_location(gl, "lightColorUsage").as_ref(), read_usage(light_color_usage.base), read_usage(light_color_usage.shade), read_usage(light_color_usage.highlight), read_usage(light_color_usage.rim));
			gl.uniform_3_f64(program.get_uniform_location(gl, "lightColorUsageExtra").as_ref(), read_usage(light_color_usage.shade_rim), read_usage(light_color_usage.matcap), read_usage(light_color_usage.angel_ring));
			gl.uniform_3_f64(program.get_uniform_location(gl, "specularLight").as_ref(), specular.strength, specular.exponent, specular.feather);
			gl.uniform_3_f64(program.get_uniform_location(gl, "specularColor").as_ref(), specular.color[0], specular.color[1], specular.color[2]);
			gl.uniform_1_f64(program.get_uniform_location(gl, "energyNormalized").as_ref(), if light_response.get_light_model().is_energy_normalized { 1.0 } else { 0.0 });
			gl.uniform_1_f64(program.get_uniform_location(gl, "lightIntensityLimit").as_ref(), if light_response.is_light_intensity_limited() { 1.0 } else { 0.0 });
			gl.uniform_1_i32(program.get_uniform_location(gl, "shadeStopCount").as_ref(), shade_stop_count as i32);
			gl.uniform_1_f32_slice(program.get_uniform_location(gl, "shadeStopPositions").as_ref(), &shade_position_values);
			gl.uniform_1_f32_slice(program.get_uniform_location(gl, "shadeStopFeathers").as_ref(), &shade_feather_values);
			gl.uniform_3_f32_slice(program.get_uniform_location(gl, "shadeStopColors").as_ref(), &shade_color_values);
			gl.uniform_1_f64(program.get_uniform_location(gl, "shadeHalfLambert").as_ref(), if shade_ramp.is_half_lambert { 1.0 } else { 0.0 });
			gl.uniform_1_f64(program.get_uniform_location(gl, "rampTextureEnabled").as_ref(), if light_response.get_ramp_texture().is_some() { 1.0 } else { 0.0 });
			gl.uniform_1_i32(program.get_uniform_location(gl, "pointLightCount").as_ref(), point_light_count as i32);
			gl.uniform_4_f32_slice(program.get_uniform_location(gl, "pointLightPositions").as_ref(), &position_values);
			gl.uniform_3_f32_slice(program.get_uniform_location(gl, "pointLightColors").as_ref(), &color_values);
			gl.uniform_3_f32_slice(program.get_uniform_location(gl, "pointLightShapes").as_ref(), &shape_values);
			gl.uniform_4_f32_slice(program.get_uniform_location(gl, "pointLightSpots").as_ref(), &spot_values);
			gl.uniform_2_f32_slice(program.get_uniform_location(gl, "pointLightCones").as_ref(), &cone_values);
		}
	}

	//==============================================================================
	/// 그리기마다의 공용 유니폼 올리기. (모형 행렬, 뼈대, 인스턴싱 0 아님, 1 인스턴스 행렬과 틴트, 2 인스턴스 틴트만)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn upload_draw_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, model_matrix: &Matrix4, is_skinned: bool, instanced_mode: f64, joint_matrices: Option<&[f32]>, instance_origin: Option<[f64; 3]>) {
		self.write_uniform_matrix4(gl, program, "modelMatrix", &model_matrix.elements);
		self.write_uniform_floats(gl, program, "instanced", 1, [instanced_mode, 0.0, 0.0, 0.0]);
		// 인스턴스 행렬 길의 옮김. (0 아닌 값을 쓴 적이 없으면 건드리지 않아 예전과 같은 GL 부름)
		if instanced_mode == 1.0 {
			if let Some(instance_origin) = instance_origin {
				self.write_uniform_floats(gl, program, "instanceOrigin", 3, [instance_origin[0], instance_origin[1], instance_origin[2], 0.0]);
				self.is_instance_origin_written.set(true);
			}
			else if self.is_instance_origin_written.get() {
				self.write_uniform_floats(gl, program, "instanceOrigin", 3, [0.0; 4]);
			}
		}
		self.write_uniform_floats(gl, program, "skinned", 1, [if is_skinned { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
		if let (true, Some(joint_matrices)) = (is_skinned, joint_matrices) {
			self.joint_block_buffer.upload(gl, joint_matrices);
		}
	}

	//==============================================================================
	/// 모프 유니폼 올리기와 텍스처 묶기. (모프 칸 프로그램을 쓴 뒤, morph 가 None 이면 타깃 수 0 으로 모프를 끈다)
	/// - 가중치는 vec4 배열로 올린다. (float 배열은 원소마다 한 칸이라 96 칸, 넷씩 묶으면 24 칸, 엔진 SkinnedModelRenderer 와 같다) 앞에 올린 값과 같으면 다시 올리지 않는다.
	//==============================================================================
	fn upload_morph_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, morph: Option<&ToonMorphTexture>, morph_weights: &[f32]) {
		// 샘플러는 모프를 끄는 그리기에도 모프 유닛을 가리킨다. (기본 유닛 0 에는 비교 깊이 텍스처가 묶여 있어 실수 샘플러가 가리키면 WebGL 이 그리기를 거부한다)
		self.write_uniform_1i(gl, program, "morphTexture", MORPH_TEXTURE_UNIT as i32);
		let target_count = morph.map_or(0, |morph| morph.target_count);
		self.write_uniform_1i(gl, program, "morphTargetCount", target_count as i32);
		let Some(morph) = morph else {
			return;
		};
		if target_count == 0 {
			return;
		}
		self.write_uniform_1i(gl, program, "morphRowsPerTarget", morph.rows_per_target as i32);
		self.write_uniform_1i(gl, program, "morphTextureWidth", morph.texture_width as i32);
		self.write_uniform_1i(gl, program, "morphFirstVertex", morph.first_vertex as i32);
		self.write_uniform_1i(gl, program, "morphVertexCount", morph.vertex_count as i32);
		let mut morph_weight_values = [0.0f32; MORPH_WEIGHT_VECTOR_COUNT * 4];
		for (index, value) in morph_weight_values.iter_mut().enumerate().take(target_count.min(morph_weights.len())) {
			*value = morph_weights[index];
		}
		self.with_uniform_slot(gl, program, "morphWeights[0]", |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == morph_weight_values.len() && slot.values.iter().zip(morph_weight_values.iter()).all(|(&value, &weight)| value == weight as f64) {
				return;
			}
			slot.values.clear();
			slot.values.extend(morph_weight_values.iter().map(|weight| *weight as f64));
			slot.serial = uniform_serial;
			unsafe {
				gl.uniform_4_f32_slice(Some(location), &morph_weight_values);
			}
		});
		ToonRenderer::bind_texture_2d(gl, MORPH_TEXTURE_UNIT, morph.texture);
	}

	//==============================================================================
	/// 텍스처 유닛에 묶기. (없으면 흰 텍스처)
	//==============================================================================
	fn bind_texture_unit(&self, gl: &crate::GlContext, unit: u32, texture: Option<GlTexture>) {
		ToonRenderer::bind_texture_2d(gl, unit, texture.unwrap_or(self.white_texture));
	}

	//==============================================================================
	/// 텍스처 유닛에 2D 텍스처 묶기. (원본 bindTexture2D, 상태 캐시가 이미 묶였다고 기억하면 건너뛰고, 유닛도 다를 때만 고른다)
	//==============================================================================
	fn bind_texture_2d(gl: &crate::GlContext, unit: u32, texture: GlTexture) {
		let texture_unit = glow::TEXTURE0 + unit;
		if crate::core::glstatecache::is_texture_bound(gl, texture_unit, glow::TEXTURE_2D, Some(texture)) {
			return;
		}
		unsafe {
			if !crate::core::glstatecache::is_active_texture(gl, texture_unit) {
				crate::core::glstatecache::active_texture(gl, texture_unit);
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		}
	}

	//==============================================================================
	/// 텍스처 유닛 고르기. (원본 applyActiveTexture, 상태 캐시가 이미 같은 유닛이라고 기억하면 건너뛴다)
	//==============================================================================
	fn apply_active_texture(gl: &crate::GlContext, texture_unit: u32) {
		if !crate::core::glstatecache::is_active_texture(gl, texture_unit) {
			unsafe {
				crate::core::glstatecache::active_texture(gl, texture_unit);
			}
		}
	}

	//==============================================================================
	/// 앞면 감김 방향 걸기. (원본 applyFrontFace, 상태 캐시가 같은 값이라고 기억하면 건너뛴다)
	//==============================================================================
	fn apply_front_face(gl: &crate::GlContext, mode: u32) {
		if !crate::core::glstatecache::is_front_face(gl, mode) {
			unsafe {
				crate::core::glstatecache::front_face(gl, mode);
			}
		}
	}

	//==============================================================================
	/// 가릴 면 걸기. (원본 applyCullFace, 상태 캐시가 같은 값이라고 기억하면 건너뛴다)
	//==============================================================================
	fn apply_cull_face(gl: &crate::GlContext, mode: u32) {
		if !crate::core::glstatecache::is_cull_face(gl, mode) {
			unsafe {
				crate::core::glstatecache::cull_face(gl, mode);
			}
		}
	}

	//==============================================================================
	/// 버텍스 어레이 묶기. (원본 applyVertexArray, 상태 캐시가 같은 것이라고 기억하면 건너뛴다)
	//==============================================================================
	fn apply_vertex_array(gl: &crate::GlContext, vertex_array: GlVertexArray) {
		if !crate::core::glstatecache::is_vertex_array_bound(gl, Some(vertex_array)) {
			unsafe {
				crate::core::glstatecache::bind_vertex_array(gl, Some(vertex_array));
			}
		}
	}

	//==============================================================================
	/// 유니폼 값 기억하며 올리기. (원본 readUniformSlot, 프로그램마다 이름별로 마지막에 올린 값을 기억해 같은 값이면 GL 에 다시 올리지 않는다)
	/// - 유니폼 값은 프로그램에 남으므로 프로그램이 같은 동안 같은 값은 다시 올릴 필요가 없다. (three.js 의 WebGLUniforms 캐시와 같은 꼴)
	/// - 렌더러 밖의 코드가 같은 유니폼을 바꿨을 수 있는 때는 기억을 잊는다:
	///   프레임과 그림자 판의 시작, apply_frame_state(단계 콜백과 화면 공간 바깥선 뒤), 상태 되돌리기, 그 프로그램의 on_before_draw 를 부른 뒤.
	/// - 값은 주어진 수 그대로 견준다. (0 과 -0 도 가른다, NaN 은 늘 다시 올린다) 셰이더에서 빠진 유니폼(위치 None)은 올리지 않는다.
	//==============================================================================
	fn with_uniform_slot<R>(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, callback: impl FnOnce(&mut ToonUniformSlot, u64) -> R) -> R {
		let mut uniform_slot_table = self.uniform_slot_table.borrow_mut();
		let slot_table = uniform_slot_table.entry(program.get_program()).or_default();
		if !slot_table.contains_key(uniform_name) {
			slot_table.insert(uniform_name.to_string(), ToonUniformSlot { location: program.get_uniform_location(gl, uniform_name), serial: 0, values: Vec::new() });
		}
		callback(slot_table.get_mut(uniform_name).unwrap(), self.uniform_serial.get())
	}

	//==============================================================================
	/// 모든 프로그램의 기억한 유니폼 값 잊기. (원본 forgetAllUniformValues, 다음 그리기가 모두 다시 올린다)
	//==============================================================================
	fn forget_all_uniform_values(&self) {
		self.uniform_serial.set(self.uniform_serial.get() + 1);
		self.frame_ring.borrow_mut().bound_buffer = None;
		self.material_blocks.borrow_mut().bound_serial = 0;
		self.outline_blocks.borrow_mut().bound_serial = 0;
	}

	//==============================================================================
	/// 한 프로그램의 기억한 유니폼 값 잊기. (원본 forgetUniformValues, on_before_draw 뒤)
	//==============================================================================
	fn forget_uniform_values(&self, program: &ShaderProgram) {
		if let Some(slot_table) = self.uniform_slot_table.borrow_mut().get_mut(&program.get_program()) {
			for slot in slot_table.values_mut() {
				slot.serial = 0;
			}
		}
	}

	//==============================================================================
	/// float 유니폼 하나 올리기. (원본 writeUniformFloats, uniform1f ~ uniform4f, 같은 값이면 건너뛴다)
	//==============================================================================
	fn write_uniform_floats(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, component_count: usize, values: [f64; 4]) {
		self.with_uniform_slot(gl, program, uniform_name, |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == 4 && (0..4).all(|index| is_same_number(slot.values[index], values[index])) {
				return;
			}
			slot.values.clear();
			slot.values.extend_from_slice(&values);
			slot.serial = uniform_serial;
			unsafe {
				match component_count {
					1 => gl.uniform_1_f64(Some(location), values[0]),
					2 => gl.uniform_2_f64(Some(location), values[0], values[1]),
					3 => gl.uniform_3_f64(Some(location), values[0], values[1], values[2]),
					_ => gl.uniform_4_f64(Some(location), values[0], values[1], values[2], values[3]),
				}
			}
		});
	}

	//==============================================================================
	/// int 유니폼 하나 올리기. (원본 writeUniform1i, 같은 값이면 건너뛴다)
	//==============================================================================
	fn write_uniform_1i(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, value: i32) {
		self.with_uniform_slot(gl, program, uniform_name, |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == 1 && slot.values[0] == value as f64 {
				return;
			}
			slot.values.clear();
			slot.values.push(value as f64);
			slot.serial = uniform_serial;
			unsafe {
				gl.uniform_1_i32(Some(location), value);
			}
		});
	}

	//==============================================================================
	/// mat4 유니폼이나 그 배열 올리기. (원본 writeUniformMatrix4, uniformMatrix4fv, 전치 없음, 같은 값이면 건너뛴다)
	//==============================================================================
	fn write_uniform_matrix4(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, elements: &[f32]) {
		self.with_uniform_slot(gl, program, uniform_name, |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == elements.len() && slot.values.iter().zip(elements).all(|(&value, &element)| is_same_number(value, element as f64)) {
				return;
			}
			slot.values.clear();
			slot.values.extend(elements.iter().map(|&element| element as f64));
			slot.serial = uniform_serial;
			unsafe {
				gl.uniform_matrix_4_f32_slice(Some(location), false, elements);
			}
		});
	}

	//==============================================================================
	/// 꼴의 재질 블록 읽기. (원본 readMaterialBlock, 값이 같은 꼴은 같은 블록이고 번호도 같다, 그리기 줄이 정렬과 자동 인스턴싱의 열쇠로 쓴다)
	///
	/// # 돌려줌
	/// 블록 번호. (지을 때마다 새로 주고 0 은 없음, 한도에서 내보낸 자리에 새 값이 와도 다른 번호)
	//==============================================================================
	pub(crate) fn read_material_block(&self, gl: &crate::GlContext, options: &ToonDrawOptions) -> u64 {
		let mut block_cache = self.material_blocks.borrow_mut();
		write_material_block_values(&mut block_cache.values, options);
		let block_index = self.read_uniform_block(gl, &mut block_cache);
		block_cache.blocks[block_index].serial
	}

	//==============================================================================
	/// 값이 같은 블록 찾기. (원본 readUniformBlock, 없으면 지어 올린다, MATERIAL_BLOCK_LIMIT 에 닿으면 오래 안 쓴 블록 하나를 내보내고 그 버퍼에 새 값을 쓴다)
	/// - 내보낼 블록은 시계 꼴(second chance)로 고른다. 지은 차례의 고리를 돌며 쓴 표시(bind_block)가 있으면 지우고 넘어가고, 없으면 그것을 내보낸다.
	///
	/// # 돌려줌
	/// block_cache.blocks 의 자리.
	//==============================================================================
	fn read_uniform_block(&self, gl: &crate::GlContext, block_cache: &mut BlockCache) -> usize {
		let value_count = block_cache.values.len();
		let mut bits_storage = [0u32; MATERIAL_BLOCK_FLOAT_COUNT];
		for (bit, value) in bits_storage[..value_count].iter_mut().zip(block_cache.values.iter()) {
			*bit = value.to_bits();
		}
		let bits = &bits_storage[..value_count];
		let hash = read_block_hash(bits);
		if let Some(index_list) = block_cache.table.get(&hash) {
			for &block_index in index_list {
				if block_cache.blocks[block_index].bits == bits {
					return block_index;
				}
			}
		}
		let serial = block_cache.next_serial;
		block_cache.next_serial += 1;
		let block_index;
		if block_cache.blocks.len() >= MATERIAL_BLOCK_LIMIT {
			let mut hand = block_cache.hand;
			loop {
				if block_cache.blocks[hand].is_used {
					block_cache.blocks[hand].is_used = false;
					hand = (hand + 1) % block_cache.blocks.len();
					continue;
				}
				break;
			}
			let victim_hash = block_cache.blocks[hand].hash;
			if let Some(index_list) = block_cache.table.get_mut(&victim_hash) {
				index_list.retain(|&index| index != hand);
				if index_list.is_empty() {
					block_cache.table.remove(&victim_hash);
				}
			}
			if block_cache.bound_serial == block_cache.blocks[hand].serial {
				block_cache.bound_serial = 0;
			}
			let buffer = block_cache.blocks[hand].buffer;
			#[cfg(test)]
			count_upload(1);
			unsafe {
				crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
				gl.buffer_sub_data_u8_slice(glow::UNIFORM_BUFFER, 0, float_slice_to_bytes(&block_cache.values));
				crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
			}
			block_cache.blocks[hand] = UniformBlock { buffer, bits: bits.to_vec(), hash, serial, is_used: true };
			block_cache.hand = (hand + 1) % block_cache.blocks.len();
			block_index = hand;
		}
		else {
			let buffer = match unsafe { crate::core::glstatecache::create_buffer(gl) } {
				Ok(buffer) => {
					buffer
				}
				Err(_) => {
					// 버퍼를 지을 수 없으면 마지막 블록을 그대로 쓴다. (그릴 수는 있다)
					return block_cache.blocks.len().saturating_sub(1);
				}
			};
			#[cfg(test)]
			count_upload(1);
			unsafe {
				crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
				gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, float_slice_to_bytes(&block_cache.values), glow::STATIC_DRAW);
				crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
			}
			block_cache.blocks.push(UniformBlock { buffer, bits: bits.to_vec(), hash, serial, is_used: true });
			block_index = block_cache.blocks.len() - 1;
		}
		block_cache.table.entry(hash).or_default().push(block_index);
		block_index
	}

	//==============================================================================
	/// 블록 묶기. (원본 bindBlock, 그 바인딩 자리에 이미 묶였으면 건너뛴다)
	//==============================================================================
	fn bind_block(&self, gl: &crate::GlContext, block_cache: &mut BlockCache, block_index: usize) {
		let block = &mut block_cache.blocks[block_index];
		block.is_used = true; // 내보낼 블록 고르기의 쓴 표시. (read_uniform_block)
		if block.serial != block_cache.bound_serial {
			#[cfg(test)]
			count_upload(2);
			unsafe {
				gl.bind_buffer_base(glow::UNIFORM_BUFFER, block_cache.binding, Some(block.buffer));
			}
			block_cache.bound_serial = block.serial;
		}
	}

	//==============================================================================
	/// 모형 하나의 몸만 그리기. (원본 drawMeshBody, 거르지 않고 그린 수만 센다, 그리기 줄이 화면 밖을 걸러낸 뒤 부른다)
	//==============================================================================
	pub(crate) fn draw_mesh_body(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions) {
		self.frame_statistics.drawn_object_count += 1;
		self.draw_bounds = DrawBounds::Model;
		let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
		self.draw_with_count(gl, mesh, &model_matrix, 0, options, None, DRAW_PART_BODY, None);
	}

	//==============================================================================
	/// 같은 모형과 꼴의 여럿을 인스턴스 그리기 한 번으로. (원본 drawMeshBatch, 그리기 줄의 자동 인스턴싱, 유니티 GPU 인스턴싱과 언리얼 auto-instancing 꼴, 거른 뒤 부른다)
	/// - 행렬을 묶음 자리의 인스턴스 버퍼에 담고 draw_elements_instanced 하나로 그린다. 틴트는 1, 빛남은 0 이라 그리기마다 그린 것과 화면이 같다. (행렬은 아핀)
	/// - 묶음 자리(slot_index)는 그리기 줄이 프레임마다 같은 차례로 준다. 자리의 값이 앞과 같으면 다시 올리지 않는다. (몸과 바깥선 껍데기가 같은 자리, 움직이지 않는 것은 올림 없음)
	/// - 감기는 첫 행렬로 가린다. (그리기 줄이 감기가 같은 것만 묶는다)
	///
	/// # 인자
	/// - `model_matrices`: 모형 행렬 목록. (모두 그린다)
	/// - `options`: 모두에 같은 그리기 꼴. (is_same_batch_state 로 견준 것)
	/// - `parts`: 그릴 것. (DRAW_PART_OUTLINE, DRAW_PART_BODY, DRAW_PART_ALL, 그림자 패스면 깊이)
	/// - `slot_index`: 묶음 자리 번호. (그림자 패스는 따로 센다)
	//==============================================================================
	pub(crate) fn draw_mesh_batch(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrices: &[Matrix4], options: ToonDrawOptions, parts: u32, slot_index: usize) {
		if model_matrices.is_empty() {
			return;
		}
		let count = model_matrices.len();
		let float_count = count * TOON_INSTANCE_FLOAT_COUNT;
		let mut instance_data = std::mem::take(&mut *self.batch_data.borrow_mut());
		instance_data.clear();
		for model_matrix in model_matrices {
			let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
			let offset = instance_data.len();
			instance_data.extend_from_slice(&model_matrix.elements);
			instance_data[offset + 3] = 0.0;
			instance_data[offset + 7] = 0.0;
			instance_data[offset + 11] = 0.0;
			instance_data[offset + 15] = 1.0;
			instance_data.extend_from_slice(&[1.0; 4]);
		}
		if parts & DRAW_PART_BODY != 0 {
			self.frame_statistics.drawn_object_count += count as u32;
		}
		let vertex_arrays = {
			let slot_list_cell = if self.is_shadow_pass { &self.shadow_batch_slots } else { &self.batch_slots };
			let mut slot_list = slot_list_cell.borrow_mut();
			while slot_list.len() <= slot_index {
				let Ok(buffer) = (unsafe { crate::core::glstatecache::create_buffer(gl) }) else {
					self.batch_data.replace(instance_data);
					return;
				};
				slot_list.push(BatchSlot { buffer, values: Vec::new(), count: 0, vertex_arrays: Vec::new() });
			}
			let slot = &mut slot_list[slot_index];
			// 같은 값이면 올리지 않는다. (비트로 견주지 않고 값으로, 원본 isSameNumber 와 같이 0 과 -0 은 같고 NaN 은 같은 것으로)
			let is_same = slot.count == count && slot.values.len() >= float_count && slot.values[..float_count].iter().zip(instance_data.iter()).all(|(value, other)| value == other || (value.is_nan() && other.is_nan()));
			if !is_same {
				slot.values.clear();
				slot.values.extend_from_slice(&instance_data);
				slot.count = count;
				#[cfg(test)]
				count_upload(0);
				unsafe {
					crate::core::glstatecache::bind_buffer(gl, glow::ARRAY_BUFFER, Some(slot.buffer));
					gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, float_slice_to_bytes(&instance_data), glow::DYNAMIC_DRAW);
				}
			}
			let found = slot.vertex_arrays.iter().find(|entry| entry.0 == mesh.mesh_id).map(|entry| (entry.1, entry.2));
			match found {
				Some(vertex_arrays) => {
					vertex_arrays
				}
				None => {
					if slot.vertex_arrays.len() >= BATCH_SLOT_MESH_LIMIT {
						for (_, body_vertex_array, outline_vertex_array) in slot.vertex_arrays.drain(..) {
							unsafe {
								crate::core::glstatecache::delete_vertex_array(gl, body_vertex_array);
								if let Some(outline_vertex_array) = outline_vertex_array {
									crate::core::glstatecache::delete_vertex_array(gl, outline_vertex_array);
								}
							}
						}
					}
					let buffer = slot.buffer;
					let Some(vertex_arrays) = ToonRenderer::create_batch_vertex_arrays(gl, mesh, buffer) else {
						self.batch_data.replace(instance_data);
						return;
					};
					slot.vertex_arrays.push((mesh.mesh_id, vertex_arrays.0, vertex_arrays.1));
					vertex_arrays
				}
			}
		};
		let first_matrix = self.read_shifted_model_matrix(&model_matrices[0], options.world_offset);
		self.batch_data.replace(instance_data);
		self.draw_bounds = DrawBounds::BatchData;
		self.draw_with_count(gl, mesh, &first_matrix, count as i32, options, None, parts, Some(vertex_arrays));
	}

	//==============================================================================
	/// 모형과 묶음 자리의 버퍼를 함께 묶은 버텍스 어레이 짓기. (원본 createBatchVertexArrays, 모형의 버텍스 어레이와 같은 꼴, 인스턴스 어트리뷰트만 자리의 버퍼에서)
	//==============================================================================
	fn create_batch_vertex_arrays(gl: &crate::GlContext, mesh: &ToonMesh, buffer: GlBuffer) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		unsafe {
			let body_vertex_array = crate::core::glstatecache::create_vertex_array(gl).ok()?;
			crate::core::glstatecache::bind_vertex_array(gl, Some(body_vertex_array));
			ToonRenderer::attach_body_attributes(gl, mesh);
			ToonRenderer::attach_instance_attributes(gl, buffer);
			let mut outline_vertex_array = None;
			if mesh.outline_vertex_array.is_some() {
				let vertex_array = match crate::core::glstatecache::create_vertex_array(gl) {
					Ok(vertex_array) => {
						vertex_array
					}
					Err(_) => {
						crate::core::glstatecache::bind_vertex_array(gl, None);
						crate::core::glstatecache::delete_vertex_array(gl, body_vertex_array);
						return None;
					}
				};
				crate::core::glstatecache::bind_vertex_array(gl, Some(vertex_array));
				ToonRenderer::attach_outline_attributes(gl, mesh);
				ToonRenderer::attach_instance_attributes(gl, buffer);
				outline_vertex_array = Some(vertex_array);
			}
			crate::core::glstatecache::bind_vertex_array(gl, None);
			Some((body_vertex_array, outline_vertex_array))
		}
	}

	//==============================================================================
	/// 묶음 자리 지우기. (버퍼와 버텍스 어레이)
	//==============================================================================
	fn delete_batch_slot(gl: &crate::GlContext, slot: BatchSlot) {
		unsafe {
			for (_, body_vertex_array, outline_vertex_array) in slot.vertex_arrays {
				crate::core::glstatecache::delete_vertex_array(gl, body_vertex_array);
				if let Some(outline_vertex_array) = outline_vertex_array {
					crate::core::glstatecache::delete_vertex_array(gl, outline_vertex_array);
				}
			}
			crate::core::glstatecache::delete_buffer(gl, slot.buffer);
		}
	}

	//==============================================================================
	/// 그리기 본체. (instance_count 가 0 이면 보통, 아니면 인스턴스로, instance_buffer 가 있으면 그 꼴로)
	//==============================================================================
	fn draw_with_count(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, options: ToonDrawOptions, instance_buffer: Option<&ToonInstanceBuffer>, parts: u32, batch_vertex_arrays: Option<(GlVertexArray, Option<GlVertexArray>)>) {
		let draw_bounds = self.draw_bounds;
		self.draw_bounds = DrawBounds::Unknown;
		let instance_layout = instance_buffer.map(|instance_buffer| &instance_buffer.layout);
		// 모프 가중치를 쓰는 그리기는 세 정점 셰이더에 모프를 넣은 칸으로 그린다. (아니면 모프를 넣기 전과 같은 칸)
		let morph_weights = read_active_morph_weights(mesh, options.morph_weights);
		let is_morphed = morph_weights.is_some();
		if !self.ensure_program_set(gl, options.material, instance_layout, is_morphed) {
			return;
		}
		if self.ambient_occlusion_input.is_some() && !self.is_shadow_pass {
			self.ensure_ambient_occlusion_program(gl, options.material, instance_layout, is_morphed);
		}
		// 그림자 패스의 알파 시험 그리기는 알파 시험 그림자 깊이 프로그램으로. (처음 쓸 때 짓는다)
		let is_alpha_tested_shadow = self.is_shadow_pass && options.alpha_cutoff > 0.0;
		if is_alpha_tested_shadow {
			self.ensure_depth_alpha_test(gl, options.material, instance_layout, is_morphed);
		}
		// 몸은 쓰는 기능 갈래만 남긴 프로그램으로. (비트는 그리기 꼴와 빛 묶음이 정한다)
		// 몸 조각 셰이더 샘플러 한도: 머티리얼 텍스처와 이 그리기가 켠 내장 샘플러를 더해 넘으면 그림자, 바깥선, 몸 모두 건너뛰고 한 번 알린다. (원본 readBodyProgramSet)
		let mut feature_mask = TOON_DRAW_FEATURE_ALL;
		let mut light_feature_mask = TOON_LIGHT_FEATURE_ALL;
		let mut is_ambient_occlusion_drawn = false;
		if options.is_body_drawn {
			// 그리기마다 건 빛 묶음의 장면 빛도 점광 수 한도를 따르게. (바뀜 차례 번호가 같으면 아무것도 안 한다)
			options.light_set.unwrap_or(&self.light_set).get_light_environment().follow_quality_settings();
			feature_mask = self.read_feature_mask(&options, is_morphed);
			light_feature_mask = self.read_shadow_feature_mask(feature_mask, self.read_light_feature_mask(options.light_set.unwrap_or(&self.light_set)), self.read_active_shadow_input().is_some());
			let set_key = (options.material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
			let is_ambient_occlusion_set = self.ambient_occlusion_input.is_some() && !self.is_shadow_pass && matches!(self.ambient_occlusion_program_table.get(&set_key), Some(Some(_)));
			match self.read_body_ambient_occlusion(gl, options.material, is_ambient_occlusion_set, feature_mask, light_feature_mask, true) {
				Some(is_ambient_occlusion) => {
					is_ambient_occlusion_drawn = is_ambient_occlusion;
				}
				None => {
					return;
				}
			}
			if !self.is_shadow_pass && parts & DRAW_PART_BODY != 0 {
				self.ensure_solid_variant(gl, options.material, instance_layout, is_ambient_occlusion_drawn, feature_mask, light_feature_mask);
			}
		}
		let is_skinned = mesh.is_skinned && options.joint_matrices.is_some();
		let is_instanced = instance_count > 0;
		let (body_vertex_array, outline_vertex_array, instanced_mode) = match instance_buffer {
			Some(instance_buffer) => {
				let (body_vertex_array, outline_vertex_array) = match self.read_instance_vertex_arrays(gl, mesh, instance_buffer) {
					Some(vertex_arrays) => {
						vertex_arrays
					}
					None => {
						return;
					}
				};
				if !instance_buffer.layout.has_tint() {
					unsafe {
						gl.vertex_attrib_4_f64(INSTANCE_TINT_LOCATION, 1.0, 1.0, 1.0, 1.0);
					}
				}
				(body_vertex_array, outline_vertex_array, if instance_buffer.layout.has_matrix() { 1.0 } else { 2.0 })
			}
			None => {
				(mesh.body_vertex_array, mesh.outline_vertex_array, if is_instanced { 1.0 } else { 0.0 })
			}
		};
		// 영구 인스턴스 버퍼의 행렬에 더할 옮김. (인스턴스 행렬 길에서만)
		let instance_origin = if instanced_mode == 1.0 { self.instance_buffer_shift } else { None };
		let (body_vertex_array, outline_vertex_array) = match batch_vertex_arrays {
			Some(batch_vertex_arrays) => {
				batch_vertex_arrays
			}
			None => {
				(body_vertex_array, outline_vertex_array)
			}
		};
		let key = (options.material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_morphed);
		let program_set = match self.program_set_table.get(&key) {
			Some(Some(program_set)) => {
				program_set
			}
			_ => {
				return;
			}
		};
		let body_index_count = mesh.body_index_count as usize;
		let outline_index_count_total = mesh.outline_index_count as usize;
		let index_start = options.index_start.min(body_index_count);
		let index_count = if options.index_count > 0 { options.index_count.min(body_index_count - index_start) } else { body_index_count - index_start };
		let outline_index_start = options.outline_index_start.min(outline_index_count_total);
		let outline_index_count = if options.outline_index_count > 0 { options.outline_index_count.min(outline_index_count_total - outline_index_start) } else { outline_index_count_total - outline_index_start };
		let is_mirrored_draw = options.is_mirrored.unwrap_or_else(|| read_matrix_determinant(model_matrix) < 0.0);
		let is_mirrored = is_mirrored_draw != self.is_frame_mirrored;
		let mut draw_call_count = 0u32;
		let mut draw_elements = |gl: &crate::GlContext, start: usize, count: usize| {
			if count == 0 {
				return;
			}
			unsafe {
				if is_instanced {
					crate::core::glstatecache::draw_elements_instanced(gl, glow::TRIANGLES, count as i32, glow::UNSIGNED_INT, (start * 4) as i32, instance_count);
				}
				else {
					crate::core::glstatecache::draw_elements(gl, glow::TRIANGLES, count as i32, glow::UNSIGNED_INT, (start * 4) as i32);
				}
			}
			draw_call_count += 1;
			// 프레임 프로파일러의 그리기 수. (삼각형은 인스턴스 수를 곱한다, 꺼져 있으면 깃발 하나만 본다)
			crate::core::frameprofiler::count_draw(count, instance_count);
		};
		ToonRenderer::apply_front_face(gl, if is_mirrored { glow::CW } else { glow::CCW });

		// 그림자 패스. (몸의 깊이만, alpha_cutoff 를 준 그리기는 바탕 텍스처 알파와 틴트 알파로 버리는 알파 시험 그림자 깊이로)
		if self.is_shadow_pass {
			let depth_entry = match self.depth_alpha_test_table.get(&key) {
				Some(Some(alpha_test_entry)) if is_alpha_tested_shadow => {
					alpha_test_entry
				}
				_ => {
					&program_set.depth
				}
			};
			depth_entry.program.use_program(gl);
			self.upload_frame_uniforms(gl, depth_entry);
			self.upload_draw_uniforms(gl, &depth_entry.program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin);
			if let Some(morph_weights) = morph_weights {
				self.upload_morph_uniforms(gl, &depth_entry.program, mesh.morph.as_ref(), morph_weights);
			}
			if is_alpha_tested_shadow && matches!(self.depth_alpha_test_table.get(&key), Some(Some(_))) {
				// 재질 블록과 바탕 텍스처. (몸과 같은 블록, 같은 유닛)
				let mut material_blocks = self.material_blocks.borrow_mut();
				write_material_block_values(&mut material_blocks.values, &options);
				let block_index = self.read_uniform_block(gl, &mut material_blocks);
				self.bind_block(gl, &mut material_blocks, block_index);
				drop(material_blocks);
				self.bind_texture_unit(gl, BASE_COLOR_TEXTURE_UNIT, options.base_color_texture);
			}
			if let Some(on_before_draw) = options.on_before_draw {
				on_before_draw(&depth_entry.program, gl, ToonProgramKind::Depth);
				self.forget_uniform_values(&depth_entry.program);
			}
			ToonRenderer::apply_vertex_array(gl, body_vertex_array);
			draw_elements(gl, index_start, index_count);
			ToonRenderer::apply_front_face(gl, glow::CCW);
			self.frame_statistics.draw_call_count += draw_call_count;
			return;
		}

		let is_transparent = options.alpha < 1.0 || options.tint_color[3] < 1.0 || options.blend_mode != ToonBlendMode::Alpha;
		let premultiplied_output = if options.blend_mode != ToonBlendMode::Alpha { 1.0 } else { 0.0 };
		unsafe {
			if is_transparent {
				// 알파 칸은 덮은 정도(미리 곱한 알파의 over)로 쌓는다. (원본과 같고, 유니티 Blend SrcAlpha OneMinusSrcAlpha, One OneMinusSrcAlpha 와 같다)
				// 캔버스(알파 없음)에는 색이 같고, 투명하게 비운 판(ToonView3D 렌더 스케일, 투명도 층)에 그려 얹을 때 아래가 맞게 비친다.
				// 더하기는 덮지 않으므로 알파를 바꾸지 않는다.
				crate::core::glstatecache::enable(gl, glow::BLEND);
				match options.blend_mode {
					ToonBlendMode::Additive => {
						crate::core::glstatecache::blend_func_separate(gl, glow::ONE, glow::ONE, glow::ZERO, glow::ONE);
					}
					ToonBlendMode::Premultiplied => {
						crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
					}
					ToonBlendMode::Alpha => {
						crate::core::glstatecache::blend_func_separate(gl, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
					}
				}
			}
		}

		// 바깥선. (껍데기의 뒷면만)
		if let (true, true, Some(outline_vertex_array)) = (parts & DRAW_PART_OUTLINE != 0, options.has_outline, outline_vertex_array) {
			let outline_entry = &program_set.outline;
			let outline_program = &outline_entry.program;
			outline_program.use_program(gl);
			self.upload_frame_uniforms(gl, outline_entry);
			self.upload_draw_uniforms(gl, outline_program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin);
			if let Some(morph_weights) = morph_weights {
				self.upload_morph_uniforms(gl, outline_program, mesh.outline_morph.as_ref(), morph_weights);
			}
			// 선 값은 블록 하나로. (몸의 재질 블록과 같은 꼴)
			let outline_color = options.outline_color.unwrap_or(self.outline_color);
			let outline_light_set = options.light_set.unwrap_or(&self.light_set);
			let outline_light_color = if outline_light_set.get_light_response().get_light_color_usage().outline { read_outline_light_color(outline_light_set.get_light_environment().get_sun_color()) } else { [1.0; 3] };
			{
				let mut outline_blocks = self.outline_blocks.borrow_mut();
				let outline_values = [outline_color[0], outline_color[1], outline_color[2], outline_color[3], outline_light_color[0], outline_light_color[1], outline_light_color[2], options.outline_width_scale.max(0.0), options.outline_offset_z, options.alpha, premultiplied_output, 0.0];
				for (value, source) in outline_blocks.values.iter_mut().zip(outline_values.iter()) {
					*value = *source as f32;
				}
				let block_index = self.read_uniform_block(gl, &mut outline_blocks);
				self.bind_block(gl, &mut outline_blocks, block_index);
			}
			if let Some(on_before_draw) = options.on_before_draw {
				on_before_draw(outline_program, gl, ToonProgramKind::Outline);
				self.forget_uniform_values(outline_program);
			}
			ToonRenderer::apply_cull_face(gl, glow::FRONT);
			ToonRenderer::apply_vertex_array(gl, outline_vertex_array);
			draw_elements(gl, outline_index_start, outline_index_count);
		}
		if parts & DRAW_PART_BODY == 0 || !options.is_body_drawn {
			unsafe {
				if is_transparent {
					crate::core::glstatecache::disable(gl, glow::BLEND);
				}
			}
			ToonRenderer::apply_cull_face(gl, glow::BACK);
			ToonRenderer::apply_front_face(gl, glow::CCW);
			self.frame_statistics.draw_call_count += draw_call_count;
			return;
		}

		// 몸. (모서리 어둠을 걸었으면 모서리 어둠 몸 프로그램, 짓지 못했으면 기본 칸)
		// 물체별 빛 목록은 프로그램을 고르기 전에 셈한다. (점광 자리 칸을 고치니 프로그램 칸을 빌리기 전에)
		let point_light_culled_mask = {
			let batch_data = self.batch_data.borrow();
			let instance_data: &[f32] = if draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
			read_point_light_culled_mask(&mut self.point_light_cull, options.light_set.unwrap_or(&self.light_set), draw_bounds, mesh, model_matrix, instance_count, instance_buffer, &options, instance_data, self.render_origin, self.instance_buffer_shift)
		};
		if point_light_culled_mask != 0 {
			self.frame_statistics.culled_point_light_count += point_light_culled_mask.count_ones();
		}
		// 변형 표에서 변형 열쇠의 프로그램을 찾고, 그 열쇠가 없으면 점광 세 갈래를 넓힌 변형을, 그것도 없거나 지어지지 않았으면 바탕 프로그램을 돌려준다. (ensure_solid_variant 가 넓힌 변형을 고르고 돌아간 그리기)
		fn read_variant<'a>(variant_table: &'a HashMap<(u32, u32, bool, u32, u32), Option<ToonProgramEntry>>, variant_key: (u32, u32, bool, u32, u32), base_entry: Option<&'a ToonProgramEntry>) -> Option<&'a ToonProgramEntry> {
			match variant_table.get(&variant_key) {
				Some(Some(entry)) => {
					Some(entry)
				}
				Some(None) => {
					base_entry
				}
				None => {
					let wide_key = (variant_key.0, variant_key.1, variant_key.2, variant_key.3, read_wide_point_feature_mask(variant_key.4));
					match variant_table.get(&wide_key) {
						Some(Some(entry)) if wide_key != variant_key => {
							Some(entry)
						}
						_ => {
							base_entry
						}
					}
				}
			}
		}
		let solid_entry = match (self.ambient_occlusion_input.is_some(), self.ambient_occlusion_program_table.get(&key)) {
			(true, Some(Some(ambient_occlusion_set))) if is_ambient_occlusion_drawn => {
				read_variant(&self.solid_variant_table, (key.0, key.1, true, feature_mask, light_feature_mask), ambient_occlusion_set.solid.as_ref())
			}
			(true, Some(Some(_))) => {
				// 모서리 어둠 샘플러를 더하면 한도를 넘어 모서리 어둠 없이 그린다. (read_body_ambient_occlusion)
				read_variant(&self.solid_variant_table, (key.0, key.1, false, feature_mask, light_feature_mask), program_set.solid.as_ref())
			}
			(true, _) => {
				program_set.solid.as_ref()
			}
			_ => {
				read_variant(&self.solid_variant_table, (key.0, key.1, false, feature_mask, light_feature_mask), program_set.solid.as_ref())
			}
		};
		// 모든 갈래를 켠 몸이 없고 변형도 짓지 못했으면 몸을 건너뛴다. (원본 readSolidVariant 가 null)
		let Some(solid_entry) = solid_entry else {
			unsafe {
				if is_transparent {
					crate::core::glstatecache::disable(gl, glow::BLEND);
				}
			}
			ToonRenderer::apply_cull_face(gl, glow::BACK);
			ToonRenderer::apply_front_face(gl, glow::CCW);
			self.frame_statistics.draw_call_count += draw_call_count;
			return;
		};
		let solid_program = &solid_entry.program;
		solid_program.use_program(gl);
		self.upload_frame_uniforms(gl, solid_entry);
		let light_set = options.light_set.unwrap_or(&self.light_set);
		ToonRenderer::upload_light_uniforms(gl, solid_entry, light_set, self.render_origin);
		self.write_uniform_1i(gl, solid_program, "pointLightCulledMask", point_light_culled_mask as i32);
		let ramp_texture = light_set.get_light_response().get_ramp_texture();
		self.upload_draw_uniforms(gl, solid_program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin);
		if let Some(morph_weights) = morph_weights {
			self.upload_morph_uniforms(gl, solid_program, mesh.morph.as_ref(), morph_weights);
		}
		// 재질 값은 블록 하나로. (값이 같은 블록은 하나, 그리기마다 bind_buffer_base 하나)
		{
			let mut material_blocks = self.material_blocks.borrow_mut();
			write_material_block_values(&mut material_blocks.values, &options);
			let block_index = self.read_uniform_block(gl, &mut material_blocks);
			self.bind_block(gl, &mut material_blocks, block_index);
		}
		ToonRenderer::bind_texture_2d(gl, SHADOW_TEXTURE_UNIT, self.read_active_shadow_input().map(|shadow_input| shadow_input.depth_texture).unwrap_or(self.empty_shadow_texture));
		self.bind_texture_unit(gl, BASE_COLOR_TEXTURE_UNIT, options.base_color_texture);
		self.bind_texture_unit(gl, EMISSIVE_TEXTURE_UNIT, options.emissive_texture);
		self.bind_texture_unit(gl, DECAL_TEXTURE_UNIT, options.decal_texture);
		self.bind_texture_unit(gl, RAMP_TEXTURE_UNIT, ramp_texture);
		self.bind_texture_unit(gl, MATCAP_TEXTURE_UNIT, options.matcap_texture);
		self.bind_texture_unit(gl, ANGEL_RING_TEXTURE_UNIT, options.angel_ring_texture);
		self.bind_texture_unit(gl, NORMAL_TEXTURE_UNIT, options.normal_texture);
		self.bind_texture_unit(gl, MASK_TEXTURE_UNIT, options.mask_texture);
		self.bind_texture_unit(gl, SHADE_COLOR_TEXTURE_UNIT, options.shade_color_texture);
		self.bind_texture_unit(gl, FACE_SHADOW_TEXTURE_UNIT, options.face_shadow_texture);
		// 머리카락 이동 텍스처는 하이라이트를 켠 그리기만 묶는다. (원본 DRAW_STATE_HAIR_SHIFT_TEXTURE)
		self.bind_texture_unit(gl, HAIR_SHIFT_TEXTURE_UNIT, if is_hair_highlight_given(&options) { options.hair_shift_texture } else { None });
		ToonRenderer::bind_texture_2d(gl, LOCAL_SHADOW_TEXTURE_UNIT, self.read_active_local_shadow_input().map(|local_shadow_input| local_shadow_input.depth_texture).unwrap_or(self.empty_shadow_texture));
		if let Some(ambient_occlusion_input) = self.ambient_occlusion_input.as_ref() {
			ToonRenderer::bind_texture_2d(gl, AMBIENT_OCCLUSION_TEXTURE_UNIT, ambient_occlusion_input.texture);
		}
		for (texture_index, (uniform_name, texture)) in options.textures.iter().take(TOON_MAXIMUM_MATERIAL_TEXTURES).enumerate() {
			let unit = FIRST_MATERIAL_TEXTURE_UNIT + texture_index as u32;
			self.bind_texture_unit(gl, unit, Some(*texture));
			self.write_uniform_1i(gl, solid_program, uniform_name, unit as i32);
		}
		// 고른 유닛은 그리기마다 0 으로 되돌리지 않는다. (다음 그리기가 같은 유닛만 바꾸면 active_texture 없이 bind_texture 하나로, 프레임 끝에 restore_state 가 돌린다)
		if let Some(on_before_draw) = options.on_before_draw {
			// 확장 콜백에는 지금까지처럼 유닛 0 을 고른 채 넘긴다.
			ToonRenderer::apply_active_texture(gl, glow::TEXTURE0);
			on_before_draw(solid_program, gl, ToonProgramKind::Solid);
			self.forget_uniform_values(solid_program);
		}
		ToonRenderer::apply_cull_face(gl, glow::BACK);
		ToonRenderer::apply_vertex_array(gl, body_vertex_array);
		// PCSS 몸은 해 그림자 유닛을 비교를 끈 샘플러 객체로 읽고, 그린 뒤 바로 풀어 다른 프로그램의 비교 읽기를 지킨다.
		let is_shadow_depth_read = solid_entry.is_shadow_depth_read;
		if is_shadow_depth_read {
			self.bind_shadow_depth_sampler(gl, true);
		}
		draw_elements(gl, index_start, index_count);
		if is_shadow_depth_read {
			self.bind_shadow_depth_sampler(gl, false);
		}
		unsafe {
			if is_transparent {
				crate::core::glstatecache::disable(gl, glow::BLEND);
			}
		}
		ToonRenderer::apply_front_face(gl, glow::CCW);
		self.frame_statistics.draw_call_count += draw_call_count;
	}

	//==============================================================================
	/// 빛 설정. (해가 비추는 방향, 해의 색, 하늘색, 땅색, 모두 선형 색 0 ~, HDR 이면 1 을 넘어도 된다, 기본 빛 묶음)
	///
	/// # 인자
	/// - `sun_direction`: 해가 비추는 방향. ([x, y, z], 빛이 나아가는 쪽)
	/// - `sun_color`: 해의 선형 색.
	/// - `sky_color`: 위에서 오는 바탕빛의 선형 색.
	/// - `ground_color`: 아래에서 오는 바탕빛의 선형 색.
	//==============================================================================
	pub fn set_light(&mut self, sun_direction: [f64; 3], sun_color: [f64; 3], sky_color: [f64; 3], ground_color: [f64; 3]) {
		self.light_set.set_light(sun_direction, sun_color, sky_color, ground_color);
	}

	//==============================================================================
	/// 해가 비추는 방향 설정. (빛이 나아가는 쪽, toonlightset.rs 머리말)
	///
	/// # 인자
	/// - `sun_direction`: 빛이 나아가는 방향. ([x, y, z])
	//==============================================================================
	pub fn set_sun_direction(&mut self, sun_direction: [f64; 3]) {
		self.light_set.set_sun_direction(sun_direction);
	}

	//==============================================================================
	/// 해가 비추는 방향 반환. (ShadowMap::update_light_matrix 에 그대로 넘긴다)
	///
	/// # 돌려줌
	/// 해가 비추는 방향. ([x, y, z])
	//==============================================================================
	pub fn get_sun_direction(&self) -> [f64; 3] {
		self.light_set.get_sun_direction()
	}

	//==============================================================================
	/// 채움 빛 설정. (빛이 나아가는 방향과 선형 색)
	///
	/// # 인자
	/// - `fill_direction`: 빛이 나아가는 방향. ([x, y, z])
	/// - `fill_color`: 선형 색. (0 이면 없음)
	//==============================================================================
	pub fn set_fill_light(&mut self, fill_direction: [f64; 3], fill_color: [f64; 3]) {
		self.light_set.set_fill_light(fill_direction, fill_color);
	}

	//==============================================================================
	/// 림 빛 설정. (ToonLightSet::set_rim_light, 선형 색, 거듭제곱, 부드러움 0 ~ 1, 해를 받는 쪽에만 둘 몫 0 ~ 1)
	///
	/// # 인자
	/// - `rim_color`: 더할 선형 색.
	/// - `rim_power`: 거듭제곱. (0 이면 없음)
	/// - `rim_feather`: 0 단단한 테 ~ 1 부드러운 테.
	/// - `rim_light_mask`: 1 이면 해를 받는 쪽에만.
	//==============================================================================
	pub fn set_rim_light(&mut self, rim_color: [f64; 3], rim_power: f64, rim_feather: f64, rim_light_mask: f64) {
		self.light_set.set_rim_light(rim_color, rim_power, rim_feather, rim_light_mask);
	}

	//==============================================================================
	/// 하이라이트 설정. (ToonLightSet::set_specular, 세기, 지수, 부드러움 0 ~ 1, 선형 색)
	///
	/// # 인자
	/// - `specular_strength`: 세기. (0 이면 없음)
	/// - `specular_exponent`: 블린 퐁 지수.
	/// - `specular_feather`: 0 단단한 점 ~ 1 부드러운 빛.
	/// - `specular_color`: 선형 색.
	//==============================================================================
	pub fn set_specular(&mut self, specular_strength: f64, specular_exponent: f64, specular_feather: f64, specular_color: [f64; 3]) {
		self.light_set.set_specular(specular_strength, specular_exponent, specular_feather, specular_color);
	}

	//==============================================================================
	/// 점광과 스포트라이트 설정. (ToonLightSet::set_point_lights)
	///
	/// # 인자
	/// - `point_light_list`: 점광과 스포트라이트 목록. (ToonLightSet::set_point_lights 의 꼴)
	//==============================================================================
	pub fn set_point_lights(&mut self, point_light_list: &[ToonPointLight]) {
		self.light_set.set_point_lights(point_light_list);
	}

	//==============================================================================
	/// 점광 수의 한도 설정. (ToonLightSet::set_point_light_limit)
	///
	/// # 인자
	/// - `point_light_limit`: 받을 점광 수. (0 ~ TOON_MAXIMUM_POINT_LIGHTS)
	//==============================================================================
	pub fn set_point_light_limit(&mut self, point_light_limit: usize) {
		self.light_set.set_point_light_limit(point_light_limit);
	}

	//==============================================================================
	/// 그늘 셋 설정. (ToonLightSet::set_shade, 유니티 툰 셰이더의 바탕, 1 차 그늘, 2 차 그늘)
	///
	/// # 인자
	/// - `shade`: 바탕에서 1 차, 2 차 그늘로 넘어가는 문턱, 부드러움, 색. (ToonShade)
	//==============================================================================
	pub fn set_shade(&mut self, shade: ToonShade) {
		self.light_set.set_shade(shade);
	}

	//==============================================================================
	/// 그늘 램프 설정. (ToonLightSet::set_shade_ramp)
	///
	/// # 인자
	/// - `positions`: 칸마다의 자리.
	/// - `colors`: 칸마다의 선형 배.
	/// - `feathers`: 칸마다의 부드러움.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	//==============================================================================
	pub fn set_shade_ramp(&mut self, positions: &[f64], colors: &[[f64; 3]], feathers: &[f64], is_half_lambert: bool) {
		self.light_set.set_shade_ramp(positions, colors, feathers, is_half_lambert);
	}

	//==============================================================================
	/// 그늘 램프 끄기. (부드러운 램버트)
	//==============================================================================
	pub fn clear_shade_ramp(&mut self) {
		self.light_set.clear_shade_ramp();
	}

	//==============================================================================
	/// 고른 칸 설정. (ToonLightSet::set_band_count, 0 이면 부드럽게)
	///
	/// # 인자
	/// - `band_count`: 칸 수.
	//==============================================================================
	pub fn set_band_count(&mut self, band_count: u32) {
		self.light_set.set_band_count(band_count);
	}

	//==============================================================================
	/// 회색 칸 램프 설정. (ToonLightSet::set_band_ramp)
	///
	/// # 인자
	/// - `thresholds`: 오름차순 문턱.
	/// - `values`: 칸마다의 받는 몫.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	//==============================================================================
	pub fn set_band_ramp(&mut self, thresholds: &[f64], values: &[f64], is_half_lambert: bool) {
		self.light_set.set_band_ramp(thresholds, values, is_half_lambert);
	}

	//==============================================================================
	/// 램프 텍스처 설정. (ToonLightSet::set_ramp_texture, None 이면 칸으로)
	///
	/// # 인자
	/// - `ramp_texture`: create_texture 로 지은 램프 텍스처나 None.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	//==============================================================================
	pub fn set_ramp_texture(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool) {
		self.light_set.set_ramp_texture(ramp_texture, is_half_lambert);
	}

	//==============================================================================
	/// 빛 꼴 설정.
	///
	/// # 인자
	/// - `light_model`: 빛 꼴. (is_energy_normalized 가 true 면 바탕색 x 빛을 π 로 나눈다)
	//==============================================================================
	pub fn set_light_model(&mut self, light_model: ToonLightModel) {
		self.light_set.set_light_model(light_model);
	}

	//==============================================================================
	/// 바깥선 색 설정. (sRGB 0 ~ 1 과 알파)
	///
	/// # 인자
	/// - `outline_color`: [r, g, b, a] (sRGB 0 ~ 1 과 알파)
	//==============================================================================
	pub fn set_outline_color(&mut self, outline_color: [f64; 4]) {
		self.outline_color = outline_color;
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 껍데기 바깥선의 거리 배 설정. (기준 거리에서 지은 굵기, 멀면 그만큼 굵게 밀어 화면 굵기를 맞춘다, 배는 가장 작은 것과 큰 것 사이, 기준 거리 0 이면 끔)
	/// - 원근 카메라에서만 건다. 꼭짓점마다 카메라까지의 거리 / 기준 거리 를 굵기에 곱한다. (길티기어 Xrd 처럼 거리와 상관없이 비슷한 화면 굵기)
	///
	/// # 인자
	/// - `reference_distance`: 지은 굵기 그대로인 거리. (0 이면 끔)
	/// - `minimum_scale`: 가장 작은 배.
	/// - `maximum_scale`: 가장 큰 배.
	//==============================================================================
	pub fn set_outline_distance_scale(&mut self, reference_distance: f64, minimum_scale: f64, maximum_scale: f64) {
		let minimum_scale = minimum_scale.max(0.0);
		self.outline_distance_scale = [reference_distance.max(0.0), minimum_scale, maximum_scale.max(minimum_scale)];
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 껍데기 바깥선이 멀면 사라지는 거리 설정. (가까운 거리 이하는 지은 굵기, 먼 거리 이상은 0, 사이는 smoothstep, 먼 거리가 가까운 거리 이하면 끔, 유니티 툰 셰이더의 Nearest, Farthest Distance)
	///
	/// # 인자
	/// - `near_distance`: 지은 굵기 그대로인 거리.
	/// - `far_distance`: 굵기가 0 이 되는 거리.
	//==============================================================================
	pub fn set_outline_fade_distance(&mut self, near_distance: f64, far_distance: f64) {
		self.outline_fade_distance = [near_distance.max(0.0), far_distance.max(0.0)];
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 껍데기 바깥선이 사라지는 거리 반환. ([가까운 거리, 먼 거리])
	///
	/// # 돌려줌
	/// [가까운 거리, 먼 거리]
	//==============================================================================
	pub fn get_outline_fade_distance(&self) -> [f64; 2] {
		self.outline_fade_distance
	}

	//==============================================================================
	/// 받을 점광과 스포트라이트 그림자 설정. (ShadowAtlas 나 None, 세기 0 ~ 1, 아틀라스는 기본 빛 묶음의 점광 목록으로 지은 것)
	///
	/// # 인자
	/// - `shadow_atlas`: ShadowAtlas 나 None.
	/// - `strength`: 그림자 세기. (0 ~ 1)
	//==============================================================================
	pub fn set_local_shadows(&mut self, shadow_atlas: Option<&ShadowAtlas>, strength: f64) {
		self.frame_serial += 1;
		self.local_shadow_input = shadow_atlas.map(|shadow_atlas| {
			let resolution = shadow_atlas.get_resolution().max(1) as f64;
			ToonLocalShadowInput { target: shadow_atlas.get_shared_target(), depth_texture: shadow_atlas.get_depth_texture(), light_list: shadow_atlas.get_lights().to_vec(), grid_size: shadow_atlas.get_grid_size() as f64, tile_size: shadow_atlas.get_tile_size() as f64 / resolution, texel_size: 1.0 / resolution, strength: strength.clamp(0.0, 1.0) }
		});
	}

	//==============================================================================
	/// 빛 색 쓰기 설정. (ToonLightSet::set_light_color_usage)
	///
	/// # 인자
	/// - `light_color_usage`: 칸마다 해의 색을 쓸지. (ToonLightColorUsage)
	//==============================================================================
	pub fn set_light_color_usage(&mut self, light_color_usage: ToonLightColorUsage) {
		self.light_set.set_light_color_usage(light_color_usage);
	}

	//==============================================================================
	/// 빛 세기 막기 설정. (ToonLightSet::set_light_intensity_limited, 기본 true)
	///
	/// # 인자
	/// - `is_limited`: true 면 빛마다 받은 몫을 1 로 막는다. (기본 true)
	//==============================================================================
	pub fn set_light_intensity_limited(&mut self, is_limited: bool) {
		self.light_set.set_light_intensity_limited(is_limited);
	}

	//==============================================================================
	/// 그늘 쪽 림 빛 설정. (ToonLightSet::set_shade_rim_light)
	///
	/// # 인자
	/// - `shade_rim_color`: 더할 선형 색.
	/// - `shade_rim_power`: 거듭제곱. (0 이면 없음)
	//==============================================================================
	pub fn set_shade_rim_light(&mut self, shade_rim_color: [f64; 3], shade_rim_power: f64) {
		self.light_set.set_shade_rim_light(shade_rim_color, shade_rim_power);
	}

	//==============================================================================
	/// 껍데기 바깥선의 거리 배 반환. ([기준 거리, 가장 작은 배, 가장 큰 배])
	///
	/// # 돌려줌
	/// [기준 거리, 가장 작은 배, 가장 큰 배]
	//==============================================================================
	pub fn get_outline_distance_scale(&self) -> [f64; 3] {
		self.outline_distance_scale
	}

	//==============================================================================
	/// 프레임 시각 설정. (원본 setFrameTime, 셰이더의 시간 애니메이션이 읽는 초, 프레임 블록 ToonFrame 의 frameTime, 기본 0)
	/// - 유니티 셰이더의 _Time, 언리얼 머티리얼의 Time 노드와 같은 뜻이다. ToonDrawQueue 의 그리기와 ToonView3D 는 엔진 시각(TimeManager::get_time)을 스스로 넘긴다.
	/// - 렌더러를 바로 쓰면 그리기 전에 넘긴다. 바뀌면 다음 그리기부터 프레임 블록에 들어간다. 쓰는 기능이 없으면 화면은 그대로다.
	///
	/// # 인자
	/// - `seconds`: 프레임 시각. (초, 수가 아니면 0)
	///
	/// # 예제
	/// 엔진 없이 렌더러를 쓸 때 프레임마다 시각 넘기기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn draw_frame(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, seconds: f64) {
	/// 	renderer.set_frame_time(seconds);
	/// 	assert_eq!(renderer.get_frame_time(), seconds);
	/// 	let _ = gl;
	/// }
	/// ```
	//==============================================================================
	pub fn set_frame_time(&mut self, seconds: f64) {
		let frame_time = if seconds.is_finite() { seconds } else { 0.0 };
		if frame_time != self.frame_time {
			self.frame_time = frame_time;
			self.frame_serial += 1;
		}
	}

	//==============================================================================
	/// 프레임 시각 반환. (원본 getFrameTime, set_frame_time 의 값, 기본 0)
	///
	/// # 돌려줌
	/// 프레임 시각. (초)
	//==============================================================================
	pub fn get_frame_time(&self) -> f64 {
		self.frame_time
	}

	//==============================================================================
	/// HDR 출력 설정. (true 면 감마를 걸지 않은 선형 색을 낸다, ToonPostProcess 의 실수 렌더 타겟에 그릴 때)
	///
	/// # 인자
	/// - `is_hdr_output`: true 면 감마를 걸지 않은 선형 색을 낸다.
	//==============================================================================
	pub fn set_hdr_output(&mut self, is_hdr_output: bool) {
		self.is_hdr_output = is_hdr_output;
		self.frame_serial += 1;
	}

	//==============================================================================
	/// HDR 출력인지 반환. (set_hdr_output 의 값, 원본 isHdrOutput)
	///
	/// # 돌려줌
	/// 감마를 걸지 않은 선형 색을 내면 true.
	///
	/// # 예제
	/// 후처리 뒤 자리에서 잠깐 화면 색으로 그리고 되돌리기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn draw_screen_color(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_hdr_output(true);
	/// 	let is_hdr_output = renderer.is_hdr_output();
	/// 	renderer.set_hdr_output(false);
	/// 	renderer.set_hdr_output(is_hdr_output);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn is_hdr_output(&self) -> bool {
		self.is_hdr_output
	}

	//==============================================================================
	/// 받을 그림자 설정. (ShadowMap 이나 None, 세기 0 ~ 1, 원본 기본 세기는 0.6)
	///
	/// # 인자
	/// - `shadow_map`: 받을 ShadowMap. (None 이면 그림자를 받지 않는다)
	/// - `strength`: 그림자 세기 0 ~ 1.
	//==============================================================================
	pub fn set_shadow(&mut self, shadow_map: Option<&ShadowMap>, strength: f64) {
		self.frame_serial += 1;
		let shadow_filter = self.shadow_filter;
		self.shadow_input = shadow_map.map(|shadow_map| {
			let light_view_projection_matrix = *shadow_map.get_light_view_projection_matrix();
			let resolution = shadow_map.get_resolution();
			let depth_bias = shadow_map.get_depth_bias();
			let normal_bias = shadow_map.get_normal_bias();
			let light_angular_radius = shadow_map.get_light_angular_radius();
			ToonShadowInput { target: shadow_map.get_shared_target(), depth_texture: shadow_map.get_depth_texture(), light_view_projection_matrix, light_basis: *shadow_map.get_light_basis(), resolution, strength, depth_bias, normal_bias, light_angular_radius, bias: read_shadow_bias(&light_view_projection_matrix, resolution, depth_bias, normal_bias, read_shadow_filter_radius(shadow_filter)), filter_settings: read_shadow_filter_settings(&light_view_projection_matrix, resolution, shadow_filter, light_angular_radius) }
		});
	}

	//==============================================================================
	/// 받은 해 그림자의 치우침과 거르기 값을 지금 거르기와 판으로 다시 셈하기. (거르기를 바꿀 때와 판을 다시 지었을 때)
	//==============================================================================
	fn refresh_shadow_input_values(&mut self) {
		let shadow_filter = self.shadow_filter;
		if let Some(shadow_input) = self.shadow_input.as_mut() {
			shadow_input.bias = read_shadow_bias(&shadow_input.light_view_projection_matrix, shadow_input.resolution, shadow_input.depth_bias, shadow_input.normal_bias, read_shadow_filter_radius(shadow_filter));
			shadow_input.filter_settings = read_shadow_filter_settings(&shadow_input.light_view_projection_matrix, shadow_input.resolution, shadow_filter, shadow_input.light_angular_radius);
		}
	}

	//==============================================================================
	/// 해 그림자 거르기 설정. (ShadowFilter, 처음 Pcf3x3, 원본 setShadowFilter)
	/// - Hard 는 비교 읽기 한 번(하드웨어 쌍선형 비교, 유니티 URP 부드러운 그림자 끔), Pcf3x3 은 3x3 PCF, Pcss16 과 Pcss32 는 PCSS(가린 것 찾기와 거르기 16, 32 탭)다.
	/// - 거르기마다 셰이더 변형이 다르다. (빛 낱말의 softShadow, shadowCompare) 처음 쓰는 거르기는 변형을 짓는 동안 기본 몸(3x3 PCF)으로 그린다.
	/// - 치우침 반지름도 거르기를 따른다. (read_shadow_filter_radius, Hard 1 텍셀, 나머지 1.5 텍셀)
	/// - PCSS 빛 크기는 ShadowMap::set_light_angular_radius 다. 점광과 스포트라이트 그림자(아틀라스)는 거르기와 상관없이 3x3 PCF 다.
	/// - 부르면 품질 항목 ShadowFilter 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `shadow_filter`: ShadowFilter.
	///
	/// # 예제
	/// 해 그림자를 PCSS 32 로
	/// ```rust,no_run
	/// use vanilla::{ShadowFilter, ToonRenderer};
	///
	/// fn use_soft_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_filter(ShadowFilter::Pcss32);
	/// 	println!("{:?}", renderer.get_shadow_filter());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_filter(&mut self, shadow_filter: ShadowFilter) {
		self.is_shadow_filter_quality_following = false;
		self.apply_shadow_filter(shadow_filter);
	}

	//==============================================================================
	/// 해 그림자 거르기 걸기. (따름을 건드리지 않는다, set_shadow_filter 와 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_shadow_filter(&mut self, shadow_filter: ShadowFilter) {
		if shadow_filter == self.shadow_filter {
			return;
		}
		self.shadow_filter = shadow_filter;
		self.refresh_shadow_input_values();
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 해 그림자 거르기 반환. (원본 getShadowFilter)
	///
	/// # 돌려줌
	/// ShadowFilter.
	//==============================================================================
	pub fn get_shadow_filter(&self) -> ShadowFilter {
		self.shadow_filter
	}

	//==============================================================================
	/// 해 그림자 받기 설정. (끄면 set_shadow 로 받은 그림자를 그대로 두고 읽지 않는다, 유니티 URP 의 Main Light Cast Shadows 끔, 원본 setShadowEnabled)
	/// - ToonDrawQueue::draw_shadows 도 이 값을 보고 드리우개 패스를 건너뛴다.
	/// - 부르면 품질 항목 ShadowEnabled 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 받을지.
	///
	/// # 예제
	/// 해 그림자 받기를 잠시 끄기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn disable_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_enabled(false);
	/// 	println!("{}", renderer.is_shadow_enabled());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_enabled(&mut self, is_enabled: bool) {
		self.is_shadow_enabled_quality_following = false;
		self.apply_shadow_enabled(is_enabled);
	}

	//==============================================================================
	/// 해 그림자 받기 걸기. (따름을 건드리지 않는다)
	//==============================================================================
	fn apply_shadow_enabled(&mut self, is_enabled: bool) {
		if is_enabled == self.is_shadow_enabled {
			return;
		}
		self.is_shadow_enabled = is_enabled;
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 해 그림자를 받는지 반환. (원본 isShadowEnabled)
	///
	/// # 돌려줌
	/// 받으면 true.
	//==============================================================================
	pub fn is_shadow_enabled(&self) -> bool {
		self.is_shadow_enabled
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 받기 설정. (끄면 set_local_shadows 로 받은 아틀라스를 그대로 두고 읽지 않는다, 유니티 URP 의 Additional Lights Cast Shadows 끔, 원본 setLocalShadowEnabled)
	/// - ToonDrawQueue::draw_local_shadows 도 이 값을 보고 드리우개 패스를 건너뛴다.
	/// - 부르면 품질 항목 LocalShadowEnabled 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 받을지.
	///
	/// # 예제
	/// 점광 그림자 받기를 끄기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn disable_local_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_local_shadow_enabled(false);
	/// 	println!("{}", renderer.is_local_shadow_enabled());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_local_shadow_enabled(&mut self, is_enabled: bool) {
		self.is_local_shadow_enabled_quality_following = false;
		self.apply_local_shadow_enabled(is_enabled);
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 받기 걸기. (따름을 건드리지 않는다)
	//==============================================================================
	fn apply_local_shadow_enabled(&mut self, is_enabled: bool) {
		if is_enabled == self.is_local_shadow_enabled {
			return;
		}
		self.is_local_shadow_enabled = is_enabled;
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자를 받는지 반환. (원본 isLocalShadowEnabled)
	///
	/// # 돌려줌
	/// 받으면 true.
	//==============================================================================
	pub fn is_local_shadow_enabled(&self) -> bool {
		self.is_local_shadow_enabled
	}

	//==============================================================================
	/// 덜어 낼 기능 설정. (원본 setFeatureQualityMask, 품질 항목 ToonFeatureMask 와 같은 값, 언리얼 r.MaterialQualityLevel 처럼 셰이더 갈래를 덜어 낸 변형으로 그린다)
	/// - 값 = 그리기 낱말 비트 x 65536 + 빛 낱말 비트. (get_shader() 의 read_material_keyword_mask 와 read_scene_keyword_mask 로 짓는다, read_feature_quality_mask)
	/// - 덜어 낸 갈래는 그 그리기가 켜도 셰이더에서 빠진다. alphaTest 와 해 그림자 거르기 두 비트(softShadow, shadowCompare)는 덜지 않는다.
	/// - 부르면 품질 항목 ToonFeatureMask 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `feature_mask`: 덜어 낼 기능 비트. (0 이면 덜지 않음)
	///
	/// # 예제
	/// 매트캡과 림을 덜어 낸 변형으로 그리기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn reduce_features(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_feature_quality_mask(ToonRenderer::read_feature_quality_mask(&["matcap", "rim"])?);
	/// 	assert_eq!(renderer.get_feature_quality_mask(), 8 * 65536 + 4);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_feature_quality_mask(&mut self, feature_mask: u64) {
		self.is_feature_mask_quality_following = false;
		self.apply_feature_quality_mask(feature_mask);
	}

	//==============================================================================
	/// 덜어 낼 기능 걸기. (따름을 건드리지 않는다, set_feature_quality_mask 와 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_feature_quality_mask(&mut self, feature_mask: u64) {
		let (draw_mask, light_mask) = read_quality_feature_masks(feature_mask);
		let next_feature_mask = draw_mask as u64 * TOON_FEATURE_QUALITY_KEY_SCALE + light_mask as u64;
		if next_feature_mask == self.feature_quality_mask {
			return;
		}
		self.feature_quality_mask = next_feature_mask;
		self.quality_draw_feature_mask = draw_mask;
		self.quality_light_feature_mask = light_mask;
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 덜어 낼 기능 반환. (원본 getFeatureQualityMask, 덜지 않는 갈래와 모르는 비트를 버린 값)
	///
	/// # 돌려줌
	/// 덜어 낼 기능 비트. (그리기 낱말 비트 x 65536 + 빛 낱말 비트)
	//==============================================================================
	pub fn get_feature_quality_mask(&self) -> u64 {
		self.feature_quality_mask
	}

	//==============================================================================
	/// 기능 이름으로 덜어 낼 기능 비트 짓기. (원본 ToonRenderer.readFeatureQualityMask, 그리기 낱말과 빛 낱말 이름 어느 쪽이든, 품질 항목 ToonFeatureMask 의 값)
	///
	/// # 인자
	/// - `feature_name_list`: 기능 이름. (그리기 낱말: baseTexture, emissiveTexture, decalTexture, matcap, angelRing, shadow, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, 빛 낱말: rampTexture, shadeStops, rim, shadeRim, intensityLimit, pointSpot, pointDecay, pointRange, pointLights, specular)
	///
	/// # 돌려줌
	/// 덜어 낼 기능 비트. (모르는 이름이면 Err)
	///
	/// # 예제
	/// 품질 설정에 툰 노멀 맵과 하이라이트 덜기 걸기
	/// ```rust
	/// use vanilla::ToonRenderer;
	///
	/// let feature_mask = ToonRenderer::read_feature_quality_mask(&["normalMap", "specular"]).unwrap();
	/// assert_eq!(feature_mask, 64 * 65536 + 512);
	/// assert!(ToonRenderer::read_feature_quality_mask(&["unknown"]).is_err());
	/// ```
	//==============================================================================
	pub fn read_feature_quality_mask(feature_name_list: &[&str]) -> Result<u64, String> {
		let shader = read_toon_shader();
		let mut draw_mask: u32 = 0;
		let mut light_mask: u32 = 0;
		for name in feature_name_list {
			let draw_bit = shader.read_material_keyword_bit(name);
			let light_bit = shader.read_scene_keyword_bit(name);
			if draw_bit == 0 && light_bit == 0 {
				return Err(format!("ToonRenderer::read_feature_quality_mask: 알 수 없는 기능 이름 {}", name));
			}
			draw_mask |= draw_bit;
			light_mask |= light_bit;
		}
		Ok(draw_mask as u64 * TOON_FEATURE_QUALITY_KEY_SCALE + light_mask as u64)
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라와 빛의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 툰 렌더러가 따르는 항목은 ShadowEnabled, ShadowFilter, LocalShadowEnabled, ToonFeatureMask, PointLightLimit(기본 빛 묶음, ToonLightSet::set_quality_following) 다섯이다. 다른 항목은 무시한다.
	/// - true 면 다음 begin_frame 에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::ShadowEnabled, ShadowFilter, LocalShadowEnabled, ToonFeatureMask, PointLightLimit)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 거르기를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ShadowFilter, ToonRenderer};
	///
	/// fn follow_quality(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_filter(ShadowFilter::Hard);
	/// 	renderer.set_quality_following(QualityItem::ShadowFilter, true);
	/// 	println!("{}", renderer.is_quality_following(QualityItem::ShadowFilter));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		match item {
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following = is_following;
			}
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following = is_following;
			}
			QualityItem::LocalShadowEnabled => {
				self.is_local_shadow_enabled_quality_following = is_following;
			}
			QualityItem::ToonFeatureMask => {
				self.is_feature_mask_quality_following = is_following;
			}
			QualityItem::PointLightLimit => {
				self.light_set.set_quality_following(item, is_following);
				return;
			}
			_ => {
				return;
			}
		}
		if is_following {
			self.applied_quality_change_serial = None;
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (툰 렌더러가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		match item {
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following
			}
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following
			}
			QualityItem::LocalShadowEnabled => {
				self.is_local_shadow_enabled_quality_following
			}
			QualityItem::ToonFeatureMask => {
				self.is_feature_mask_quality_following
			}
			QualityItem::PointLightLimit => {
				self.light_set.is_quality_following(item)
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, begin_frame 이 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다, 기본 빛 묶음의 점광 수 한도도 따르게 한다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&mut self) {
		self.light_set.follow_quality_settings();
		if !self.is_shadow_enabled_quality_following && !self.is_shadow_filter_quality_following && !self.is_local_shadow_enabled_quality_following && !self.is_feature_mask_quality_following {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial = Some(change_serial);
		if self.is_shadow_enabled_quality_following {
			self.apply_shadow_enabled(quality_values.shadow_enabled);
		}
		if self.is_shadow_filter_quality_following {
			self.apply_shadow_filter(quality_values.shadow_filter);
		}
		if self.is_local_shadow_enabled_quality_following {
			self.apply_local_shadow_enabled(quality_values.local_shadow_enabled);
		}
		if self.is_feature_mask_quality_following {
			self.apply_feature_quality_mask(quality_values.toon_feature_mask);
		}
	}

	//==============================================================================
	/// 받은 그림자 판이 해상도를 바꿨으면 새 텍스처로 다시 받기. (원본 refreshShadowInputs, begin_frame 이 부른다, ShadowMap::set_resolution, ShadowAtlas::set_resolution 이나 품질 따름으로 판을 다시 지었을 때, 아틀라스는 칸 나눔이 바뀌었을 때도)
	/// - 러스트는 받은 객체를 들 수 없어 맵과 나눠 든 판(Rc<Cell<ShadowTarget>>)을 견준다. 빛 행렬과 아틀라스 빛 목록은 set_shadow, set_local_shadows 때의 것 그대로다.
	//==============================================================================
	fn refresh_shadow_inputs(&mut self) {
		let mut is_shadow_changed = false;
		if let Some(shadow_input) = self.shadow_input.as_mut() {
			let target = shadow_input.target.get();
			if target.depth_texture != shadow_input.depth_texture || target.resolution != shadow_input.resolution {
				shadow_input.depth_texture = target.depth_texture;
				shadow_input.resolution = target.resolution;
				is_shadow_changed = true;
			}
		}
		if is_shadow_changed {
			self.refresh_shadow_input_values();
			self.frame_serial += 1;
		}
		if let Some(local_shadow_input) = self.local_shadow_input.as_mut() {
			let target = local_shadow_input.target.get();
			let resolution = target.resolution.max(1) as f64;
			let tile_size = target.tile_size as f64 / resolution;
			if target.depth_texture != local_shadow_input.depth_texture || target.grid_size as f64 != local_shadow_input.grid_size || tile_size != local_shadow_input.tile_size {
				local_shadow_input.depth_texture = target.depth_texture;
				local_shadow_input.grid_size = target.grid_size as f64;
				local_shadow_input.tile_size = tile_size;
				local_shadow_input.texel_size = 1.0 / resolution;
				self.frame_serial += 1;
			}
		}
	}

	//==============================================================================
	/// 이번 프레임에 읽을 해 그림자. (받을 그림자가 있고 받기가 켜졌을 때, 아니면 None, 원본 readActiveShadowInput)
	//==============================================================================
	fn read_active_shadow_input(&self) -> Option<&ToonShadowInput> {
		if self.is_shadow_enabled { self.shadow_input.as_ref() } else { None }
	}

	//==============================================================================
	/// 이번 프레임에 읽을 점광과 스포트라이트 그림자. (받을 아틀라스가 있고 받기가 켜졌을 때, 아니면 None, 원본 readActiveLocalShadowInput)
	//==============================================================================
	fn read_active_local_shadow_input(&self) -> Option<&ToonLocalShadowInput> {
		if self.is_local_shadow_enabled { self.local_shadow_input.as_ref() } else { None }
	}

	//==============================================================================
	/// 그리기가 쓰는 해 그림자 거르기 비트를 빛 낱말에 걸기. (softShadow, shadowCompare, 원본 readShadowFeatureMask)
	/// - 해 그림자를 받지 않는 그리기와 받을 그림자가 없을 때는 두 비트를 모두 켠다. (그림자 글이 돌지 않으니 열쇠를 하나로 모은다)
	/// - Hard 는 softShadow 를 끄고, PCSS 는 shadowCompare 를 끈다. (PCSS 변형에서 softShadow 는 글을 바꾸지 않아 켠다)
	/// - is_shadow_received 는 해 그림자를 받는 프레임인지다. (그리기는 받은 그림자가 있고 받기가 켜졌는지, 미리 짓기는 받기가 켜졌는지만 본다, 원본 기본값 인자)
	//==============================================================================
	pub(crate) fn read_shadow_feature_mask(&self, feature_mask: u32, light_feature_mask: u32, is_shadow_received: bool) -> u32 {
		let light_feature_mask = light_feature_mask & !self.quality_light_feature_mask; // 품질 항목 ToonFeatureMask 가 덜어 낸 빛 갈래는 끈다.
		if feature_mask & TOON_DRAW_FEATURE_SHADOW == 0 || !is_shadow_received {
			return light_feature_mask | TOON_LIGHT_FEATURE_SHADOW_BITS;
		}
		apply_shadow_filter_feature_bits(light_feature_mask, self.shadow_filter)
	}

	//==============================================================================
	/// 해 그림자 유닛의 샘플러 객체 걸기. (PCSS 변형이면 비교를 끈 샘플러 객체, 아니면 풀어 텍스처의 비교 설정으로 읽게, 원본 bindShadowDepthSampler)
	/// - 샘플러 객체는 처음 쓸 때 짓는다. 짓지 못하면 묶지 않는다. (그 프레임 PCSS 몸의 읽기는 정의되지 않은 값이라 한 번 알린다)
	//==============================================================================
	fn bind_shadow_depth_sampler(&self, gl: &crate::GlContext, is_shadow_depth_read: bool) {
		unsafe {
			if !is_shadow_depth_read {
				gl.bind_sampler(SHADOW_TEXTURE_UNIT, None);
				return;
			}
			if self.shadow_depth_sampler.get().is_none() {
				match create_shadow_depth_sampler(gl) {
					Ok(sampler) => {
						self.shadow_depth_sampler.set(Some(sampler));
					}
					Err(error) => {
						eprintln!("[ToonRenderer] 날 깊이 샘플러 객체를 짓지 못했다: {}", error);
						return;
					}
				}
			}
			gl.bind_sampler(SHADOW_TEXTURE_UNIT, self.shadow_depth_sampler.get());
		}
	}

	//==============================================================================
	/// 이번 프레임의 그린 수와 거른 수.
	///
	/// # 돌려줌
	/// 이번 프레임의 셈. (draw_call_count, drawn_object_count, culled_object_count, culled_point_light_count (몸 그리기마다 물체별 빛 목록이 걸러 건너뛴 점광 수의 합))
	///
	/// # 예제
	/// 반지름이 닿지 않는 점광을 그리기마다 건너뛴 수 보기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3};
	///
	/// fn count_skipped_lights(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.4, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#d0c8c0", ToonPartOptions::default());
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
	/// 	renderer.set_point_lights(&[
	/// 		ToonPointLight { position: [-2.0, 0.5, 0.0], color: [1.0, 0.6, 0.3], intensity: 3.0, range: 1.0, ..ToonPointLight::default() },
	/// 		ToonPointLight { position: [2.0, 0.5, 0.0], color: [0.3, 0.6, 1.0], intensity: 3.0, range: 1.0, ..ToonPointLight::default() },
	/// 	]);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-2.0, 0.0, 0.0), ToonDrawOptions::default());
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(2.0, 0.0, 0.0), ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	assert_eq!(renderer.get_frame_statistics().culled_point_light_count, 2, "each sphere should skip the far light");
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_frame_statistics(&self) -> ToonFrameStatistics {
		self.frame_statistics
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴의 프로그램 반환. (지은 것만, 원본 getSolidProgram(material) 들)
	///
	/// # 인자
	/// - `material`: 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `kind`: 프로그램 종류. (몸, 바깥선, 그림자 깊이)
	///
	/// # 돌려줌
	/// 그 프로그램. (아직 짓지 않았거나 짓지 못했으면 None, 몸은 머티리얼 텍스처와 모든 갈래의 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS 를 넘어 모든 갈래를 켠 몸을 짓지 않았어도 None)
	//==============================================================================
	pub fn get_program(&self, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, kind: ToonProgramKind) -> Option<&ShaderProgram> {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), false);
		let program_set = self.program_set_table.get(&key)?.as_ref()?;
		Some(match kind {
			ToonProgramKind::Solid => {
				&program_set.solid.as_ref()?.program
			}
			ToonProgramKind::Outline => {
				&program_set.outline.program
			}
			ToonProgramKind::Depth => {
				&program_set.depth.program
			}
		})
	}

	//==============================================================================
	/// 색 공간 반환. (원본 getColorSpace, 생성 때 정한 값, 바뀌지 않는다)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear.
	///
	/// # 예제
	/// 선형 색 공간 렌더러를 짓고 같은 값으로 후처리와 화면 바깥선 짓기
	/// ```rust,no_run
	/// use vanilla::{ColorSpace, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, ToonRendererOptions, ToonScreenOutline, ToonScreenOutlineOptions};
	///
	/// fn create_linear_set(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear })?;
	/// 	let post_process = ToonPostProcess::new_with_options(gl, 320, 180, ToonPostProcessOptions { color_space: renderer.get_color_space(), ..ToonPostProcessOptions::default() })?;
	/// 	let screen_outline = ToonScreenOutline::new_with_options(gl, ToonScreenOutlineOptions { color_space: renderer.get_color_space() })?;
	/// 	assert_eq!(post_process.get_color_space(), ColorSpace::Linear);
	/// 	assert_eq!(screen_outline.get_color_space(), ColorSpace::Linear);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// 모서리 어둠 텍스처 설정. (원본 setAmbientOcclusionTexture, ToonPostProcess::draw_ambient_occlusion 의 결과나 None, 다음 begin_frame 부터)
	/// - 텍스처를 건 동안 몸은 모서리 어둠 몸 프로그램(TOON_AMBIENT_OCCLUSION)으로 그리고, 화면 자리의 보임을 바탕빛(하늘과 땅 빛)에 곱한다.
	///   direct_lighting_strength 만큼 해, 채움빛, 점광의 확산과 반사광에도 1 - 몫 x (1 - 보임) 을 곱한다. (칸을 고른 뒤라 칸 경계는 그대로, URP 의 Direct Lighting Strength)
	///   테두리빛, 빛남, 매트캡, 천사 고리는 그대로다. 비치는 것(alpha 나 틴트 알파가 1 보다 작음)과 텍스처의 깊이와 다른 면(선의 판에 없던 것)은 곱하지 않는다.
	/// - None 이면 기본 몸 프로그램으로 돌아가 텍스처를 읽지 않는다. (끈 화면은 건 적이 없을 때와 같다)
	/// - 머티리얼 텍스처와 그 그리기가 켠 내장 샘플러에 모서리 어둠 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS(16)를 넘는 그리기는 기기와 상관없이 모서리 어둠 없이 그리고 한 번 알린다.
	///
	/// # 인자
	/// - `texture`: 모서리 어둠 결과 텍스처. (r 세기를 건 보임, gba 깊이 24 비트, None 이면 끔)
	/// - `direct_lighting_strength`: 직접 빛에 미치는 몫. (0 ~ 1 로 자름, 원본 기본 0)
	//==============================================================================
	pub fn set_ambient_occlusion_texture(&mut self, texture: Option<GlTexture>, direct_lighting_strength: f64) {
		self.frame_serial += 1;
		self.ambient_occlusion_input = texture.map(|texture| ToonAmbientOcclusionInput { texture, origin: [0.0, 0.0], direct_lighting_strength: direct_lighting_strength.clamp(0.0, 1.0) });
	}

	//==============================================================================
	/// 모서리 어둠 텍스처 반환. (원본 getAmbientOcclusionTexture)
	///
	/// # 돌려줌
	/// 건 텍스처. (걸지 않았으면 None)
	//==============================================================================
	pub fn get_ambient_occlusion_texture(&self) -> Option<GlTexture> {
		self.ambient_occlusion_input.as_ref().map(|ambient_occlusion_input| ambient_occlusion_input.texture)
	}

	//==============================================================================
	/// 모서리 어둠이 직접 빛에 미치는 몫 반환. (원본 getAmbientOcclusionDirectLightingStrength)
	///
	/// # 돌려줌
	/// set_ambient_occlusion_texture 의 둘째 인자. (0 ~ 1, 걸지 않았으면 0)
	//==============================================================================
	pub fn get_ambient_occlusion_direct_lighting_strength(&self) -> f64 {
		self.ambient_occlusion_input.as_ref().map(|ambient_occlusion_input| ambient_occlusion_input.direct_lighting_strength).unwrap_or(0.0)
	}

	//==============================================================================
	/// 기본 프로그램 셋 반환. (생성에서 지어 늘 있다)
	//==============================================================================
	fn read_default_program_set(&self) -> &ToonProgramSet {
		match self.program_set_table.get(&(0, 0, false)) {
			Some(Some(program_set)) => {
				program_set
			}
			_ => {
				unreachable!("기본 프로그램은 생성에서 짓는다")
			}
		}
	}

	//==============================================================================
	/// 몸 프로그램 반환. (기본 프로그램)
	///
	/// # 돌려줌
	/// 몸 프로그램.
	//==============================================================================
	pub fn get_solid_program(&self) -> &ShaderProgram {
		// 기본 칸은 머티리얼 텍스처가 없어 모든 갈래를 켠 몸이 샘플러 한도 안이라 늘 짓는다.
		&self.read_default_program_set().solid.as_ref().expect("기본 칸은 몸을 늘 짓는다").program
	}

	//==============================================================================
	/// 바깥선 프로그램 반환. (기본 프로그램)
	///
	/// # 돌려줌
	/// 바깥선 프로그램.
	//==============================================================================
	pub fn get_outline_program(&self) -> &ShaderProgram {
		&self.read_default_program_set().outline.program
	}

	//==============================================================================
	/// 그림자 깊이 프로그램 반환. (기본 프로그램)
	///
	/// # 돌려줌
	/// 그림자 깊이 프로그램.
	//==============================================================================
	pub fn get_depth_program(&self) -> &ShaderProgram {
		&self.read_default_program_set().depth.program
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::base::vector3::Vector3;

	//==============================================================================
	/// 모형을 짓다 버퍼나 버텍스 어레이에서 실패하면 그때까지 지은 GL 객체를 모두 지우고 None. (몸, 뼈대, UV, 바깥선, 바깥선 뼈대가 다 있는 모형, 가짜 GL)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	#[test]
	fn failed_mesh_creation_deletes_created_objects() {
		use crate::core::imagetexturecache::fake_gl::{self, FakeGlObject};
		let arrays = ToonMeshArrays {
			vertex_data: vec![0.0; VERTEX_FLOAT_COUNT * 3],
			index_data: vec![0, 1, 2],
			outline_vertex_data: vec![0.0; 9],
			outline_index_data: vec![0, 1, 2],
			skin_data: vec![0.0; SKIN_FLOAT_COUNT * 3],
			outline_skin_data: vec![0.0; SKIN_FLOAT_COUNT * 3],
			uv_data: vec![0.0; 6],
			..ToonMeshArrays::default()
		};
		// 다 지으면 버퍼 일곱(인스턴스, 몸, 뼈대, UV, 몸 번호, 바깥선, 바깥선 뼈대, 바깥선 번호 가운데 인스턴스 뺀 것은 buffer_list)과 버텍스 어레이 둘.
		let gl = fake_gl::create_context();
		let mesh = ToonRenderer::create_mesh_objects(crate::GlContext::from_context(&gl), &arrays).expect("mesh");
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Buffer), 8);
		assert_eq!(fake_gl::get_live_count(FakeGlObject::VertexArray), 2);
		assert_eq!(mesh.buffer_list.len(), 7);
		assert!(mesh.outline_vertex_array.is_some());
		for success_count in 0..8 {
			let gl = fake_gl::create_context();
			fake_gl::fail_after(FakeGlObject::Buffer, success_count);
			assert!(ToonRenderer::create_mesh_objects(crate::GlContext::from_context(&gl), &arrays).is_none());
			assert_eq!(fake_gl::get_live_count(FakeGlObject::Buffer), 0);
			assert_eq!(fake_gl::get_live_count(FakeGlObject::VertexArray), 0);
		}
		for success_count in 0..2 {
			let gl = fake_gl::create_context();
			fake_gl::fail_after(FakeGlObject::VertexArray, success_count);
			assert!(ToonRenderer::create_mesh_objects(crate::GlContext::from_context(&gl), &arrays).is_none());
			assert_eq!(fake_gl::get_live_count(FakeGlObject::Buffer), 0);
			assert_eq!(fake_gl::get_live_count(FakeGlObject::VertexArray), 0);
		}
	}

	//==============================================================================
	/// 해 그림자 치우침 셈이 원본 readShadowBias 와 비트까지 같다. (직교 빛 행렬, 돌린 빛 행렬, 값은 원본을 node 로 돌려 얻음)
	//==============================================================================
	#[test]
	fn shadow_bias_matches_original() {
		let orthographic_matrix = Matrix4::create_orthographic(-40.0, 40.0, -40.0, 40.0, 1.0, 100.0);
		assert_eq!(read_shadow_bias(&orthographic_matrix, 512, 1.0, 1.0, read_shadow_filter_radius(ShadowFilter::Pcf3x3)), [0.002367424204942037, 0.2343749965075404, 0.003945707008236728, 10.0]);
		assert_eq!(read_shadow_bias(&orthographic_matrix, 2048, 0.5, 2.0, read_shadow_filter_radius(ShadowFilter::Pcf3x3)), [0.00029592802561775465, 0.1171874982537702, 0.000986426752059182, 10.0]);
		let mut light_matrix = Matrix4::create_orthographic(-8.0, 8.0, -8.0, 8.0, 1.0, 100.0);
		light_matrix.multiply(&Matrix4::create_look_at(Vector3::create(5.0, 50.0, 15.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)));
		assert_eq!(read_shadow_bias(&light_matrix, 2048, 1.0, 1.0, read_shadow_filter_radius(ShadowFilter::Pcf3x3)), [0.00011837121009714387, 0.011718749747447212, 0.00019728535016190642, 10.0]);
	}

	//==============================================================================
	/// 모형 행렬의 가장 큰 크기가 원본 readMaximumScale(Math.hypot)과 비트까지 같다. (제곱 합의 제곱근과 끝자리가 갈리는 축, 값은 원본을 node 로 돌려 얻음)
	//==============================================================================
	#[test]
	fn maximum_scale_matches_original_hypot() {
		let mut matrix = Matrix4::create_identity();
		matrix.elements[0] = -1.630171298980713;
		matrix.elements[1] = 0.8789288401603699;
		matrix.elements[2] = -0.4209398627281189;
		assert_eq!(read_maximum_scale(&matrix), 1.8992537318956846);
	}

	//==============================================================================
	/// 카메라 기울임을 되돌리는 각과 껍데기 바깥선에 곱할 해의 색 보기. (기운 카메라, 바로 아래를 볼 때 0, 세기 1 이상이면 세기로 나눔)
	//==============================================================================
	#[test]
	fn camera_roll_matches_tilted_camera() {
		let roll = 0.3f64;
		let rotation = [roll.cos(), -roll.sin(), 0.0, roll.sin(), roll.cos(), 0.0, 0.0, 0.0, 1.0].map(|value: f64| value as f32);
		assert!((read_camera_roll(&rotation, false) + roll).abs() < 0.0001);
		assert!(read_camera_roll(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], false).abs() < 0.0001);
		assert_eq!(read_camera_roll(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0], false), 0.0);
		let outline_color = read_outline_light_color([2.0, 2.0, 2.0]);
		assert!((outline_color[0] - 1.0).abs() < 0.0001);
		assert_eq!(read_outline_light_color([0.5, 0.4, 0.3]), [0.5, 0.4, 0.3]);
	}

	//==============================================================================
	/// UV 와 2 번 UV 를 점마다 넷으로 섞고, 2 번 UV 가 없으면 둘 그대로인지.
	//==============================================================================
	#[test]
	fn uv_data_mixes_second_uv() {
		let uv_data = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0];
		let uv1_data = [0.5, 0.5, 0.6, 0.5, 0.6, 0.6];
		let data = read_uv_data(&uv_data, Some(&uv1_data), 3);
		assert_eq!(data.len(), 12);
		assert_eq!(data[2], 0.5);
		assert_eq!(data[7], 0.5);
		assert_eq!(read_uv_data(&uv_data, None, 2), vec![0.0, 0.0, 1.0, 0.0]);
	}

	//==============================================================================
	/// 절두체가 가운데 구는 남기고 카메라 뒤와 옆으로 먼 구는 거르는지.
	//==============================================================================
	#[test]
	fn frustum_keeps_center_and_drops_behind() {
		let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let mut view_projection_matrix = Matrix4::create_perspective(0.8, 1.0, 0.1, 100.0);
		view_projection_matrix.multiply(&view_matrix);
		let planes = extract_frustum_planes(&view_projection_matrix);
		let is_inside = |point: [f64; 3], radius: f64| planes.iter().all(|plane| plane[0] * point[0] + plane[1] * point[1] + plane[2] * point[2] + plane[3] >= -radius);
		assert!(is_inside([0.0, 0.0, 0.0], 1.0));
		assert!(!is_inside([0.0, 0.0, 20.0], 1.0));
		assert!(!is_inside([50.0, 0.0, 0.0], 1.0));
		assert!(is_inside([5.0, 0.0, 0.0], 2.0));
	}

	//==============================================================================
	/// 보기와 투영에서 눈의 자리, 거울에 비친 것, 직교의 보는 방향을 읽는지.
	//==============================================================================
	#[test]
	fn frame_camera_reads_eye_and_mirror() {
		let eye = Vector3::create(1.0, 2.0, 8.0);
		let view_matrix = Matrix4::create_look_at(eye, Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let mut view_projection_matrix = Matrix4::create_perspective(0.8, 1.5, 0.1, 100.0);
		view_projection_matrix.multiply(&view_matrix);
		let frame_camera = read_frame_camera(&view_projection_matrix);
		assert!(!frame_camera.is_mirrored);
		assert!((frame_camera.position[0] - 1.0).abs() < 1e-3 && (frame_camera.position[1] - 2.0).abs() < 1e-3 && (frame_camera.position[2] - 8.0).abs() < 1e-3);
		assert_eq!(frame_camera.position[3], 1.0);
		let mut mirrored_matrix = view_projection_matrix;
		mirrored_matrix.multiply(&create_reflection_matrix([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
		assert!(read_frame_camera(&mirrored_matrix).is_mirrored);
		let mut orthographic_matrix = Matrix4::create_identity();
		orthographic_matrix.elements[10] = -1.0;
		let orthographic_camera = read_frame_camera(&orthographic_matrix);
		assert_eq!(orthographic_camera.position[3], 0.0);
		assert!((orthographic_camera.forward[2] + 1.0).abs() < 1e-6);
	}

	//==============================================================================
	/// 평면에 비친 행렬의 행렬식이 음수이고 점을 평면 건너로 옮기는지.
	//==============================================================================
	#[test]
	fn reflection_matrix_flips_winding() {
		let reflection_matrix = create_reflection_matrix([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]);
		assert!(read_matrix_determinant(&reflection_matrix) < 0.0);
		let point = reflection_matrix.transform_point(0.5, 3.0, -2.0);
		assert!((point.x - 0.5).abs() < 1e-6 && (point.y + 1.0).abs() < 1e-6 && (point.z + 2.0).abs() < 1e-6);
	}

	//==============================================================================
	/// 머티리얼 조각과 인스턴스 꼴의 어트리뷰트가 소스와 어트리뷰트 자리에 들어가는지.
	//==============================================================================
	#[test]
	fn material_sources_insert_chunks_and_instance_attributes() {
		let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("test"), uniform_chunk: String::from("uniform float markValue;\n"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) {\n\tsurface.alpha *= markValue;\n}\n"), ..ToonMaterialChunks::default() });
		let instance_layout = ToonInstanceLayout::new(&[("instanceOffset", 3)]).unwrap();
		let sources = compose_toon_program_sources(Some(&material), Some(&instance_layout), false, ColorSpace::Gamma, &[], false);
		assert!(sources.solid_fragment_shader.contains("uniform float markValue;"));
		assert!(sources.solid_fragment_shader.contains("surface.alpha *= markValue;"));
		assert!(sources.solid_fragment_shader.contains(DEFAULT_LIGHT_CHUNK));
		assert!(sources.solid_vertex_shader.contains("in vec3 instanceOffset;"));
		assert!(sources.depth_vertex_shader.contains(DEFAULT_VERTEX_CHUNK));
		assert!(sources.attribute_locations.contains(&(String::from("instanceOffset"), 13)));
		let default_sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		assert!(default_sources.solid_fragment_shader.contains(DEFAULT_SURFACE_CHUNK));
		assert_eq!(default_sources.attribute_locations.len(), TOON_ATTRIBUTE_LOCATIONS.len());
	}
	//==============================================================================
	/// 기능 갈래를 지운 소스는 TOON_NO_* 정의가 머리에 붙고, 갈래를 지우지 않으면 기본 소스와 같고, 모르는 이름은 패닉하고, 기능 갈래 글과 이름 목록은 원본과 글자까지 같다.
	//==============================================================================
	#[test]
	fn disabled_features_define_toon_no_and_match_original() {
		let default_sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		assert!(!default_sources.solid_fragment_shader.contains("#define TOON_NO_"));
		assert!(default_sources.solid_fragment_shader.contains("#define TOON_USES_BASE_TEXTURE (textureEnabled.x > 0.5)"));
		let reduced_sources = compose_toon_program_sources(None, None, true, ColorSpace::Linear, &["matcap", "shadow"], false);
		assert!(reduced_sources.solid_fragment_shader.starts_with("#version 300 es\n#define VANILLA_COLOR_SPACE_LINEAR 1\n#define TOON_AMBIENT_OCCLUSION\n#define TOON_NO_MATCAP\n#define TOON_NO_SHADOW\n"));
		assert_eq!(reduced_sources.solid_vertex_shader, compose_toon_program_sources(None, None, true, ColorSpace::Linear, &[], false).solid_vertex_shader);
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 기능 갈래 글자 견주기는 건너뜀)");
			return;
		};
		let start = original.find("const SOLID_FEATURE_CHUNK = `").expect("원본 기능 갈래 글") + "const SOLID_FEATURE_CHUNK = `".len();
		let chunk = &original[start..start + original[start..].find("`;").expect("원본 기능 갈래 글 끝")];
		assert_eq!(chunk, solid_feature_chunk!());
		let list_start = original.find("const TOON_FEATURE_DEFINE_LIST = [").expect("원본 이름 목록") + "const TOON_FEATURE_DEFINE_LIST = [".len();
		let list_text = &original[list_start..list_start + original[list_start..].find("];").expect("원본 이름 목록 끝")];
		let original_names: Vec<String> = list_text.split(',').map(|name| name.trim().trim_matches('"').to_string()).collect();
		assert_eq!(original_names, TOON_FEATURE_DEFINE_LIST.iter().map(|name| name.to_string()).collect::<Vec<String>>());
		let table_start = original.find("const TOON_FEATURE_DEFINE_TABLE = { ").expect("원본 정의 표") + "const TOON_FEATURE_DEFINE_TABLE = { ".len();
		let table_text = &original[table_start..table_start + original[table_start..].find(" };").expect("원본 정의 표 끝")];
		let rust_table: Vec<String> = TOON_FEATURE_DEFINE_TABLE.iter().map(|(name, define)| format!("{}: \"{}\"", name, define)).collect();
		assert_eq!(table_text, rust_table.join(", "));
		// 두 낱말의 이름 목록도 원본과 글자까지 같고, 둘을 합치면 지울 갈래 이름 전부다.
		for (head, rust_list) in [("const TOON_DRAW_FEATURE_LIST = [", TOON_DRAW_FEATURE_LIST.to_vec()), ("const TOON_LIGHT_FEATURE_LIST = [", TOON_LIGHT_FEATURE_LIST.to_vec())] {
			let word_start = original.find(head).expect("원본 낱말 이름 목록") + head.len();
			let word_text = &original[word_start..word_start + original[word_start..].find("];").expect("원본 낱말 이름 목록 끝")];
			let word_names: Vec<String> = word_text.split(',').map(|name| name.trim().trim_matches('"').to_string()).collect();
			assert_eq!(word_names, rust_list.iter().map(|name| name.to_string()).collect::<Vec<String>>());
		}
		let mut word_names: Vec<&str> = TOON_DRAW_FEATURE_LIST.iter().chain(TOON_LIGHT_FEATURE_LIST.iter()).copied().collect();
		let mut define_names: Vec<&str> = TOON_FEATURE_DEFINE_LIST.to_vec();
		word_names.sort();
		define_names.sort();
		assert_eq!(word_names, define_names);
		assert_eq!(TOON_DRAW_FEATURE_ALL, (1 << TOON_DRAW_FEATURE_LIST.len()) - 1);
		assert_eq!(TOON_LIGHT_FEATURE_ALL, (1 << TOON_LIGHT_FEATURE_LIST.len()) - 1);
		assert!(TOON_DRAW_FEATURE_MORPH > TOON_DRAW_FEATURE_ALL);
		// 지울 갈래는 낱말과 상관없이 예전 차례다. (셰이더 글이 바이트까지 같다)
		assert_eq!(ToonRenderer::read_disabled_features(TOON_DRAW_FEATURE_ALL ^ TOON_DRAW_FEATURE_SHADOW, TOON_LIGHT_FEATURE_ALL ^ TOON_LIGHT_FEATURE_RIM), vec!["rim", "shadow"]);
		assert_eq!(ToonRenderer::read_disabled_features(0, 0), TOON_FEATURE_DEFINE_LIST.to_vec());
		assert!(ToonRenderer::read_disabled_features(TOON_DRAW_FEATURE_ALL | TOON_DRAW_FEATURE_MORPH, TOON_LIGHT_FEATURE_ALL).is_empty());
	}

	//==============================================================================
	/// 알파 시험 그림자 깊이 셰이더와 재질 블록 선언은 원본과 글자까지 같다. 알파 시험 소스는 알파 시험 없는 깊이 소스와 다르고, 알파 시험 없는 깊이 소스에는 discard 가 없다.
	//==============================================================================
	#[test]
	fn depth_alpha_test_shaders_match_original() {
		let sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		assert!(sources.depth_alpha_test_fragment_shader.contains("discard"));
		assert!(!sources.depth_fragment_shader.contains("discard"));
		assert_ne!(sources.depth_alpha_test_vertex_shader, sources.depth_vertex_shader);
		assert!(sources.depth_alpha_test_fragment_shader.contains(material_block_chunk!()));
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 알파 시험 그림자 깊이 글자 견주기는 건너뜀)");
			return;
		};
		let read_template = |head: &str| -> Option<String> {
			let start = original.find(head)? + head.len();
			Some(original[start..start + original[start..].find("`;")?].to_string())
		};
		let Some(material_block) = read_template("const MATERIAL_BLOCK_CHUNK = `") else {
			println!("(원본이 알파 시험 그림자 깊이보다 옛 판이라 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(material_block, material_block_chunk!());
		assert_eq!(read_template("const DEPTH_ALPHA_TEST_VERTEX_BODY = `").expect("원본 알파 시험 정점 글"), DEPTH_ALPHA_TEST_VERTEX_BODY);
		let fragment = read_template("const DEPTH_ALPHA_TEST_FRAGMENT_SHADER = `").expect("원본 알파 시험 조각 글").replace("${MATERIAL_BLOCK_CHUNK}", &material_block);
		assert_eq!(fragment, DEPTH_ALPHA_TEST_FRAGMENT_SHADER);
	}

	//==============================================================================
	/// 모르는 기능 갈래 이름은 패닉한다. (원본은 던진다)
	//==============================================================================
	#[test]
	#[should_panic(expected = "unknown toon shader feature")]
	fn unknown_disabled_feature_panics() {
		compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &["noSuchFeature"], false);
	}

	//==============================================================================
	/// 프레임 값은 프레임 블록 ToonFrame(std140, 176 float)으로만 올린다. 세 프로그램의 정점 셰이더와 몸, 바깥선 조각 셰이더가 같은 선언을 쓰고, 선언은 원본과 글자까지 같다. (원본 jsubo 의 FRAME_BLOCK_CHUNK)
	//==============================================================================
	#[test]
	fn frame_values_are_declared_in_frame_block_like_original() {
		let sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		let block_head = "layout(std140) uniform ToonFrame {\n\tmat4 viewProjectionMatrix;\n\tmat4 lightViewProjectionMatrix;\n";
		for source in [&sources.solid_vertex_shader, &sources.solid_fragment_shader, &sources.outline_vertex_shader, &sources.outline_fragment_shader, &sources.depth_vertex_shader] {
			assert!(source.contains(block_head));
		}
		assert!(!sources.depth_fragment_shader.contains("ToonFrame"));
		for name in ["viewProjectionMatrix", "cameraPosition", "cameraForward", "hdrOutput", "viewRotation", "outlineDistanceScale", "outlineFadeDistance", "shadowEnabled", "shadowStrength", "shadowTexelSize", "shadowBias", "lightViewProjectionMatrix", "cameraRoll", "localShadowAtlas", "pointLightShadowSlots"] {
			for source in [&sources.solid_vertex_shader, &sources.solid_fragment_shader, &sources.outline_vertex_shader, &sources.outline_fragment_shader, &sources.depth_vertex_shader] {
				assert!(!source.lines().any(|line| line.starts_with("uniform ") && line.contains(&format!(" {}", name)) && line.trim_end().ends_with(&format!("{};", name)) ), "{} 는 블록 밖 유니폼이면 안 됨", name);
			}
		}
		let ambient_sources = compose_toon_program_sources(None, None, true, ColorSpace::Gamma, &[], false);
		assert!(!ambient_sources.solid_fragment_shader.contains("uniform vec2 ambientOcclusionOrigin;"));
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 블록 선언 글자 견주기는 건너뜀)");
			return;
		};
		let start = original.find("const FRAME_BLOCK_CHUNK = `").expect("원본 블록") + "const FRAME_BLOCK_CHUNK = `".len();
		let chunk = &original[start..start + original[start..].find("`;").expect("원본 블록 끝")];
		assert_eq!(chunk, FRAME_BLOCK_CHUNK);
		assert!(FRAME_BLOCK_CHUNK.contains("float ambientOcclusionDirectLightingStrength;"));
		assert_eq!(FRAME_BLOCK_FLOAT_COUNT, 176);
		assert_eq!(FRAME_BLOCK_BINDING, 2);
	}
}
