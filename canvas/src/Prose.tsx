/** Text of an agent, where names of code stand between backticks and what matters between stars. */
export function Prose({ text }: { text: string }) {
  return <>{text.split("`").map((part, index) => (index % 2 === 1
    ? <code key={index} className="name">{part}</code>
    : part.split(/\*\*(\S(?:[^*]*\S)?)\*\*/).map((piece, place) => (place % 2 === 1 ? <b key={`${index} ${place}`}>{piece}</b> : piece))))}</>;
}
