import { ExternalLink } from "lucide-react";

/** The address when it is one of a website, and otherwise null. */
export function webAddress(value) {
  try {
    const url = new URL(String(value || ""));
    return ["https:", "http:"].includes(url.protocol) ? url.href : null;
  } catch {
    return null;
  }
}

/** A link to another site. It is left out when the address is missing or not a web address. */
export function OutsideLink({ children, href }) {
  const address = webAddress(href);
  return address ? <a className="comb-button" data-small href={address} rel="noreferrer" target="_blank">{children}<ExternalLink aria-hidden="true" size={14} /></a> : null;
}
