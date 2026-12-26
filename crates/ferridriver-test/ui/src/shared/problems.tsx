import type { Failure } from '../model';
import { IconButton } from '../parts/button';
import { Icon } from '../parts/icon';
import { Errors } from './errors';
import type { OpenLocation } from './place';

type ProblemsProps = { errors: Failure[]; open?: OpenLocation; onClose?: () => void };

/** What failed and belongs to no test. */
export function Problems({ errors, open, onClose }: ProblemsProps) {
  if (!errors.length) return null;
  return (
    <section class="problems" role="alert">
      <header>
        <span class="verdict verdict-failed">
          <Icon name="failed" />
        </span>
        <strong class="space">What went wrong outside of the tests</strong>
        {onClose && <IconButton icon="close" title="Close" onClick={onClose} />}
      </header>
      <Errors errors={errors} open={open} />
    </section>
  );
}
