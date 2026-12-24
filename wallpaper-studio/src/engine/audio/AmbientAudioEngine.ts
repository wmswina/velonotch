import { AudioSettings, WallpaperCategory } from '../../types/wallpaper';

/**
 * Lightweight procedural Web Audio ambient synthesizer.
 * Strictly disabled by default and requires zero external audio files or network calls.
 */
export class AmbientAudioEngine {
  private ctx: AudioContext | null = null;
  private gain: GainNode | null = null;
  private osc1: OscillatorNode | null = null;
  private osc2: OscillatorNode | null = null;
  private filter: BiquadFilterNode | null = null;
  private active = false;

  public apply(settings: AudioSettings, categories: WallpaperCategory[]): void {
    if (!settings.enabled || settings.muted || settings.volume <= 0.001) {
      this.stop();
      return;
    }
    if (typeof window === 'undefined' || !window.AudioContext) return;

    if (!this.ctx) {
      this.ctx = new window.AudioContext();
      this.gain = this.ctx.createGain();
      this.filter = this.ctx.createBiquadFilter();
      this.filter.type = 'lowpass';
      this.filter.frequency.value = 340;

      this.osc1 = this.ctx.createOscillator();
      this.osc2 = this.ctx.createOscillator();
      this.osc1.type = 'sine';
      this.osc2.type = 'triangle';

      this.osc1.connect(this.filter);
      this.osc2.connect(this.filter);
      this.filter.connect(this.gain);
      this.gain.connect(this.ctx.destination);
      this.gain.gain.value = 0;

      this.osc1.start();
      this.osc2.start();
      this.active = true;
    }

    if (this.ctx.state === 'suspended') {
      void this.ctx.resume();
    }

    const baseFreq = categories.includes('Space')
      ? 55
      : categories.includes('Sci-Fi') || categories.includes('Futuristic')
        ? 65
        : categories.includes('Nature') || categories.includes('Relaxing')
          ? 110
          : 82;

    if (this.osc1 && this.osc2 && this.filter && this.gain && this.ctx) {
      this.osc1.frequency.setTargetAtTime(baseFreq, this.ctx.currentTime, 0.4);
      this.osc2.frequency.setTargetAtTime(baseFreq * 1.5, this.ctx.currentTime, 0.4);
      this.filter.frequency.setTargetAtTime(260 + settings.volume * 180, this.ctx.currentTime, 0.4);
      this.gain.gain.setTargetAtTime(settings.volume * 0.06, this.ctx.currentTime, 0.35);
    }
  }

  public stop(): void {
    if (!this.active || !this.ctx || !this.gain) return;
    const now = this.ctx.currentTime;
    this.gain.gain.setTargetAtTime(0, now, 0.15);
    const oldCtx = this.ctx;
    this.ctx = null;
    this.gain = null;
    this.osc1 = null;
    this.osc2 = null;
    this.filter = null;
    this.active = false;
    setTimeout(() => {
      void oldCtx.close();
    }, 300);
  }

  public dispose(): void {
    this.stop();
  }
}
