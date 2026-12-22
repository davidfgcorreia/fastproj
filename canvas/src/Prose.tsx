/** Text of an agent, where names of code stand between backticks. */
export function Prose({ text }: { text: string }) {
  return <>{text.split("`").map((part, index) => (index % 2 === 1 ? <code key={index} className="name">{part}</code> : part))}</>;
}
