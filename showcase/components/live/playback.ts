/** Keep slow readbacks distinguishable from a complete stall. */
export function playbackRate(rate: number, digits: number) {
  return rate > 0 && rate < 10 ** -digits ? rate.toPrecision(2) : rate.toFixed(digits);
}

/** The interactive figure advances the pose and cloth together, at most once per refresh. */
export class LivePlayback {
  private nextMs?: number;
  private startMs?: number;
  private startTime = 0;
  private shownTime = 0;
  private presentations = 0;

  reset() {
    this.nextMs = this.startMs = undefined;
    this.presentations = 0;
  }

  /** Call only with a free GPU slot. Keep fractional phase on e.g. 90 Hz
   * displays, but discard a whole missed interval instead of replaying a stall. */
  take(nowMs: number, frameSeconds: number) {
    const interval = frameSeconds * 1000;
    const due = this.nextMs ?? nowMs;
    // Use the same timestamp precision for both deadlines. A rounded
    // refresh at 30 Hz must not also satisfy the following 60 Hz step.
    const latest = nowMs + 0.1;
    if (latest < due) return false;
    this.nextMs = (latest >= due + interval ? nowMs : due) + interval;
    return true;
  }

  /** Count a new cloth readback once, even if the camera redraws it repeatedly. */
  present(nowMs: number, clothSeconds: number) {
    if (this.startMs === undefined) {
      this.startMs = nowMs;
      this.startTime = this.shownTime = clothSeconds;
    }
    if (clothSeconds !== this.shownTime) this.presentations++;
    this.shownTime = clothSeconds;
    const elapsed = (nowMs - this.startMs) / 1000;
    if (elapsed < 1) return;
    const fps = this.presentations / elapsed;
    const speed = (clothSeconds - this.startTime) / elapsed;
    this.startMs = nowMs;
    this.startTime = clothSeconds;
    this.presentations = 0;
    return { fps, speed };
  }
}
