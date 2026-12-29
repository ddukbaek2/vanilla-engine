// 장치가 스스로 쓰는 셰이더. (네모로 비우기와 옮기기는 quads.rs, 화면 넘기기는 window.rs)
// - 이 글을 고치면 backends/metal/buildownshaders.sh 로 ownshaders.metallib 를 다시 짓는다. 장치는 metallib 를 싣고, 읽지 못하면 이 글을 짓는다.
#include <metal_stdlib>
using namespace metal;

struct QuadValues {
	float4 target;
	float4 source;
	float2 size;
	float depth;
	uint rowTexelCount;
};
struct QuadVertex {
	float4 position [[position]];
	float2 coordinate;
};
vertex QuadVertex quadVertex(uint index [[vertex_id]], constant QuadValues& values [[buffer(0)]]) {
	float2 corner = float2(float(index & 1), float(index >> 1));
	float2 pixel = mix(values.target.xy, values.target.zw, corner);
	QuadVertex output;
	output.position = float4(pixel.x / values.size.x * 2.0 - 1.0, 1.0 - pixel.y / values.size.y * 2.0, values.depth, 1.0);
	output.coordinate = mix(values.source.xy, values.source.zw, corner);
	return output;
}
fragment float4 copyFloat(QuadVertex input [[stage_in]], texture2d<float> source [[texture(0)]], sampler sourceSampler [[sampler(0)]]) {
	return source.sample(sourceSampler, input.coordinate / float2(source.get_width(), source.get_height()), level(0.0));
}
// 멀티샘플 원본의 표본을 평균해 옮긴다. (형식과 크기를 바꾸지 않는 0 ~ 1 색만, 값은 GPU 가 푸는 것과 바이트까지 같다)
fragment float4 copySamples(QuadVertex input [[stage_in]], texture2d_ms<float> source [[texture(0)]]) {
	uint2 texel = uint2(clamp(floor(input.coordinate), 0.0, float2(source.get_width(), source.get_height()) - 1.0));
	uint sampleCount = source.get_num_samples();
	float4 sum = float4(0.0);
	for (uint index = 0; index < sampleCount; ++index) {
		sum += source.read(texel, index);
	}
	// 두 값의 딱 가운데로 떨어진 평균은 GPU 가 푸는 것처럼 위로 보낸다. (더하는 것은 여덟 비트 한 단계의 64 분의 1)
	return sum / float(sampleCount) + 1.0 / 16384.0;
}
fragment uint4 copyInteger(QuadVertex input [[stage_in]], texture2d<uint> source [[texture(0)]]) {
	return source.read(uint2(clamp(floor(input.coordinate), 0.0, float2(source.get_width(), source.get_height()) - 1.0)));
}
struct DepthOutput {
	float depth [[depth(any)]];
};
fragment DepthOutput copyDepth(QuadVertex input [[stage_in]], depth2d<float> source [[texture(0)]]) {
	DepthOutput output;
	output.depth = source.read(uint2(clamp(floor(input.coordinate), 0.0, float2(source.get_width(), source.get_height()) - 1.0)));
	return output;
}
struct StencilOutput {
	uint stencil [[stencil]];
};
fragment StencilOutput copyStencil(QuadVertex input [[stage_in]], const device uchar* source [[buffer(1)]], constant QuadValues& values [[buffer(0)]]) {
	uint2 texel = uint2(max(floor(input.coordinate), 0.0));
	StencilOutput output;
	output.stencil = source[texel.y * values.rowTexelCount + texel.x];
	return output;
}

// 정수인 색 판이 없는 판의 비우기. (정수인 색 판이 있으면 quads.rs 가 글을 지어 쓴다)
struct ClearOutput {
	float4 color0 [[color(0)]];
	float4 color1 [[color(1)]];
	float4 color2 [[color(2)]];
	float4 color3 [[color(3)]];
	float4 color4 [[color(4)]];
	float4 color5 [[color(5)]];
	float4 color6 [[color(6)]];
	float4 color7 [[color(7)]];
};
fragment ClearOutput clearColors(constant float4* colors [[buffer(0)]]) {
	return ClearOutput { colors[0], colors[1], colors[2], colors[3], colors[4], colors[5], colors[6], colors[7] };
}

// 화면을 덮는 삼각형 하나로 화면 텍스처를 옮긴다. (화소마다 그대로 읽는다, 불투명한 창이라 알파는 1 이다)
vertex float4 presentVertex(uint index [[vertex_id]]) {
	return float4(float(index & 1) * 4.0 - 1.0, float(index >> 1) * 4.0 - 1.0, 0.0, 1.0);
}
fragment float4 presentFragment(float4 position [[position]], texture2d<float> screen [[texture(0)]]) {
	return float4(screen.read(uint2(position.xy)).rgb, 1.0);
}
