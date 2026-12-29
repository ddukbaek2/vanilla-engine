#version 300 es
precision highp float;
// 정점과 다른 차례로 받는다. 읽지 않는 것(undeclaredInVertex)은 정점에 없어도 된다.
flat in int number;
in vec4 undeclaredInVertex;
in vec2 uvList[2];
in float neverWritten;
in mat3 frame;
uniform sampler2D unusedTexture;
uniform highp usampler2D seedTexture;
uniform highp sampler2DShadow shadowTexture;
uniform float weights[4];
out vec4 outputColor;
void main() {
	if (neverWritten > weights[2]) {
		discard;
	}
	outputColor = vec4(frame[0], texture(shadowTexture, vec3(uvList[0], 0.5))) + vec4(texelFetch(seedTexture, ivec2(uvList[1]), 0)) * float(number);
}
