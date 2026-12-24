export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return idx === 0 ? `${Math.round(val)} B` : `${val.toFixed(val >= 100 ? 1 : 2)} ${units[idx]}`;
}

export function formatSignedBytes(delta: number): string {
  if (!Number.isFinite(delta) || delta === 0) return '0 B';
  const sign = delta > 0 ? '+' : '-';
  return `${sign}${formatBytes(Math.abs(delta))}`;
}

export function formatCount(count: number): string {
  if (!Number.isFinite(count)) return '0';
  return count.toLocaleString('zh-CN');
}

export function formatTimestamp(unixSec: number | null | undefined): string {
  if (!unixSec || unixSec <= 0) return '未知时间';
  const d = new Date(unixSec * 1000);
  if (Number.isNaN(d.getTime())) return '未知时间';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1.0;
  return Math.round(Math.min(1.5, Math.max(0.8, zoom)) * 100) / 100;
}

export function normalizeDriveKey(path: string): string {
  return path.trim().replace(/\//g, '\\').toLowerCase().replace(/\\+$/, '');
}
