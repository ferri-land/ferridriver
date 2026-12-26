import type { Attachment, Result } from '../model';
import { CopyButton } from '../parts/button';
import { Icon } from '../parts/icon';
import { baseName, bytes, plain } from './format';
import { openImage } from './snapshots';

type TraceCommandProps = { file: string };

/** A trace has a viewer of its own, which a page that opens from disk cannot have. */
function TraceCommand({ file }: TraceCommandProps) {
  const command = `ferridriver trace view ${/\s/.test(file) ? JSON.stringify(file) : file}`;
  return (
    <div class="trace-command">
      <code>{command}</code>
      <CopyButton text={() => command}>Copy</CopyButton>
    </div>
  );
}

/** So much of a text is shown. */
const LONGEST = 20_000;

type AttachmentProps = { attachment: Attachment };

function Preview({ attachment: { name, contentType, url, text, path } }: AttachmentProps) {
  if (text !== undefined) return <pre>{text.length > LONGEST ? `${text.slice(0, LONGEST)}\n…` : text}</pre>;
  const file = path ?? (url && decodeURIComponent(url));
  if (name === 'trace' && file) return <TraceCommand file={file} />;
  if (!url) return null;
  const [kind] = contentType.split('/');
  if (kind === 'image')
    return (
      <button type="button" class="thumbnail" title={`Look at ${name}`} onClick={() => openImage(name, url)}>
        <img src={url} alt={name} loading="lazy" />
      </button>
    );
  return kind === 'video' ? <video src={url} controls preload="metadata" /> : null;
}

function AttachmentCard({ attachment }: AttachmentProps) {
  const { name, contentType, url, path, size } = attachment;
  return (
    <figure class="attachment">
      <Preview attachment={attachment} />
      <figcaption>
        <Icon name="clip" />
        {url ? (
          <a href={url} download={baseName(path ?? name)}>
            {name}
          </a>
        ) : (
          (path ?? name)
        )}
        <small>{size === undefined ? contentType : `${contentType}, ${bytes(size)}`}</small>
      </figcaption>
    </figure>
  );
}

type AttachmentsProps = { attachments: Attachment[] };

export const Attachments = ({ attachments }: AttachmentsProps) => (
  <div class="pane attachments">
    {attachments.map((attachment, at) => (
      <AttachmentCard key={at} attachment={attachment} />
    ))}
  </div>
);

type OutputProps = {
  output: Result['output'];
  /** Another each time that there is more of it. */
  version: number;
};

/** What the test printed. */
export const Output = ({ output }: OutputProps) => (
  <pre class="pane output">
    {output.map(({ stream, text }, at) => (
      <span key={at} class={stream}>
        {plain(text)}
      </span>
    ))}
  </pre>
);
