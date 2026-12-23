import type { ReactNode } from "react";

const SHAPES = {
  home: <path d="M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-6h-5v6H5a1 1 0 0 1-1-1z" />,
  options: <><path d="M4 7h9M19 7h1M4 17h1M11 17h9" /><circle cx="16" cy="7" r="2.5" /><circle cx="8" cy="17" r="2.5" /></>,
  map: <><rect x="3" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="14" width="7" height="7" rx="1.5" /><path d="M10 6.5h4M17.5 10v4" /></>,
  folder: <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2.5 3h8A1.5 1.5 0 0 1 21 9.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" />,
  review: <><path d="M20 12.5V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h5" /><path d="m14 18 2.5 2.5L21 16M8 9h8M8 13h4" /></>,
  attempts: <><circle cx="5" cy="12" r="2.2" /><path d="M7.2 12H11M11 12c3 0 3-6.5 6.5-6.5M11 12h6.5M11 12c3 0 3 6.5 6.5 6.5" /><circle cx="19.2" cy="5.5" r="1.7" /><circle cx="19.2" cy="12" r="1.7" /><circle cx="19.2" cy="18.5" r="1.7" /></>,
  rules: <><path d="m3.5 6.5 1.5 1.5 3-3M3.5 16.5 5 18l3-3M12 6.5h9M12 16.5h9" /></>,
  health: <path d="M3 12.5h4l2.2-6 4.2 11.5 2.4-5.5H21" />,
  design: <><path d="m4 20 1-4.2L15.8 5a2.2 2.2 0 0 1 3.2 3.2L8.2 19z" /><path d="M13.5 7.3l3.2 3.2M4 7h3M5.500 5.500v3" /></>,
  sparkle: <path d="M12 3.500c.8 4.700 3 7 8 8.500-5 1.500-7.200 3.800-8 8.500-.8-4.700-3-7-8-8.500 5-1.500 7.200-3.800 8-8.500z" />,
  done: <path d="m5 12.5 4.500 4.500L19 7.500" />,
  way: <><circle cx="5.500" cy="18.500" r="2" /><circle cx="18.500" cy="5.500" r="2" /><path d="M7.500 18.500H15a3.200 3.200 0 0 0 0-6.500H9a3.200 3.200 0 0 1 0-6.500h7.500" /></>,
  chat: <path d="M4 5.500h16v11H11l-4.500 3.500v-3.500H4z" />,
  proven: <><path d="M12 3 4.5 6v5.5c0 4.5 3 7.8 7.5 9.5 4.5-1.7 7.5-5 7.5-9.5V6z" /><path d="m8.8 12 2.3 2.3 4.2-4.6" /></>,
  speed: <><path d="M4 18a9 9 0 1 1 16 0" /><path d="m12 15.5 4-5.5" /><circle cx="12" cy="15.5" r="1.4" /></>,
  setup: <><rect x="3" y="4.5" width="18" height="15" rx="2" /><path d="m7 9.5 3 2.5-3 2.5M12.5 15H17" /></>,
  search: <><circle cx="10.5" cy="10.5" r="6.5" /><path d="m15.5 15.5 5 5" /></>,
  previous: <path d="m14.5 6-6 6 6 6" />,
  next: <path d="m9.5 6 6 6-6 6" />,
  play: <path d="M8 5.5v13l10.5-6.5z" fill="currentColor" />,
  pause: <path d="M8.5 6v12M15.5 6v12" />,
  enlarge: <path d="M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7" />,
  bell: <path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15zM10 21h4" />,
  "bell-off": <path d="M6 16.5V11a6 6 0 0 1 9.5-4.9M18 11v5.5l1.5 2H8M10 21h4M4 4l16 16" />,
  added: <path d="M12 5v14M5 12h14" />,
  changed: <path d="m4 20 1-4.5L16 4.5a2.1 2.1 0 0 1 3 3L8.5 18.5z" />,
  removed: <path d="M5 12h14" />,
  busy: <><path d="M20 11a8 8 0 1 0-2.3 6.2" /><path d="M20.5 5.5V11H15" /></>,
  untested: <><circle cx="12" cy="12" r="9" /><path d="M9.5 9.5a2.6 2.6 0 1 1 3.6 2.4c-.8.4-1.1.9-1.1 1.8M12 16.8v.1" /></>,
  unused: <><circle cx="12" cy="12" r="9" /><path d="m5.8 5.8 12.4 12.4" /></>,
  problem: <path d="M12 4 2.8 20h18.4zM12 10v4.5M12 17.2v.1" />,
  reached: <><path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z" /><circle cx="12" cy="12" r="2.8" /></>,
} satisfies Record<string, ReactNode>;
export type IconName = keyof typeof SHAPES;

export const Icon = ({ name }: { name: IconName }) => (
  <svg className="icon" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round">{SHAPES[name]}</svg>
);
