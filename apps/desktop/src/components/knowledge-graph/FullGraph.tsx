import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Minus, Plus } from "lucide-react";
import {
  BufferAttribute, BufferGeometry, Color, LineSegments,
  Matrix4, OrthographicCamera, Points, Scene, ShaderMaterial, Vector3, WebGLRenderer,
} from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { kbSummaries } from "../../api";
import { useThemeContext } from "../../theme/ThemeProvider";
import type { KnowledgeSummary } from "../../types";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import type { FullGraphData } from "./fullGraphData";
import { createGraphPicker } from "./graphPicking";

interface Props {
  query: string;
  visible: boolean;
  colors: Record<string, string>;
  onSelect?: (entry: KnowledgeSummary) => void;
  onTag: (tag: string) => void;
  onExit: () => void;
}

interface Model extends FullGraphData { entries: KnowledgeSummary[] }

export default function FullGraph({ query, visible, colors, onSelect, onTag, onExit }: Props) {
  const { t } = useTranslation();
  const { activeIsDark } = useThemeContext();
  const host = useRef<HTMLDivElement>(null);
  const label = useRef<HTMLDivElement>(null);
  const [model, setModel] = useState<Model>();
  const [failed, setFailed] = useState(false);
  const [zoom, setZoom] = useState(100);
  const changeZoom = useRef<(factor: number) => void>(() => {});
  const activate = useRef<(index: number) => void>(() => {});
  activate.current = i => {
    if (!model) return;
    if (i < model.entries.length) onSelect?.(model.entries[i]);
    else onTag(model.tags[i - model.entries.length]);
  };

  useEffect(() => {
    if (!visible || model || failed) return;
    let active = true;
    let worker: Worker | undefined;
    const fail = () => { if (active) setFailed(true); };
    void kbSummaries(query, 0, true).then(result => {
      if (!active) return;
      if (!result.entries.length || result.entries.length !== result.total) return fail();
      worker = new Worker(new URL("./fullGraph.worker.ts", import.meta.url), { type: "module" });
      worker.onmessage = ({ data }: MessageEvent<FullGraphData>) => {
        if (active) setModel({ ...data, entries: result.entries });
      };
      worker.onerror = fail;
      worker.postMessage(result.entries.map(({ tags }) => ({ tags })));
    }).catch(fail);
    return () => { active = false; worker?.terminate(); };
  }, [query, visible, model, failed]);

  useEffect(() => {
    const el = host.current;
    const tip = label.current;
    if (!el || !tip || !model || failed) return;
    const { positions, edges, entries, tags, offsets, neighbors } = model;
    let renderer: WebGLRenderer;
    try {
      renderer = new WebGLRenderer({ alpha: true, antialias: false, powerPreference: "high-performance" });
    } catch {
      setFailed(true);
      return;
    }
    const canvas = renderer.domElement;
    el.append(canvas);
    const scene = new Scene();
    const camera = new OrthographicCamera(-1, 1, 1, -1, 0.01, 30);
    camera.position.z = 4;
    const controls = new OrbitControls(camera, canvas);
    controls.minZoom = 0.25;
    controls.maxZoom = 32;
    controls.zoomToCursor = true;
    const count = positions.length / 3;
    const rgb = new Float32Array(positions.length);
    const palette = new Map(Object.entries(colors).map(([key, hex]) => [key, new Color(hex)]));
    const tagColor = new Color(activeIsDark ? "#cbd5e1" : "#64748b");
    for (let i = 0; i < count; i++) {
      const color = i < entries.length ? palette.get(entries[i].kind) : tagColor;
      (color ?? tagColor).toArray(rgb, 3 * i);
    }
    const coords = new BufferAttribute(positions, 3);
    const emphasis = new BufferAttribute(new Float32Array(count), 1);
    const points = new BufferGeometry().setAttribute("position", coords)
      .setAttribute("color", new BufferAttribute(rgb, 3)).setAttribute("emphasis", emphasis);
    const lines = new BufferGeometry().setAttribute("position", coords).setAttribute("emphasis", emphasis)
      .setIndex(new BufferAttribute(edges, 1));
    const focusing = { value: false };
    const pointMaterial = new ShaderMaterial({
      vertexColors: true, transparent: true,
      uniforms: { size: { value: 1 }, entryCount: { value: entries.length }, focusing },
      vertexShader: `
        uniform float size;
        uniform int entryCount;
        uniform bool focusing;
        attribute float emphasis;
        varying vec4 tint;
        void main() {
          tint = vec4(color, focusing && emphasis == 0. ? .22 : 1.);
          gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.);
          gl_PointSize = size * (gl_VertexID < entryCount ? 1. : .55) + emphasis * 4.;
        }`,
      fragmentShader: `
        varying vec4 tint;
        void main() {
          if (distance(gl_PointCoord, vec2(.5)) > .5) discard;
          gl_FragColor = tint;
          #include <colorspace_fragment>
        }`,
    });
    const lineMaterial = new ShaderMaterial({
      transparent: true, depthWrite: false,
      uniforms: {
        focusing, tint: { value: new Color(activeIsDark ? "#718096" : "#94a3b8") },
        opacity: { value: Math.max(0.008, Math.min(0.32, 600 / Math.max(edges.length / 2, 1))) },
      },
      vertexShader: `
        attribute float emphasis;
        varying float weight;
        void main() {
          weight = emphasis;
          gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.);
        }`,
      fragmentShader: `
        uniform vec3 tint;
        uniform float opacity;
        uniform bool focusing;
        varying float weight;
        void main() {
          gl_FragColor = vec4(tint, focusing ? (weight >= 1. ? .9 : .002) : opacity);
          #include <colorspace_fragment>
        }`,
    });
    const cloud = new Points(points, pointMaterial);
    cloud.renderOrder = 1;
    scene.add(cloud, new LineSegments(lines, lineMaterial));
    let frame = 0, hover = 0, selected = -1;
    let highlighted = -1;
    const mark = (id: number, weight: number) => {
      if (id < 0) return;
      emphasis.setX(id, weight * 2);
      for (let i = offsets[id]; i < offsets[id + 1]; i++) emphasis.setX(neighbors[i], weight);
    };
    const highlight = (id: number) => {
      if (id === highlighted) return;
      mark(highlighted, 0);
      mark(id, 1);
      highlighted = id;
      focusing.value = id >= 0;
      emphasis.needsUpdate = true;
      if (!frame) frame = requestAnimationFrame(draw);
    };
    const hide = () => { tip.hidden = true; canvas.style.cursor = ""; highlight(-1); };
    const draw = () => {
      frame = 0;
      if (!el.clientWidth || !el.clientHeight) return;
      pointMaterial.uniforms.size.value = Math.min(10, Math.max(2, 320 / Math.sqrt(count)) * Math.sqrt(camera.zoom)) * renderer.getPixelRatio();
      renderer.render(scene, camera);
      setZoom(Math.round(camera.zoom * 100));
    };
    let projectionDirty = true;
    const schedule = () => {
      projectionDirty = true;
      window.clearTimeout(hover);
      hide();
      if (!frame) frame = requestAnimationFrame(draw);
    };
    const resize = () => {
      const w = el.clientWidth, h = el.clientHeight;
      if (!w || !h) {
        window.clearTimeout(hover);
        hide();
        cancelAnimationFrame(frame);
        frame = 0;
        return;
      }
      const unit = 1.18 / Math.min(w, h);
      camera.right = w * unit;
      camera.left = -camera.right;
      camera.top = h * unit;
      camera.bottom = -camera.top;
      camera.updateProjectionMatrix();
      const ratio = Math.min(window.devicePixelRatio, 1.5);
      if (renderer.getPixelRatio() !== ratio) renderer.setPixelRatio(ratio);
      if (canvas.style.width !== `${w}px` || canvas.style.height !== `${h}px`) renderer.setSize(w, h);
      schedule();
    };
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    controls.addEventListener("change", schedule);
    changeZoom.current = factor => {
      if (!factor) controls.reset();
      else camera.zoom = Math.min(controls.maxZoom, Math.max(controls.minZoom, camera.zoom * factor));
      camera.updateProjectionMatrix();
      schedule();
    };
    // Project into screen space only for picking, never during orbit or zoom.
    const matrix = new Matrix4();
    const v = new Vector3();
    const picker = createGraphPicker(positions);
    const show = (i: number) => {
      if (i < 0) return hide();
      highlight(i);
      v.fromArray(positions, i * 3).project(camera);
      tip.textContent = i < entries.length ? entries[i].title : `#${tags[i - entries.length]}`;
      tip.hidden = false;
      const x = (1 + v.x) * el.clientWidth / 2, y = (1 - v.y) * el.clientHeight / 2;
      tip.style.left = `${Math.max(4, Math.min(x + 8, el.clientWidth - tip.offsetWidth - 4))}px`;
      tip.style.top = `${Math.max(4, Math.min(y + 8, el.clientHeight - tip.offsetHeight - 4))}px`;
      canvas.style.cursor = "pointer";
    };
    const pick = (event: PointerEvent) => {
      const { left, top, width, height } = canvas.getBoundingClientRect();
      if (projectionDirty) {
        camera.updateMatrixWorld();
        matrix.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
        picker.project(matrix.elements, width, height);
        projectionDirty = false;
      }
      return picker.nearest(event.clientX - left, event.clientY - top);
    };
    let down: PointerEvent | undefined;
    canvas.onpointerdown = e => { down = e; window.clearTimeout(hover); hide(); };
    canvas.onpointermove = e => {
      window.clearTimeout(hover);
      if (!e.buttons) hover = window.setTimeout(() => show(pick(e)), 60);
    };
    canvas.onpointerleave = () => { window.clearTimeout(hover); hide(); };
    canvas.onpointerup = e => {
      if (e.button !== 0 || !down || Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) > 4) return;
      selected = pick(e);
      if (selected >= 0) activate.current(selected);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        selected = ((selected < 0 && e.key === "ArrowLeft" ? 0 : selected) + (e.key === "ArrowRight" ? 1 : -1) + count) % count;
        show(selected);
      } else if (selected >= 0 && (e.key === "Enter" || e.key === " ")) {
        e.preventDefault();
        activate.current(selected);
      }
    };
    el.addEventListener("keydown", key);
    const lost = () => setFailed(true);
    canvas.addEventListener("webglcontextlost", lost);
    resize();
    return () => {
      window.clearTimeout(hover);
      hide();
      cancelAnimationFrame(frame);
      observer.disconnect();
      el.removeEventListener("keydown", key);
      canvas.removeEventListener("webglcontextlost", lost);
      controls.removeEventListener("change", schedule);
      controls.dispose();
      points.dispose();
      lines.dispose();
      pointMaterial.dispose();
      lineMaterial.dispose();
      renderer.dispose();
      canvas.remove();
    };
  }, [model, colors, activeIsDark, failed]);

  if (failed) return <div role="alert" className="flex h-full items-center justify-center gap-2 text-sm">
    {t("knowledgeView.graphUnavailable")}
    <Button variant="outline" onClick={onExit}>{t("knowledgeView.groupGraph")}</Button>
  </div>;
  return <div className="relative h-full w-full" data-full-graph>
    <div ref={host} className="absolute inset-0" role="region" aria-label={t("knowledgeView.graphKeyboard")} tabIndex={0} />
    <div ref={label} hidden aria-live="polite" className="pointer-events-none absolute z-10 max-w-[70%] truncate rounded-md bg-elevated-bg px-2 py-1 text-xs text-text-base shadow" />
    {!model ? <div role="status" className="grid h-full place-items-center text-sm text-text-secondary">{t("knowledgeView.loadingGraph")}</div> : <>
      <span className="pointer-events-none absolute bottom-2 left-4 text-xs text-text-secondary">
        {t("knowledgeView.graphSize", { nodes: model.entries.length + model.tags.length, edges: model.edges.length / 2 })}
      </span>
      <div className="absolute right-3 top-3 flex items-center rounded-lg border border-border-theme bg-elevated-bg p-0.5">
        <HoverInfo content={t("knowledgeView.zoomOut")}><Button variant="ghost" size="icon" className="size-7" disabled={zoom <= 25} aria-label={t("knowledgeView.zoomOut")} onClick={() => changeZoom.current(1 / 1.4)}><Minus size={14} /></Button></HoverInfo>
        <Button variant="ghost" size="sm" className="h-7 min-w-12 px-1.5 text-xs tabular-nums" aria-label={t("knowledgeView.resetGraph")} onClick={() => changeZoom.current(0)}>{zoom}%</Button>
        <HoverInfo content={t("knowledgeView.zoomIn")}><Button variant="ghost" size="icon" className="size-7" disabled={zoom >= 3200} aria-label={t("knowledgeView.zoomIn")} onClick={() => changeZoom.current(1.4)}><Plus size={14} /></Button></HoverInfo>
      </div>
    </>}
  </div>;
}
