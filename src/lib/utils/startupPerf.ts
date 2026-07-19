const appStart = performance.now();

export function startupMark(stage: string, startedAt = appStart, meta = "") {
  const now = performance.now();
  const elapsedMs = Math.round(now - startedAt);
  const totalMs = Math.round(now - appStart);
  const suffix = meta ? ` ${meta}` : "";
  console.info(
    `startup.ui.${stage} elapsed_ms=${elapsedMs} total_ms=${totalMs}${suffix}`,
  );
}

export function startupNow(): number {
  return performance.now();
}
