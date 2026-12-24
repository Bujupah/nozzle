import { isDesktop } from "@/lib/backend";

const agent = navigator.userAgent;
const isMac = agent.includes("Mac");

/** The interface reaches up into the title bar there, next to the window buttons. */
export const hasOverlayTitleBar = isDesktop && isMac;

export const REVEAL_LABEL = isMac
  ? "Show in Finder"
  : agent.includes("Windows")
    ? "Show in Explorer"
    : "Show in folder";
