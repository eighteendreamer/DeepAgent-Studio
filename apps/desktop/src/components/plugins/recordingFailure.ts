/** Preserve device diagnostics, but make the OS permission recovery actionable. */
export function recordingFailure(error: unknown) {
  const detail = String(error);
  const captureError = /build input stream:|stream play:/i.test(detail);
  const permissionDenied = captureError && /0x80070005|e_accessdenied|access (?:is )?denied|permission denied|拒绝访问/i.test(detail);
  return {
    permissionDenied,
    message: permissionDenied
      ? "麦克风访问被拒绝。请在系统设置中允许麦克风访问及桌面应用使用麦克风，然后返回点击“开始”重试。"
      : detail,
    detail,
  };
}
