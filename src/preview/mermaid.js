import "./intrinsics";
// Runs before any DOM shims or artifact code, in a fresh interpreter.
import { renderMermaidSVG } from "beautiful-mermaid";
globalThis.window = globalThis;
globalThis.diagram = renderMermaidSVG;
