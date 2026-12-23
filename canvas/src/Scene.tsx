import type { ReactNode } from "react";

/*
 * A small picture for each page, of what happens there. All of them are made of the blocks of the map:
 * a page is blue, a component teal, an endpoint violet and a table magenta, everywhere in the app.
 */
type Kind = "page" | "component" | "endpoint" | "table";
const Box = ({ x, y, w = 46, h = 30, kind, isPlanned }: { x: number; y: number; w?: number; h?: number; kind?: Kind; isPlanned?: boolean }) => (
  <g data-kind={kind} className={isPlanned ? "box planned" : "box"}>
    <rect x={x} y={y} width={w} height={h} rx="6" />
    <path d={`M${x + 8} ${y + 10}h${w * 0.45}M${x + 8} ${y + 17}h${w * 0.28}`} />
  </g>
);
const Screen = ({ x, y, w = 86, h = 58, children }: { x: number; y: number; w?: number; h?: number; children?: ReactNode }) => (
  <g className="screen"><rect x={x} y={y} width={w} height={h} rx="6" /><path d={`M${x} ${y + 12}h${w}`} /><circle cx={x + 7} cy={y + 6} r="1.6" /><circle cx={x + 13} cy={y + 6} r="1.6" />{children}</g>
);
const Tick = ({ x, y }: { x: number; y: number }) => <g className="tick"><circle cx={x} cy={y} r="9" /><path d={`m${x - 4} ${y}l3 3 5.500-6`} /></g>;
const Cross = ({ x, y }: { x: number; y: number }) => <g className="cross"><circle cx={x} cy={y} r="9" /><path d={`m${x - 3} ${y - 3}l6 6m0-6-6 6`} /></g>;

const SCENES = {
  map: <>
    <path className="flow" d="M66 35h24M136 35h24M206 35h16M66 85h24M136 85h24M206 85h16" />
    <Box x={20} y={20} kind="page" /><Box x={90} y={20} kind="component" /><Box x={160} y={20} kind="endpoint" /><Box x={222} y={20} w={28} kind="table" />
    <Box x={20} y={70} kind="page" /><Box x={90} y={70} kind="component" /><Box x={160} y={70} kind="endpoint" /><Box x={222} y={70} w={28} kind="table" />
  </>,
  design: <>
    <path className="flow late" d="M76 60h30M152 60h30" />
    <Box x={30} y={45} kind="page" /><Box x={106} y={45} kind="component" isPlanned /><Box x={182} y={45} kind="endpoint" isPlanned />
    <path className="pen" d="m150 34 4-15 9 5z" /><path className="note" d="M106 92h70M106 101h44" />
  </>,
  build: <>
    <Screen x={92} y={26} w={86} h={68} />
    <g className="lines"><path d="M102 50h40" /><path d="M102 60h58" /><path d="M102 70h30" /><path d="M102 80h48" /></g>
    <circle className="agent" cx="56" cy="60" r="13" /><path className="face" d="M51 58v3M61 58v3" /><path className="flow" d="M70 60h20" /><Tick x={204} y={60} />
  </>,
  review: <>
    <Screen x={24} y={30} /><Screen x={160} y={30}><rect className="new" x={168} y={52} width="42" height="10" rx="3" /><path d="M168 72h58" /></Screen>
    <path className="flow" d="M116 59h38" /><path d="M32 54h40M32 64h58M32 74h30" className="note" /><Tick x={244} y={88} />
  </>,
  ways: <>
    <path className="flow" d="M62 60h20c14 0 10-34 26-34h20M62 60h66M62 60h20c14 0 10 34 26 34h20" />
    <Box x={16} y={45} kind="page" /><Box x={128} y={11} w={58} kind="component" isPlanned /><Box x={128} y={45} w={58} kind="component" /><Box x={128} y={79} w={58} kind="component" isPlanned /><Tick x={206} y={60} />
  </>,
  speed: <>
    <path className="axis" d="M24 96h222" /><path className="curve" d="M30 78 62 74 94 76 126 72 158 38 190 41 222 36" />
    {[[30, 78], [62, 74], [94, 76], [126, 72], [190, 41], [222, 36]].map(([x, y]) => <circle key={x} className="dot" cx={x} cy={y} r="3.500" />)}
    <circle className="dot bad" cx="158" cy="38" r="6" /><path className="note" d="M158 50v40" />
  </>,
  proofs: <>
    <g className="grid">{Array.from({ length: 65 }, (_, index) => <circle key={index} cx={26 + (index % 13) * 12} cy={36 + Math.floor(index / 13) * 12} r="3" style={{ animationDelay: `${(index % 13) * 45}ms` }} />)}</g>
    <path className="shield" d="M222 28 200 37v17c0 14 9 24 22 30 13-6 22-16 22-30V37z" /><path className="shield-tick" d="m212 55 7 7 13-14" />
  </>,
  net: <>
    <path className="flow" d="M62 60h38M166 60h38" /><path className="flow wrong" d="M118 86c0 22-78 26-78-6" />
    <Box x={16} y={45} kind="component" /><path className="shield" d="M133 24 106 35v21c0 17 11 29 27 36 16-7 27-19 27-36V35z" /><path className="shield-tick" d="m121 57 9 9 16-17" />
    <Box x={204} y={45} kind="page" /><Tick x={250} y={45} /><Cross x={80} y={103} />
  </>,
  rules: <>
    <path className="flow" d="M72 40h40M158 40h40" /><path className="flow wrong" d="M50 58c0 46 170 46 170 4" />
    <Box x={26} y={25} kind="page" /><Box x={112} y={25} kind="endpoint" /><Box x={198} y={25} kind="table" /><Cross x={135} y={91} />
  </>,
  setup: <>
    <g className="terminal"><rect x={24} y={28} width="96" height="64" rx="7" /><path d="m34 44 7 6-7 6M48 57h20M34 72h46" /></g>
    <path className="flow" d="M126 60h28" /><Screen x={160} y={28} w={88} h={64}><rect className="new" x={170} y={50} width="30" height="32" rx="3" /><path d="M208 54h30M208 63h22M208 72h26" /></Screen>
  </>,
  health: <>
    {[[24, 22, 62, 44, 0], [92, 22, 40, 44, 1], [138, 22, 52, 28, 0], [138, 56, 52, 42, 2], [196, 22, 50, 48, 0], [24, 72, 44, 26, 0], [74, 72, 58, 26, 1], [196, 76, 50, 22, 0]].map(([x, y, w, h, heat]) => <rect key={`${x} ${y}`} className="tile" data-heat={heat} x={x} y={y} width={w} height={h} rx="5" />)}
  </>,
} satisfies Record<string, ReactNode>;
export type SceneName = keyof typeof SCENES;

export const Scene = ({ name }: { name: SceneName }) => <svg className="scene" viewBox="0 0 270 120" aria-hidden="true">{SCENES[name]}</svg>;
