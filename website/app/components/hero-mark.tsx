import { useEffect, useRef } from "react";
import { markColumns, markThickness } from "~/components/logo";
import { cn } from "~/lib/utils";

const vertexShader = `
attribute vec2 position;
void main() { gl_Position = vec4(position, 0.0, 1.0); }`;

const fragmentShader = `
precision highp float;
uniform vec2 size;
uniform mat3 turn;
uniform float dark;

float box(vec2 p, vec2 middle, vec2 halfSize) {
  vec2 d = abs(p - middle) - halfSize;
  return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0);
}
float solid(vec3 p) {
  float d = 1e3;
  ${markColumns
    .map((row, column) => {
      const x = (column - 3.5).toFixed(1);
      const y = (4 - row - markThickness / 2).toFixed(2);
      return `d = min(d, box(p.xy, vec2(${x}, ${y}), vec2(0.501, ${(markThickness / 2).toFixed(2)})));`;
    })
    .join("\n  ")}
  vec2 w = vec2(d, abs(p.z) - 1.1);
  return min(max(w.x, w.y), 0.0) + length(max(w, 0.0));
}
float grain(vec2 p) {
  return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}
void main() {
  vec2 uv = (gl_FragCoord.xy * 2.0 - size) / size.y;
  vec3 origin = turn * vec3(0.0, 0.0, 26.0);
  vec3 ray = turn * normalize(vec3(uv * 7.4, -26.0));
  float t = 18.0;
  float d = 1.0;
  for (int i = 0; i < 56; i++) {
    d = solid(origin + ray * t);
    if (d < 0.004 || t > 34.0) break;
    t += d;
  }
  if (d > 0.02) { gl_FragColor = vec4(0.0); return; }
  vec3 p = origin + ray * t;
  vec2 e = vec2(0.01, 0.0);
  vec3 normal = normalize(vec3(
    solid(p + e.xyy) - solid(p - e.xyy),
    solid(p + e.yxy) - solid(p - e.yxy),
    solid(p + e.yyx) - solid(p - e.yyx)));
  vec3 view = normal * turn;
  float light = 0.1 + 0.36 * max(view.z, 0.0) * smoothstep(9.0, -7.0, p.x - p.y * 0.4)
    + 0.12 * max(view.z, 0.0) + 0.1 * max(view.y, 0.0);
  float dot = step(grain(floor(gl_FragCoord.xy)), light);
  float shade = mix(0.1, 0.42, dot);
  gl_FragColor = vec4(vec3(mix(1.0 - shade * 0.9, shade, dark)), 1.0);
}`;

function createProgram(gl: WebGLRenderingContext) {
  const program = gl.createProgram();
  for (const [type, source] of [
    [gl.VERTEX_SHADER, vertexShader],
    [gl.FRAGMENT_SHADER, fragmentShader],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  return gl.getProgramParameter(program, gl.LINK_STATUS) ? program : null;
}

function rotation(yaw: number, pitch: number, roll: number) {
  const [cy, sy] = [Math.cos(yaw), Math.sin(yaw)];
  const [cx, sx] = [Math.cos(pitch), Math.sin(pitch)];
  const [cz, sz] = [Math.cos(roll), Math.sin(roll)];
  return [
    cy * cz + sy * sx * sz,
    cx * sz,
    -sy * cz + cy * sx * sz,
    -cy * sz + sy * sx * cz,
    cx * cz,
    sy * sz + cy * sx * cz,
    sy * cx,
    -sx,
    cy * cx,
  ];
}

export function HeroMark({ className }: { className?: string }) {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current;
    const gl = canvas?.getContext("webgl", { antialias: false });
    const program = gl && createProgram(gl);
    if (!canvas || !gl || !program) return;

    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(
      gl.ARRAY_BUFFER,
      new Float32Array([-1, -1, 3, -1, -1, 3]),
      gl.STATIC_DRAW,
    );
    gl.enableVertexAttribArray(0);
    gl.bindAttribLocation(program, 0, "position");
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.uniform2f(
      gl.getUniformLocation(program, "size"),
      canvas.width,
      canvas.height,
    );
    const turn = gl.getUniformLocation(program, "turn");
    const dark = gl.getUniformLocation(program, "dark");

    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const pointer = { x: 0, y: 0 };
    const eased = { x: 0, y: 0 };
    let frame = 0;

    function draw(time: number) {
      const seconds = still ? 0 : time / 1000;
      eased.x += (pointer.x - eased.x) * 0.05;
      eased.y += (pointer.y - eased.y) * 0.05;
      const yaw = 0.5 + Math.sin(seconds * 0.45) * 0.3 + eased.x * 0.35;
      const pitch = 0.2 + Math.sin(seconds * 0.33) * 0.1 + eased.y * 0.2;
      gl!.uniformMatrix3fv(turn, false, rotation(-yaw, -pitch, -0.12));
      gl!.uniform1f(
        dark,
        document.documentElement.classList.contains("dark") ? 1 : 0,
      );
      gl!.drawArrays(gl!.TRIANGLES, 0, 3);
    }
    function loop(time: number) {
      draw(time);
      frame = requestAnimationFrame(loop);
    }
    function onPointerMove(event: PointerEvent) {
      pointer.x = (event.clientX / window.innerWidth) * 2 - 1;
      pointer.y = (event.clientY / window.innerHeight) * 2 - 1;
    }

    if (still) {
      draw(0);
      const observer = new MutationObserver(() => draw(0));
      observer.observe(document.documentElement, {
        attributeFilter: ["class"],
      });
      return () => observer.disconnect();
    }

    const visibility = new IntersectionObserver(([entry]) => {
      cancelAnimationFrame(frame);
      if (entry.isIntersecting) frame = requestAnimationFrame(loop);
    });
    visibility.observe(canvas);
    window.addEventListener("pointermove", onPointerMove, { passive: true });
    return () => {
      visibility.disconnect();
      cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", onPointerMove);
    };
  }, []);

  return (
    <canvas
      ref={ref}
      width={720}
      height={720}
      aria-hidden="true"
      className={cn("size-90", className)}
    />
  );
}
