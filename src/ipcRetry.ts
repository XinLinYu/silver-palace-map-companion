import { invoke } from '@tauri-apps/api/core';

/**
 * Invokes a startup bootstrap IPC command with bounded exponential backoff.
 * Prevents any transient IPC startup rejection from silently leaving a window uninitialized.
 */
export async function invokeWithRetry<T>(
  cmd: string,
  args?: Record<string, unknown>,
  maxAttempts = 6,
  baseDelayMs = 80,
): Promise<T> {
  let lastErr: unknown = null;
  for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
    try {
      return await invoke<T>(cmd, args);
    } catch (err) {
      lastErr = err;
      if (attempt >= maxAttempts) {
        break;
      }
      const delay = baseDelayMs * Math.min(8, 1 << (attempt - 1));
      await new Promise<void>((resolve) => window.setTimeout(resolve, delay));
    }
  }
  throw lastErr;
}
