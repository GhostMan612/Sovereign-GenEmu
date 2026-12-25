#version 300 es
// Clean-room subtle CRT scanline shader (Sovereign GenEmu, manifests/assets_manifest.json).
precision mediump float;

uniform sampler2D uTex;
uniform float uScanlines;
uniform float uActiveHeight;

in vec2 vUv;
out vec4 fragColor;

void main() {
    vec4 color = texture(uTex, vUv);
    if (uScanlines > 0.5) {
        float rows = max(uActiveHeight, 224.0);
        float scan = sin(vUv.y * rows * 3.14159265);
        float mask = mix(0.88, 1.0, scan * scan);
        vec2 centered = vUv * 2.0 - 1.0;
        float vignette = clamp(1.0 - dot(centered, centered) * 0.08, 0.86, 1.0);
        color.rgb *= mask * vignette;
    }
    fragColor = color;
}
