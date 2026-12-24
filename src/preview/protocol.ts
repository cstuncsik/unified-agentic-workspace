export const errors = {
  size: "Preview limit reached. Use a smaller document or fewer elements.",
  syntax: "Check the source for invalid syntax or missing closing tags.",
  component: "Export a default React component or define App.",
  import:
    "Only the bundled React and react-dom imports are available. Remove external modules and script URLs.",
  diagram: "Check the Mermaid diagram type and connections. Try a flowchart or sequence diagram.",
  runtime:
    "Preview failed. Check component logic and browser APIs. Only local, synchronous interactions are supported.",
  timeout: "Preview timed out. Check for loops or reduce the amount of work per interaction.",
  unavailable: "The isolated renderer is unavailable. You can still edit and save the source.",
  display:
    "No supported content to show. Use text, local shapes or a component with visible output.",
};

export type Failure = keyof typeof errors;
export const maxSource = 128 * 1024;
export const maxDisplay = 256 * 1024;

export type Display = { revision: string; step: number } & ({ tree: string } | { error: Failure });

export function failure(e: unknown): Failure {
  return typeof e === "string" && Object.prototype.hasOwnProperty.call(errors, e)
    ? (e as Failure)
    : "unavailable";
}
