export type Completion = { seconds: number; exitCode?: number };

function prompt(line: string, submitted: boolean) {
  const match =
    /^(?:(?:PS )?[A-Za-z]:[^>]{0,250}>|[^\r\n]{0,220}[$#%❯➜])\s*/u.exec(line);
  if (!match) return;
  const hasInput = line.length > match[0].length;
  if (hasInput !== submitted) return;
  return match[0].trimEnd().slice(-1);
}

export class CommandWatch {
  private start?: number;
  private suffix?: string;
  private marked = false;

  reset() {
    this.start = undefined;
    this.suffix = undefined;
    this.marked = false;
  }
  submitted(line: string, now: number) {
    if (this.marked) return;
    this.suffix = prompt(line, true);
    this.start = this.suffix ? now : undefined;
  }
  get waitingForPrompt() {
    return this.suffix !== undefined;
  }
  output(line: string, now: number, threshold: number) {
    if (this.suffix && prompt(line, false) === this.suffix)
      return this.finish(now, threshold);
  }
  marker(data: string, now: number, threshold: number) {
    if (data === "C" || data.startsWith("C;")) {
      this.marked = true;
      this.suffix = undefined;
      this.start = now;
    } else if (
      data === "D" ||
      data.startsWith("D;") ||
      data === "A" ||
      data.startsWith("A;")
    ) {
      const code = /^D;(-?\d{1,10})(?:;|$)/.exec(data);
      return this.finish(now, threshold, code ? Number(code[1]) : undefined);
    }
  }
  private finish(
    now: number,
    threshold: number,
    exitCode?: number,
  ): Completion | undefined {
    const start = this.start;
    this.reset();
    if (start === undefined || threshold <= 0 || now - start < threshold * 1000)
      return;
    return { seconds: Math.floor((now - start) / 1000), exitCode };
  }
}

export function completionText(result: Completion) {
  const { seconds, exitCode } = result;
  const duration =
    seconds < 60
      ? seconds + "s"
      : Math.floor(seconds / 60) + "m " + (seconds % 60) + "s";
  return (
    "Command finished in " +
    duration +
    (exitCode === undefined ? "" : " · Exit " + exitCode)
  );
}

export type Attention = "done" | "bell" | "input";
export const attentionRank: Record<Attention, number> = {
  done: 1,
  bell: 2,
  input: 3,
};
export const attentionLabel: Record<Attention, string> = {
  done: "Command finished",
  bell: "Terminal bell",
  input: "Waiting for input",
};

const questions = [
  /(?:password|passphrase|passwort|kennwort|\bpin\b|verification code|one-time code|\botp\b|token)[^\r\n]{0,80}:\s*$/i,
  /(?:^|\s)(?:user ?name|login|benutzername)\s*:\s*$/i,
  /[[(](?:y(?:es)?\/n(?:o)?(?:\/[a-z]+)*|yes\/no(?:\/\[fingerprint\])?|j\/n|ja\/nein)[\])]\s*[?:]?\s*$/i,
  /\b(?:continue|proceed|overwrite|replace|remove|delete|fortfahren)\b[^\r\n]{0,120}\?\s*$/i,
  /\b(?:press (?:enter|return|any key)|drücken sie)[^\r\n]{0,60}$/i,
];

export function isFocusReport(data: string) {
  return data === "\x1b[I" || data === "\x1b[O";
}

export function inputPrompt(line: string) {
  const text = line.trimStart();
  return (
    text.length > 0 &&
    text.length <= 512 &&
    questions.some((question) => question.test(text))
  );
}
