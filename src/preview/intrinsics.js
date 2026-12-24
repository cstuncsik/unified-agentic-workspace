// CSS number serialization only needs a plain, ungrouped decimal.
globalThis.Intl = {
  NumberFormat: class {
    format(value) {
      return String(value);
    }
  },
};
// LinkeDOM's bundled HTML entity table uses atob during initialization.
// Decode only within the interpreter, with no host functions or Node globals.
globalThis.atob = (text) => {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let bits = 0,
    buffer = 0,
    result = "";
  for (const char of text) {
    const digit = alphabet.indexOf(char);
    if (digit < 0) continue;
    buffer = (buffer << 6) | digit;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      result += String.fromCharCode((buffer >> bits) & 255);
    }
  }
  return result;
};
const silent = () => {};
globalThis.console = { error: silent, warn: silent, log: silent, info: silent, debug: silent };
globalThis.setTimeout = globalThis.clearTimeout = silent;
