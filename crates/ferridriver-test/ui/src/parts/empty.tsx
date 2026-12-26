import type { ComponentChildren } from 'preact';

type EmptyProps = { title: string; children?: ComponentChildren };

export const Empty = ({ title, children }: EmptyProps) => (
  <div class="empty">
    <strong>{title}</strong>
    {children}
  </div>
);
