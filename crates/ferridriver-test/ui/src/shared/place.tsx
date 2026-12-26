import type { Location } from '../model';
import { baseName } from './format';

export type OpenLocation = (location: Location) => void;

type PlaceProps = {
  location: Location;
  /** Opens it, on a page that can. */
  open?: OpenLocation | undefined;
};

/** A place in a file. */
export function Place({ location, open }: PlaceProps) {
  const text = `${baseName(location.file)}:${location.line}`;
  if (!open) return <span class="place">{text}</span>;
  return (
    <button type="button" class="place" title={`Open ${location.file}:${location.line}`} onClick={() => open(location)}>
      {text}
    </button>
  );
}
