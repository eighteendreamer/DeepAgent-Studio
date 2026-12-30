/** Preserve device diagnostics, but make the OS permission recovery actionable. */
export function recordingFailure(error: unknown, permissionMessage: string) {
  const detail = String(error);
  const captureError = /build input stream:|stream play:/i.test(detail);
  const permissionDenied = captureError && /0x80070005|e_accessdenied|access (?:is )?denied|permission denied|拒绝访问/i.test(detail);
  return {
    permissionDenied,
    message: permissionDenied ? permissionMessage : detail,
    detail,
  };
}
