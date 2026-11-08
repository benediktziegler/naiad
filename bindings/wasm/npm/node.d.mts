// Types of the Node entry: the same API as the web build.
export {
  render,
  detect,
  upstreamMermaidVersion,
  version,
  type Options,
  type Range,
  type Diagnostic,
  type NaiadError,
} from "./node/naiad.js";

/** A no-op in Node, where the module is ready on import. */
export default function init(_?: unknown): Promise<void>;
/** A no-op in Node, where the module is ready on import. */
export function initSync(_?: unknown): void;
