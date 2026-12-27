#version 450
//==============================================================================
// 장치가 스스로 그리는 네모의 정점 셰이더. (quads.frag 의 머리말)
// - 자리는 판의 행으로 센다. 첫 행이 GL 의 아래이고 Vulkan 의 y 는 첫 행이 -1 이라, 네모의 자리를 뒤집지 않고 그대로 쓴다.
//==============================================================================
layout(push_constant) uniform QuadValues {
	// 대상의 네모. (왼쪽, 아래, 오른쪽, 위)
	vec4 targetRect;
	// 원본의 네모. (텍셀)
	vec4 sourceRect;
	vec2 targetSize;
	// 3D 의 밉맵이 읽을 깊이의 자리. (0 ~ 1)
	float depthValue;
	// 스텐실을 옮길 때 볼 비트.
	uint choice;
	vec4 clearColor;
};
layout(location = 0) out vec2 coordinate;

void main() {
	vec2 corner = vec2(float(gl_VertexIndex & 1), float(gl_VertexIndex >> 1));
	vec2 pixel = mix(targetRect.xy, targetRect.zw, corner);
	gl_Position = vec4(pixel / targetSize * 2.0 - 1.0, 0.0, 1.0);
	coordinate = mix(sourceRect.xy, sourceRect.zw, corner);
}
