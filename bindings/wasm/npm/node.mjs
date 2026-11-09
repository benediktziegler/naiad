// The Node entry of @naiad/web: the synchronous `nodejs` build, with the web build's API.
// `init` and `initSync` are no-ops, so code written for the browser runs unchanged.
import { createRequire } from "node:module";

const naiad = createRequire(import.meta.url)("./node/naiad.js");

export const render = naiad.render;
export const renderWithWarnings = naiad.renderWithWarnings;
export const renderAscii = naiad.renderAscii;
export const renderAsciiWithWarnings = naiad.renderAsciiWithWarnings;
export const detect = naiad.detect;
export const upstreamMermaidVersion = naiad.upstreamMermaidVersion;
export const version = naiad.version;

/** A no-op in Node, where the module is ready on import. */
export default async function init() {}

/** A no-op in Node, where the module is ready on import. */
export function initSync() {}
