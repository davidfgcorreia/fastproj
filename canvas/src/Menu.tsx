import { type ReactNode, useId, useRef } from "react";

/** A button that opens something small next to it. */
export function Menu({ label, className = "action", title, children }: { label: ReactNode; className?: string; title?: string; children: ReactNode | ((close: () => void) => ReactNode) }) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = () => menu.current?.hidePopover();
  return (
    <>
      <button ref={button} type="button" className={className} title={title} popoverTarget={id}>{label}</button>
      <div
        id={id} popover="auto" ref={menu} className="more"
        onBeforeToggle={() => {
          const { left = 0, right = 0, bottom = 0 } = button.current?.getBoundingClientRect() ?? {};
          const isRight = left > window.innerWidth / 2;
          Object.assign(menu.current?.style ?? {}, { top: `${bottom + 6}px`, left: isRight ? "auto" : `${left}px`, right: isRight ? `${window.innerWidth - right}px` : "auto" });
        }}
      >{typeof children === "function" ? children(close) : children}</div>
    </>
  );
}
