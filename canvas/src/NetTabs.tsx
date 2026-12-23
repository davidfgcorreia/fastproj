import { go } from "./route";

const TABS = [["net", "Overview"], ["rules", "Rules"], ["promises", "Proofs"]] as const;

/** The three parts of the safety net. */
export const NetTabs = ({ at }: { at: (typeof TABS)[number][0] }) => (
  <p><span className="switch" role="group" aria-label="Safety net">{TABS.map(([type, name]) => (
    <button key={type} aria-pressed={type === at} onClick={() => go({ type })}>{name}</button>
  ))}</span></p>
);
