import { InfoIcon } from "./Icons";

/** A small (i) that reveals a plain-English explanation on hover or focus. */
export function InfoTip({ text }: { text: string }) {
  return (
    <span className="infotip" tabIndex={0} aria-label={text}>
      <InfoIcon />
      <span className="infotip-bubble" role="tooltip">{text}</span>
    </span>
  );
}
