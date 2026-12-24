import { describe, expect, it } from 'vitest';
import { checkWebGLSupport } from '../src/engine/utils/sceneHelpers';
import { parseHostOutput } from '../electron/wallpaper-host/windowsHost';

describe('WebGL Recovery & Windows Desktop Host Fallback', () => {
  it('gracefully reports WebGL unavailability without throwing in headless environments', () => {
    const res = checkWebGLSupport();
    expect(typeof res.supported).toBe('boolean');
    expect(typeof res.renderer).toBe('string');
  });

  it('accurately parses native WorkerW success JSON', () => {
    const parsed = parseHostOutput(
      '{"attached":true,"mode":"native-workerw","workerW":"123456","message":"Attached"}'
    );
    expect(parsed.attached).toBe(true);
    expect(parsed.mode).toBe('native-workerw');
    expect(parsed.workerW).toBe('123456');
  });

  it('accurately reports fallback mode when WorkerW fails or output is malformed', () => {
    const fallback = parseHostOutput(
      '{"attached":false,"mode":"fallback-desktop","message":"Rejected"}'
    );
    expect(fallback.attached).toBe(false);
    expect(fallback.mode).toBe('fallback-desktop');

    const malformed = parseHostOutput('not-json');
    expect(malformed.attached).toBe(false);
    expect(malformed.mode).toBe('fallback-desktop');
  });
});
