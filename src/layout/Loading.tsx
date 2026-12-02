// Shared loading states. Every indicator fades in after a short delay
// (the `loading-in` class in global.css), so a fast load shows nothing
// instead of a flicker, and a slow one shows what's happening.

import { Group, Loader, Skeleton, Stack, Text } from "@mantine/core";
import type { CSSProperties, ReactNode } from "react";
import { useBusy } from "../stores/busy";

/** An empty board, for a board that is still loading its position. */
export const EMPTY_FEN = "8/8/8/8/8/8/8/8 w - - 0 1";

/** A spinner with a short label, centred in the space it's given. */
export function LoadingBlock({ label, minHeight = 160, style }: { label?: ReactNode; minHeight?: number | string; style?: CSSProperties }) {
  return (
    <Stack className="loading-in" align="center" justify="center" gap={10} style={{ minHeight, ...style }} role="status" aria-live="polite">
      <Loader size="sm" />
      {label && (
        <Text size="sm" c="dimmed" ta="center">
          {label}
        </Text>
      )}
    </Stack>
  );
}

/** A spinner and label on one line, for inside panels and next to buttons. */
export function LoadingInline({ label }: { label: ReactNode }) {
  return (
    <Group className="loading-in" gap={8} wrap="nowrap" role="status" aria-live="polite">
      <Loader size={14} />
      <Text size="sm" c="dimmed">
        {label}
      </Text>
    </Group>
  );
}

/** Placeholder rows for a list or table that is loading. */
export function SkeletonRows({ rows = 6, height = 36, gap = 8, label }: { rows?: number; height?: number; gap?: number; label?: string }) {
  return (
    <Stack className="loading-in" gap={gap} role="status" aria-label={label ?? "Loading"} aria-busy="true">
      {Array.from({ length: rows }, (_, i) => (
        // Slightly uneven widths read as content rather than a solid block.
        <Skeleton key={i} height={height} radius="sm" width={`${100 - ((i * 7) % 18)}%`} />
      ))}
    </Stack>
  );
}

/** A whole screen that is loading its first data. */
export function ScreenLoading({ label }: { label: string }) {
  return <LoadingBlock label={label} minHeight="60vh" />;
}

/** The app-wide pill for work started outside a screen (see stores/busy). */
export function BusyIndicator() {
  const task = useBusy((s) => s.tasks[s.tasks.length - 1]);
  if (!task) return null;
  return (
    <div className="busy-pill loading-in" role="status" aria-live="polite">
      <Loader size={14} color="white" />
      <span>{task.label}</span>
    </div>
  );
}
