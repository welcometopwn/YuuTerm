export function shellDirectory(code: number, data: string): string | undefined {
  if (data.length > 12300) return;
  let path: string;
  if (code === 7) {
    const uri = /^file:\/\/[^/\\?#@\s]*(\/[^?#]*)$/i.exec(data);
    if (!uri) return;
    try {
      path = decodeURIComponent(uri[1]);
    } catch {
      return;
    }
  } else if (code === 633 && data.startsWith("P;Cwd=")) {
    path = data
      .slice(6)
      .replace(/\\x([0-9a-f]{2})|\\\\/gi, (_, hex) =>
        hex ? String.fromCharCode(parseInt(hex, 16)) : "\\",
      );
  } else return;
  return checkedPath(path);
}

export function promptDirectory(line: string) {
  if (line.length > 4096) return;
  const match =
    /^(?:\([^\r\n()]{1,64}\) )?(?:(?:[\w.-]+@)?[\w.-]+:)?(\/[^$#%\r\n]*|~(?:\/[^$#%\r\n]*)?) ?[$#%] *$/.exec(
      line,
    );
  if (!match) return;
  // A separator space and a trailing space in a directory name are
  // indistinguishable in a text prompt. An OSC marker can identify either.
  const path = match[1];
  if (/\s$/u.test(path)) return;
  if (
    path.includes("…") ||
    path
      .split("/")
      .some((part) => part === ".." || part === "..." || part === ".")
  )
    return;
  if (path === "~") return ".";
  if (path.startsWith("~/")) {
    const relative = checkedPath(path.slice(1));
    return relative ? "." + relative : undefined;
  }
  return checkedPath(path);
}

function checkedPath(path: string) {
  if (
    !path.startsWith("/") ||
    path.startsWith("//") ||
    /[\x00-\x1f\x7f-\x9f\\]/.test(path) ||
    new TextEncoder().encode(path).length > 4096
  )
    return;
  return path.replace(/\/+$/, "") || "/";
}
